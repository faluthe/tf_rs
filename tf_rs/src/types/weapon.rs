use std::ffi::{CStr, c_char, c_void};

use once_cell::sync::OnceCell;

use crate::{
    helpers::module,
    offset_get,
    traits::FromRaw,
    types::{Entity, datamap},
    vfunc,
};

type AttribHookFloat = extern "C" fn(f32, *const c_char, *mut c_void, *mut c_void, bool) -> f32;

/// `CAttributeManager::AttribHookValue<float>`, called right after the melee swing trace loads
/// the name of the bounds multiplier
fn attrib_hook_float() -> Option<AttribHookFloat> {
    static HOOK: OnceCell<Option<usize>> = OnceCell::new();
    let addr = HOOK.get_or_init(|| {
        let segments = module::segments("client.so");
        let hook = module::find_string(&segments, c"melee_bounds_multiplier")
            .and_then(|name| module::find_lea_to(&segments, name))
            .and_then(|lea| module::call_target(lea + 7));
        if hook.is_none() {
            log::warn!("Attribute hook not found, weapon attributes are ignored");
        }
        hook
    });
    addr.map(|a| unsafe { std::mem::transmute::<usize, AttribHookFloat>(a) })
}

/// What decides whether a weapon's next attack is a random crit, other than its seed. Prediction
/// doesn't put any of it back before running a command again.
#[derive(Clone, Copy)]
#[repr(C)]
struct CritCounts {
    bucket: f32,
    checks: i32,
    requests: i32,
}

#[derive(Clone, Copy)]
pub struct CritState {
    pub bucket: f32,
    pub checks: i32,
    pub requests: i32,
    /// When rapid fire's crits run out
    pub crit_time: f32,
    pub last_rapid_check: f32,
    /// Frame of the last check, only one is made in each
    last_check_frame: i32,
}

const CRIT_COUNTS: usize = 0xE84;
const CRIT_TIME: usize = 0xFA4;
const LAST_CRIT_CHECK: usize = 0xFA8;
const LAST_CRIT_CHECK_FRAME: usize = 0xFAC;
const CRIT_SEED: usize = 0xFB0;
const LAST_RAPID_CHECK: usize = 0xFB4;

/// WeaponData_t, what the weapon's script says about one of its fire modes
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ModeData {
    pub damage: i32,
    pub bullets: i32,
    range: f32,
    pub spread: f32,
    punch_angle: f32,
    /// Seconds between shots
    pub fire_delay: f32,
    times: [f32; 4],
    draw_crosshair: bool,
    projectile: i32,
    ammo_per_shot: i32,
    projectile_speed: f32,
    smack_delay: f32,
    pub rapid_fire_crits: bool,
}

const _: () = {
    assert!(size_of::<ModeData>() == 0x40);
    assert!(std::mem::offset_of!(ModeData, fire_delay) == 0x14);
    assert!(std::mem::offset_of!(ModeData, rapid_fire_crits) == 0x3C);
};

const MODE_DATA: usize = 0x724;
const WEAPON_TYPE: usize = 0x7A4;

pub struct Weapon {
    this: *mut c_void,
    vtable: *mut *mut c_void,
}

impl FromRaw for Weapon {
    fn from_raw(raw: *mut c_void) -> Self {
        let vtable = unsafe { *(raw as *mut *mut *mut c_void) };
        Weapon { this: raw, vtable }
    }
}

impl Weapon {
    offset_get!(pub fn next_attack: f32, 0xE94);
    // -1 for weapons without a clip
    offset_get!(pub fn clip: i32, 0xEE0);
    offset_get!(fn weapon_mode: i32, 0xF70);
    // CTFWeaponBaseMelee: when the current swing lands, negative when not swinging
    offset_get!(pub fn smack_time: f32, 0x10A0);
    // CTFPipebombLauncher, and CTFCompoundBow which derives from it
    offset_get!(pub fn charge_begin_time: f32, 0x10D8);

    // CTFMinigun, 2 while it's firing
    offset_get!(fn minigun_state: i32, 0x1098);
    offset_get!(pub fn last_crit_check: f32, LAST_CRIT_CHECK);
    // Seed of the last crit roll
    offset_get!(pub fn crit_seed: i32, CRIT_SEED);
    offset_get!(fn info: *const u8, 0xF80);
    offset_get!(fn melee_info: *const u8, 0x1098);

