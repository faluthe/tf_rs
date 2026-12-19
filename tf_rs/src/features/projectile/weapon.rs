//! How each weapon's projectile leaves it

use super::physics::Body;
use crate::{
    config::{ProjectileWeaponConfig, ProjectileWeaponsConfig},
    features::{movesim, sticky},
    interfaces::{Interfaces, mask},
    types::{Player, Ray, TraceFilter, Vec3, Weapon, trace_filter::group, weapon::WeaponClass},
};

/// How the launch point is pulled back towards the eye when there's a wall in the way
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Clip {
    /// It isn't, flares and arrows start where they're put
    None,
    /// To where a line from the eye hits a brush, rockets and energy shots
    Line,
    /// To where an 8 unit box from the eye hits a brush, pipes. Starting stuck stops the shot.
    Hull,
}

/// How a weapon's projectile leaves it
#[derive(Clone, Copy)]
pub(super) struct ProjectileInfo {
    pub(super) weapon: ProjectileWeapon,
    /// From the eye, forward/right/up
    pub(super) offset: Vec3,
    /// Fired straight along the view instead of angled in to meet the crosshair
    pub(super) pipes: bool,
    pub(super) clip: Clip,
    /// Drop applied to the launch point after the angle is solved, the Pomson's muzzle
    pub(super) drop: f32,
    pub(super) speed: f32,
    /// Extra upwards launch speed
    pub(super) up_speed: f32,
    pub(super) gravity: f32,
    /// Fraction of speed lost per second per unit of speed, fitted to logged flights
    pub(super) drag: f32,
    /// Shape the game's physics flies it with, when that's known
    pub(super) body: Option<Body>,
    /// Half size of the projectile's box
    pub(super) hull: f32,
    /// Collision group
    pub(super) group: i32,
    /// Runs into enemy players. Pipes, Bison and Pomson pass through and hit by touching.
    pub(super) hits_players: bool,
    /// Seconds into the flight it starts running into teammates too
    pub(super) teammates_after: f32,
    /// Seconds before it's gone
    pub(super) lifetime: f32,
    /// Explodes, so aim at the feet of players on the ground
    pub(super) splash: bool,
    pub(super) splash_radius: f32,
    pub(super) headshot: bool,
    pub(super) charge: bool,
    /// Seconds of charge it fires by itself at
    pub(super) fires_at: Option<f32>,
    /// Seconds after it's fired before it can be detonated, stickies
    pub(super) arm_time: f32,
}

pub(super) fn charge_time(weapon: &Weapon, now: f32) -> f32 {
    let begin = weapon.charge_begin_time();
    if begin > 0.0 {
        (now - begin).max(0.0)
    } else {
        0.0
    }
}

fn remap(value: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let t = ((value - from.0) / (from.1 - from.0)).clamp(0.0, 1.0);
    to.0 + t * (to.1 - to.0)
}