    pub fn is_minigun(&self) -> bool {
        matches!(self.weapon_class(), WeaponClass::Minigun)
    }

    pub fn minigun_firing(&self) -> bool {
        self.minigun_state() == 2
    }

    fn weapon_info(&self) -> Option<*const u8> {
        let info = if self.is_melee() {
            self.melee_info()
        } else {
            self.info()
        };
        (!info.is_null()).then_some(info)
    }

    /// Script data of the fire mode the weapon is in
    pub fn mode_data(&self) -> Option<ModeData> {
        let mode = usize::try_from(self.weapon_mode())
            .ok()
            .filter(|&m| m < 2)?;
        let modes = self.weapon_info()?.wrapping_add(MODE_DATA) as *const ModeData;
        Some(unsafe { *modes.add(mode) })
    }

    /// How far a bullet fired after a pause can be off, as a roll. Mostly 0, right down the middle.
    pub fn first_shot_spread(&self) -> f32 {
        self.attrib_float(0.0, c"mult_spread_scale_first_shot")
    }

    /// When the weapon last fired, none if the field can't be found
    pub fn last_fire_time(&self) -> Option<f32> {
        static OFFSET: OnceCell<Option<usize>> = OnceCell::new();
        let entity = Entity::from_raw(self.this);
        let offset = OFFSET.get_or_init(|| {
            let field = datamap::find_field(entity.pred_desc_map(), c"m_flLastFireTime");
            if field.is_none() {
                log::warn!("m_flLastFireTime not found, bullet spread is left alone");
            }
            field.map(|(offset, _)| offset)
        });
        Some(unsafe { *entity.field(*offset.as_ref()?) })
    }

    /// Whether the server's rules or the weapon itself have pellets land in a fixed pattern, none
    /// if that can't be told
    pub fn fixed_pattern(&self) -> Option<bool> {
        type FixedPattern = extern "C" fn(*mut c_void) -> bool;
        static CHECK: OnceCell<Option<usize>> = OnceCell::new();
        let check = CHECK.get_or_init(|| {
            // The only function that reads the attribute
            let segments = module::segments("client.so");
            let check = module::find_string(&segments, c"fixed_shot_pattern")
                .and_then(|name| module::find_lea_to(&segments, name))
                .and_then(|lea| module::function_start(&segments, lea));
            if check.is_none() {
                log::warn!("Fixed spread check not found, pellet spread is left alone");
            }
            check
        });
        let check = unsafe { std::mem::transmute::<usize, FixedPattern>((*check)?) };
        Some(check(self.this))
    }

    pub fn is_primary(&self) -> bool {
        self.weapon_info()
            .is_some_and(|info| unsafe { *(info.add(WEAPON_TYPE) as *const i32) } == 0)
    }

    /// The crit bucket and timers, none if they aren't where they're expected
    pub fn crit_state(&self) -> Option<CritState> {
        // They aren't in the datamap, but fields right by them are
        static FOUND: OnceCell<bool> = OnceCell::new();
        let entity = Entity::from_raw(self.this);
        let found = *FOUND.get_or_init(|| {
            let found = [
                (c"m_flNextPrimaryAttack", 0xE94),
                (c"m_flReloadPriorNextFire", 0xF78),
                (c"m_flLastCritCheckTime", LAST_CRIT_CHECK),
                (c"m_iCurrentSeed", CRIT_SEED),
            ]
            .into_iter()
            .all(|(name, expected)| {
                datamap::find_field(entity.pred_desc_map(), name)
                    .is_some_and(|(offset, _)| offset == expected)
            });
            if !found {
                log::warn!("The weapon's crit fields have moved, crits are off");
            }
            found
        });
        if !found {
            return None;
        }
        unsafe {
            let counts = *entity.field::<CritCounts>(CRIT_COUNTS);
            Some(CritState {
                bucket: counts.bucket,
                checks: counts.checks,
                requests: counts.requests,
                crit_time: *entity.field(CRIT_TIME),
                last_rapid_check: *entity.field(LAST_RAPID_CHECK),
                last_check_frame: *entity.field(LAST_CRIT_CHECK_FRAME),
            })
        }
    }

    pub fn set_crit_state(&self, state: &CritState) {
        let entity = Entity::from_raw(self.this);
        unsafe {
            *entity.field(CRIT_COUNTS) = CritCounts {
                bucket: state.bucket,
                checks: state.checks,
                requests: state.requests,
            };
            *entity.field(CRIT_TIME) = state.crit_time;
            *entity.field(LAST_RAPID_CHECK) = state.last_rapid_check;
            *entity.field(LAST_CRIT_CHECK_FRAME) = state.last_check_frame;
        }
    }

    /// Whether the server's rules have random crits on for this weapon
    pub fn random_crits_enabled(&self) -> bool {
        let f = vfunc!(self.vtable, 474, extern "C" fn(*mut c_void) -> bool);
        f(self.this)
    }

    /// Whether an attack that isn't a headshot can be a crit
    pub fn can_fire_critical_shot(&self) -> bool {
        let f = vfunc!(
            self.vtable,
            497,
            extern "C" fn(*mut c_void, bool, *mut c_void) -> bool
        );
        f(self.this, false, std::ptr::null_mut())
    }

    /// Bullets each shot fires, attributes included
    pub fn bullets_per_shot(&self, data: &ModeData) -> i32 {
        self.attrib_float(data.bullets as f32, c"mult_bullets_per_shot") as i32
    }

    pub fn weapon_class(&self) -> WeaponClass {
        let f = vfunc!(self.vtable, 451, extern "C" fn(*mut c_void) -> WeaponClass);
        f(self.this)
    }

    /// Seconds from starting a melee swing until it lands
    pub fn smack_delay(&self) -> f32 {
        // Returns curtime plus the weapon mode's smack delay
        let f = vfunc!(self.vtable, 532, extern "C" fn(*mut c_void, i32) -> f32);
        (f(self.this, self.weapon_mode()) - crate::interfaces::Interfaces::global_vars().curtime)
            .max(0.0)
    }

    pub fn is_knife(&self) -> bool {
        matches!(self.weapon_class(), WeaponClass::Knife)
    }

    /// Reach of a melee swing before attributes and model scale
    pub fn swing_range(&self) -> f32 {
        let f = vfunc!(self.vtable, 528, extern "C" fn(*mut c_void) -> i32);
        f(self.this) as f32
    }

    /// `value` with the weapon's attribute `name` applied, unchanged if attributes can't be read
    pub fn attrib_float(&self, value: f32, name: &CStr) -> f32 {
        match attrib_hook_float() {
            Some(f) => f(value, name.as_ptr(), self.this, std::ptr::null_mut(), true),
            None => value,
        }
    }

    pub fn can_headshot(&self) -> bool {
        matches!(
            self.weapon_class(),
            WeaponClass::Sniperrifle | WeaponClass::Revolver
        )
    }

    pub fn spread(&self) -> f32 {
        let f = vfunc!(self.vtable, 540, extern "C" fn(*mut c_void) -> f32);
        f(self.this)
    }

    /// Entity index of who a medigun's beam is on, none while it isn't on anyone
    pub fn healing_target(&self) -> Option<i32> {
        static OFFSET: OnceCell<Option<usize>> = OnceCell::new();
        let entity = Entity::from_raw(self.this);
        let offset = OFFSET.get_or_init(|| {
            let field = datamap::find_field(entity.pred_desc_map(), c"m_hHealingTarget");
            if field.is_none() {
                log::warn!("m_hHealingTarget not found, the medigun aimbot is off");
            }
            field.map(|(offset, _)| offset)
        });
        let handle = unsafe { *entity.field::<u32>((*offset)?) };
        (handle != u32::MAX && handle != 0).then_some((handle & 0xFFF) as i32)
    }

    pub fn is_medigun(&self) -> bool {
        matches!(self.weapon_class(), WeaponClass::Medigun)
    }

    pub fn is_melee(&self) -> bool {
        self.weapon_class().is_melee()
    }