/// How the held weapon fires its projectile
pub(super) fn weapon_info(localplayer: &Player, weapon: &Weapon) -> Option<ProjectileInfo> {
    let gravity = movesim::gravity();
    let ducking = localplayer.is_ducking();
    let now = localplayer.curtime();
    let attrib = |value: f32, name: &std::ffi::CStr| weapon.attrib_float(value, name);
    let mut info = ProjectileInfo {
        weapon: ProjectileWeapon::of(weapon)?,
        offset: Vec3::new(23.5, 8.0, if ducking { 8.0 } else { -3.0 }),
        pipes: false,
        clip: Clip::None,
        drop: 0.0,
        speed: 0.0,
        up_speed: 0.0,
        gravity: 0.0,
        drag: 0.0,
        body: None,
        hull: 0.0,
        // CTFBaseRocket, passes through teammates for its first quarter second
        group: group::ROCKETS,
        hits_players: true,
        teammates_after: 0.25,
        lifetime: f32::MAX,
        splash: false,
        splash_radius: 0.0,
        headshot: false,
        charge: false,
        fires_at: None,
        arm_time: 0.0,
    };

    let class = weapon.weapon_class();
    match class {
        WeaponClass::Rocketlauncher | WeaponClass::RocketlauncherDirecthit => {
            let center = attrib(0.0, c"centerfire_projectile") as i32 == 1;
            info.offset.y = if center { 0.0 } else { 12.0 };
            info.speed = attrib(1100.0, c"mult_projectile_speed");
            info.clip = Clip::Line;
            info.splash = true;
            info.splash_radius = attrib(146.0, c"mult_explosion_radius");
        }
        WeaponClass::ParticleCannon | WeaponClass::Raygun | WeaponClass::DrgPomson => {
            let mangler = matches!(class, WeaponClass::ParticleCannon);
            if matches!(class, WeaponClass::DrgPomson) {
                info.drop = 13.0;
            }
            info.speed = if mangler { 1100.0 } else { 1200.0 };
            info.hull = if mangler { 0.0 } else { 1.0 };
            info.hits_players = mangler;
            info.clip = Clip::Line;
            info.splash = mangler;
            info.splash_radius = if mangler { 146.0 } else { 0.0 };
        }
        WeaponClass::Grenadelauncher | WeaponClass::Cannon => {
            info.offset = Vec3::new(16.0, 8.0, -6.0);
            info.pipes = true;
            info.clip = Clip::Hull;
            info.speed = attrib(
                attrib(1200.0, c"mult_projectile_speed"),
                c"mult_projectile_range",
            );
            info.up_speed = 200.0;
            info.gravity = 800.0;
            (info.drag, info.body) = if matches!(class, WeaponClass::Cannon) {
                (0.385 / 1454.0, Some(Body::CANNONBALL))
            } else if attrib(0.0, c"grenade_no_spin") != 0.0 {
                // Loch-n-Load, doesn't spin and its shape isn't known
                (0.175 / 1504.0, None)
            } else {
                (0.12 / 1217.0, Some(Body::GRENADE))
            };
            info.hull = 6.0;
            info.group = group::GRENADES;
            info.hits_players = false;
            let fuse = attrib(2.0, c"fuse_mult");
            info.lifetime = ((fuse / 0.195).floor() + 1.0) * 0.195;
        }
        WeaponClass::Pipebomblauncher => {
            info.offset = Vec3::new(16.0, 8.0, -6.0);
            info.pipes = true;
            info.clip = Clip::Hull;
            let rate = attrib(4.0, c"stickybomb_charge_rate");
            let speed = remap(charge_time(weapon, now), (0.0, rate), (900.0, 2400.0));
            info.speed = attrib(speed, c"mult_projectile_range");
            info.up_speed = 200.0;
            info.gravity = 800.0;
            info.drag = 0.085 / 922.0;
            info.body = Some(Body::STICKYBOMB);
            info.hull = 6.0;
            info.group = group::GRENADES;
            info.hits_players = false;
            info.splash = true;
            info.splash_radius = attrib(146.0, c"mult_explosion_radius");
            info.charge = true;
            info.fires_at = Some(rate);
            info.arm_time = attrib(sticky::live_time(), c"sticky_arm_time");
        }
        WeaponClass::Flaregun => {
            info.offset.y = 12.0;
            info.speed = attrib(2000.0, c"mult_projectile_speed");
            info.gravity = 0.3 * gravity;
        }
        WeaponClass::FlaregunRevenge => {
            info.offset.y = 12.0;
            info.speed = 3000.0;
            info.gravity = 0.45 * gravity;
        }
        WeaponClass::CompoundBow => {
            info.offset = Vec3::new(23.5, 8.0, -3.0);
            let charge = charge_time(weapon, now);
            info.speed = remap(charge, (0.0, 1.0), (1800.0, 2600.0));
            info.gravity = remap(charge, (0.0, 1.0), (0.5, 0.1)) * gravity;
            info.hull = 1.0;
            info.teammates_after = f32::MAX;
            info.headshot = true;
            info.charge = true;
        }
        WeaponClass::Crossbow | WeaponClass::ShotgunBuildingRescue => {
            info.offset = Vec3::new(23.5, 8.0, -3.0);
            info.speed = 2400.0;
            info.gravity = 0.2 * gravity;
            info.hull = 1.0;
            info.teammates_after = f32::MAX;
        }
        _ => return None,
    }

    if flip_viewmodels() {
        info.offset.y = -info.offset.y;
    }
    Some(info)
}