    pub fn is_hitscan(&self) -> bool {
        matches!(
            self.weapon_class(),
            WeaponClass::ShotgunPrimary
                | WeaponClass::ShotgunSoldier
                | WeaponClass::ShotgunHwg
                | WeaponClass::ShotgunPyro
                | WeaponClass::Scattergun
                | WeaponClass::Sniperrifle
                | WeaponClass::Minigun
                | WeaponClass::Smg
                | WeaponClass::SyringegunMedic
                | WeaponClass::Tranq
                | WeaponClass::Pistol
                | WeaponClass::PistolScout
                | WeaponClass::Revolver
                | WeaponClass::Nailgun
                | WeaponClass::HandgunScoutPrimary
                | WeaponClass::HandgunScoutSecondary
                | WeaponClass::SodaPopper
                | WeaponClass::SniperrifleDecap
                | WeaponClass::Raygun
                | WeaponClass::MechanicalArm
                | WeaponClass::SniperrifleClassic
        )
    }
}

/// Whether the weapon class sent as `id` is a melee weapon's
pub fn is_melee_class(id: i32) -> bool {
    (0..WeaponClass::Count as i32).contains(&id)
        && unsafe { std::mem::transmute::<i32, WeaponClass>(id) }.is_melee()
}

impl WeaponClass {
    pub fn is_melee(&self) -> bool {
        matches!(
            self,
            WeaponClass::Bat
                | WeaponClass::BatWood
                | WeaponClass::Bottle
                | WeaponClass::Fireaxe
                | WeaponClass::Club
                | WeaponClass::Crowbar
                | WeaponClass::Knife
                | WeaponClass::Fists
                | WeaponClass::Shovel
                | WeaponClass::Wrench
                | WeaponClass::Bonesaw
                | WeaponClass::Sword
                | WeaponClass::BatFish
                | WeaponClass::BatGiftwrap
                | WeaponClass::Stickbomb
                | WeaponClass::HarvesterSaw
        )
    }
}

#[allow(dead_code)]
#[repr(i32)]
pub enum WeaponClass {
    None = 0,
    Bat,
    BatWood,
    Bottle,
    Fireaxe,
    Club,
    Crowbar,
    Knife,
    Fists,
    Shovel,
    Wrench,
    Bonesaw,
    ShotgunPrimary,
    ShotgunSoldier,
    ShotgunHwg,
    ShotgunPyro,
    Scattergun,
    Sniperrifle,
    Minigun,
    Smg,
    SyringegunMedic,
    Tranq,
    Rocketlauncher,
    Grenadelauncher,
    Pipebomblauncher,
    Flamethrower,
    GrenadeNormal,
    GrenadeConcussion,
    GrenadeNail,
    GrenadeMirv,
    GrenadeMirvDemoman,
    GrenadeNapalm,
    GrenadeGas,
    GrenadeEmp,
    GrenadeCaltrop,
    GrenadePipebomb,
    GrenadeSmokeBomb,
    GrenadeHeal,
    GrenadeStunball,
    GrenadeJar,
    GrenadeJarMilk,
    Pistol,
    PistolScout,
    Revolver,
    Nailgun,
    Pda,
    PdaEngineerBuild,
    PdaEngineerDestroy,
    PdaSpy,
    Builder,
    Medigun,
    GrenadeMirvbomb,
    FlamethrowerRocket,
    GrenadeDemoman,
    SentryBullet,
    SentryRocket,
    Dispenser,
    Invis,
    Flaregun,
    Lunchbox,
    Jar,
    CompoundBow,
    BuffItem,
    PumpkinBomb,
    Sword,
    RocketlauncherDirecthit,
    Lifeline,
    LaserPointer,
    DispenserGun,
    SentryRevenge,
    JarMilk,
    HandgunScoutPrimary,
    BatFish,
    Crossbow,
    Stickbomb,
    HandgunScoutSecondary,
    SodaPopper,
    SniperrifleDecap,
    Raygun,
    ParticleCannon,
    MechanicalArm,
    DrgPomson,
    BatGiftwrap,
    GrenadeOrnamentBall,
    FlaregunRevenge,
    PepBrawlerBlaster,
    Cleaver,
    GrenadeCleaver,
    StickyBallLauncher,
    GrenadeStickyBall,
    ShotgunBuildingRescue,
    Cannon,
    Throwable,
    GrenadeThrowable,
    PdaSpyBuild,
    GrenadeWaterballoon,
    HarvesterSaw,
    Spellbook,
    SpellbookProjectile,
    SniperrifleClassic,
    Parachute,
    Grapplinghook,
    PasstimeGun,
    ChargedSmg,
    Count,
}