/// A projectile weapon, as each has its own settings
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectileWeapon {
    RocketLauncher,
    DirectHit,
    CowMangler,
    RighteousBison,
    Pomson,
    GrenadeLauncher,
    LooseCannon,
    StickybombLauncher,
    FlareGun,
    Manmelter,
    Huntsman,
    Crossbow,
    RescueRanger,
}

impl ProjectileWeapon {
    pub const ALL: [ProjectileWeapon; 13] = [
        Self::RocketLauncher,
        Self::DirectHit,
        Self::CowMangler,
        Self::RighteousBison,
        Self::Pomson,
        Self::GrenadeLauncher,
        Self::LooseCannon,
        Self::StickybombLauncher,
        Self::FlareGun,
        Self::Manmelter,
        Self::Huntsman,
        Self::Crossbow,
        Self::RescueRanger,
    ];

    pub fn of(weapon: &Weapon) -> Option<ProjectileWeapon> {
        Some(match weapon.weapon_class() {
            WeaponClass::Rocketlauncher => Self::RocketLauncher,
            WeaponClass::RocketlauncherDirecthit => Self::DirectHit,
            WeaponClass::ParticleCannon => Self::CowMangler,
            WeaponClass::Raygun => Self::RighteousBison,
            WeaponClass::DrgPomson => Self::Pomson,
            WeaponClass::Grenadelauncher => Self::GrenadeLauncher,
            WeaponClass::Cannon => Self::LooseCannon,
            WeaponClass::Pipebomblauncher => Self::StickybombLauncher,
            WeaponClass::Flaregun => Self::FlareGun,
            WeaponClass::FlaregunRevenge => Self::Manmelter,
            WeaponClass::CompoundBow => Self::Huntsman,
            WeaponClass::Crossbow => Self::Crossbow,
            WeaponClass::ShotgunBuildingRescue => Self::RescueRanger,
            _ => return None,
        })
    }

    /// Throws its target when it lands or goes off, so the next shot can wait for it
    pub fn throws(self) -> bool {
        matches!(
            self,
            Self::RocketLauncher
                | Self::DirectHit
                | Self::CowMangler
                | Self::GrenadeLauncher
                | Self::LooseCannon
                | Self::StickybombLauncher
        )
    }

    /// Can only be set off some time after it's fired
    pub fn arms(self) -> bool {
        matches!(self, Self::StickybombLauncher)
    }

    /// Heals teammates it hits, so aims at them as well as enemies
    pub fn heals(self) -> bool {
        matches!(self, Self::Crossbow)
    }

    /// Charges while attack is held and fires as it's let go
    pub fn charges(self) -> bool {
        matches!(self, Self::StickybombLauncher | Self::Huntsman)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::RocketLauncher => "Rocket launcher",
            Self::DirectHit => "Direct Hit",
            Self::CowMangler => "Cow Mangler",
            Self::RighteousBison => "Righteous Bison",
            Self::Pomson => "Pomson",
            Self::GrenadeLauncher => "Grenade launcher",
            Self::LooseCannon => "Loose Cannon",
            Self::StickybombLauncher => "Stickybomb launcher",
            Self::FlareGun => "Flare gun",
            Self::Manmelter => "Manmelter",
            Self::Huntsman => "Huntsman",
            Self::Crossbow => "Crusader's Crossbow",
            Self::RescueRanger => "Rescue Ranger",
        }
    }

    pub fn settings(self, weapons: &ProjectileWeaponsConfig) -> &ProjectileWeaponConfig {
        match self {
            Self::RocketLauncher => &weapons.rocket_launcher,
            Self::DirectHit => &weapons.direct_hit,
            Self::CowMangler => &weapons.cow_mangler,
            Self::RighteousBison => &weapons.righteous_bison,
            Self::Pomson => &weapons.pomson,
            Self::GrenadeLauncher => &weapons.grenade_launcher,
            Self::LooseCannon => &weapons.loose_cannon,
            Self::StickybombLauncher => &weapons.stickybomb_launcher,
            Self::FlareGun => &weapons.flare_gun,
            Self::Manmelter => &weapons.manmelter,
            Self::Huntsman => &weapons.huntsman,
            Self::Crossbow => &weapons.crossbow,
            Self::RescueRanger => &weapons.rescue_ranger,
        }
    }

    pub fn settings_mut(
        self,
        weapons: &mut ProjectileWeaponsConfig,
    ) -> &mut ProjectileWeaponConfig {
        match self {
            Self::RocketLauncher => &mut weapons.rocket_launcher,
            Self::DirectHit => &mut weapons.direct_hit,
            Self::CowMangler => &mut weapons.cow_mangler,
            Self::RighteousBison => &mut weapons.righteous_bison,
            Self::Pomson => &mut weapons.pomson,
            Self::GrenadeLauncher => &mut weapons.grenade_launcher,
            Self::LooseCannon => &mut weapons.loose_cannon,
            Self::StickybombLauncher => &mut weapons.stickybomb_launcher,
            Self::FlareGun => &mut weapons.flare_gun,
            Self::Manmelter => &mut weapons.manmelter,
            Self::Huntsman => &mut weapons.huntsman,
            Self::Crossbow => &mut weapons.crossbow,
            Self::RescueRanger => &mut weapons.rescue_ranger,
        }
    }
}

pub fn is_projectile_weapon(weapon: &Weapon) -> bool {
    ProjectileWeapon::of(weapon).is_some()
}

fn flip_viewmodels() -> bool {
    use once_cell::sync::OnceCell;
    static FLIP: OnceCell<Option<crate::types::ConVar>> = OnceCell::new();
    FLIP.get_or_init(|| Interfaces::cvar().find_var("cl_flipviewmodels"))
        .is_some_and(|c| c.float() != 0.0)
}

/// Where the projectile is spawned when fired along `angles`, before the drop
fn spawn_pos(eye: &Vec3, angles: &Vec3, info: &ProjectileInfo) -> Vec3 {
    let (forward, right, up) = angles.angle_vectors();
    *eye + forward * info.offset.x + right * info.offset.y + up * info.offset.z
}

/// Where the projectile starts when fired along `angles`
pub(super) fn fire_pos(eye: &Vec3, angles: &Vec3, info: &ProjectileInfo) -> Vec3 {
    let pos = spawn_pos(eye, angles, info);
    if info.pipes {
        pos
    } else {
        pos - Vec3::new(0.0, 0.0, info.drop)
    }
}

/// How far along the view the crosshair meets something, for all but pipes. A long trace.
pub(super) fn crosshair_distance(localplayer: &Player, eye: &Vec3, angles: &Vec3) -> f32 {
    const RANGE: f32 = 2000.0;
    let end = *eye + angles.angle_vectors().0 * RANGE;
    let filter = TraceFilter::ignore_teammates(localplayer);
    let trace = Interfaces::engine_trace().trace(&Ray::init(eye, &end), mask::SOLID, &filter);
    if trace.did_hit() && trace.fraction > 0.1 {
        trace.fraction * RANGE
    } else {
        RANGE
    }
}

/// Which way the projectile heads when fired along `angles` with the crosshair `distance` away.
/// Rockets and arrows are angled to meet whatever the crosshair is on, pipes go straight.
pub(super) fn fire_heading(
    eye: &Vec3,
    angles: &Vec3,
    info: &ProjectileInfo,
    distance: f32,
) -> Vec3 {
    if info.pipes {
        return *angles;
    }
    let end = *eye + angles.angle_vectors().0 * distance;
    (end - spawn_pos(eye, angles, info)).to_angles()
}

pub(super) fn launch_velocity(angles: &Vec3, info: &ProjectileInfo) -> Vec3 {
    let (forward, _, up) = angles.angle_vectors();
    let v = forward * info.speed + up * info.up_speed;
    if info.pipes && v.length() > MAX_PHYSICS_SPEED {
        return v.normalized() * MAX_PHYSICS_SPEED;
    }
    v
}

const MAX_PHYSICS_SPEED: f32 = 2000.0;
