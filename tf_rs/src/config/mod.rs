//! Feature settings, saved to `~/.<name>.tf_rs.cfg`. Nested structs are indented blocks:
//!
//! ```text
//! esp:
//!     master: true
//!     player_enemy:
//!         boxes: true
//! ```

use std::{
    env, fs,
    path::PathBuf,
    sync::{RwLock, RwLockReadGuard, RwLockWriteGuard},
};

use log::{error, info, warn};
use once_cell::sync::Lazy;

use crate::{struct_with_serialize, types::Color};

static C: Lazy<RwLock<Config>> = Lazy::new(|| {
    let cfg = Config::load_or_create("default").unwrap_or_else(|e| {
        error!("Failed to load default config, using defaults: {e:#}");
        Config::default()
    });
    RwLock::new(cfg)
});

static L: Lazy<RwLock<Vec<String>>> = Lazy::new(|| {
    let mut names = Config::get_config_names();
    if let Some(pos) = names.iter().position(|s| s == "default") {
        names.swap(0, pos);
    }
    RwLock::new(names)
});

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct Config {
        pub bunnyhop: bool,
        pub autostrafe: usize,
        pub autostrafe_key: KeyConfig,
        pub esp: ESPConfig,
        pub aimbot: AimbotConfig,
        pub backtrack: BacktrackConfig,
        pub crits: CritsConfig,
        pub no_spread: NoSpreadConfig,
        pub thirdperson: KeyConfig,
        pub spectator_list: bool,
        pub bind_list: bool,
        pub blast_jump_indicator: bool,
        pub no_zoom: bool,
        pub remove_scope: bool,
        pub colors: ColorsConfig,
        pub menu: MenuConfig,
        pub layout: LayoutConfig,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct LayoutConfig {
        /// Top left of the newest notification once it has slid in, in pixels
        pub notifications_x: i32,
        pub notifications_y: i32,
        /// Top left of the bind list
        pub binds_x: i32,
        pub binds_y: i32,
        /// Top left of the spectator list, kept on screen
        pub spectators_x: i32,
        pub spectators_y: i32,
        /// Top left of the crit indicator
        pub crits_x: i32,
        pub crits_y: i32,
        /// Top left of the no spread indicator
        pub no_spread_x: i32,
        pub no_spread_y: i32,
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct CritsConfig {
        /// Makes attacks crit while it's on
        pub key: KeyConfig,
        /// Make melee attacks crit without the key
        pub melee: bool,
        /// Keep attacks from critting on their own, saving the crit for when it's wanted
        pub avoid: bool,
        pub indicator: bool,
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct NoSpreadConfig {
        /// Aim bullets so they land where we look
        pub hitscan: bool,
        /// The same for projectiles
        pub projectile: bool,
        pub indicator: bool,
    }
}

impl Default for LayoutConfig {
    fn default() -> Self {
        LayoutConfig {
            notifications_x: 60,
            notifications_y: 300,
            binds_x: 60,
            binds_y: 700,
            // Against the right edge
            spectators_x: i32::MAX,
            spectators_y: 360,
            crits_x: 60,
            crits_y: 500,
            no_spread_x: 60,
            no_spread_y: 640,
        }
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct MenuConfig {
        /// Index into `features::theme::THEMES`
        pub theme: usize,
        /// Index into `nuklear::Font::ALL`
        pub font: usize,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct EspColorConfig {
        pub use_team_colors: bool,
        pub enemy: Color,
        pub friendly: Color,
    }
}

impl Default for EspColorConfig {
    fn default() -> Self {
        EspColorConfig {
            use_team_colors: true,
            // Match rgba::RED (220, 45, 35)
            enemy: Color::hex(0xdc2d23),
            // Match rgba::BLUE (40, 110, 240)
            friendly: Color::hex(0x286ef0),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    /// Box and name colors of one building type for each team
    pub struct BuildingColorConfig {
        pub enemy_box: Color,
        pub enemy_name: Color,
        pub friendly_box: Color,
        pub friendly_name: Color,
    }
}

impl Default for BuildingColorConfig {
    fn default() -> Self {
        BuildingColorConfig {
            enemy_box: Color::hex(0xdc2d23),
            enemy_name: Color::hex(0xdc2d23),
            friendly_box: Color::hex(0x286ef0),
            friendly_name: Color::hex(0x286ef0),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct BuildingsColorsConfig {
        pub use_team_colors: bool,
        pub sentry: BuildingColorConfig,
        pub dispenser: BuildingColorConfig,
        pub teleporter: BuildingColorConfig,
    }
}

impl Default for BuildingsColorsConfig {
    fn default() -> Self {
        BuildingsColorsConfig {
            use_team_colors: true,
            sentry: BuildingColorConfig::default(),
            dispenser: BuildingColorConfig::default(),
            teleporter: BuildingColorConfig::default(),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct PlayerCategoryColors {
        pub category1: Color,
        pub category2: Color,
        pub category3: Color,
        pub category4: Color,
    }
}

impl Default for PlayerCategoryColors {
    fn default() -> Self {
        PlayerCategoryColors {
            // purple
            category1: Color::hex(0xa020f0),
            // yellow
            category2: Color::hex(0xffeb04),
            // cyan
            category3: Color::hex(0x00eded),
            // pink
            category4: Color::hex(0xff69b4),
        }
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct ColorsConfig {
        pub boxes: EspColorConfig,
        pub names: EspColorConfig,
        pub buildings: BuildingsColorsConfig,
        pub player_categories: PlayerCategoryColors,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct ESPConfig {
        pub master: bool,
        pub player_enemy: EntityESPConfig,
        pub player_friendly: EntityESPConfig,
        pub sentry_enemy: EntityESPConfig,
        pub sentry_friendly: EntityESPConfig,
        pub dispenser_enemy: EntityESPConfig,
        pub dispenser_friendly: EntityESPConfig,
        pub teleporter_enemy: EntityESPConfig,
        pub teleporter_friendly: EntityESPConfig,
        pub aimbot_target: bool,
        pub conds: CondsDisplayConfig,
        pub ignore_invis: bool,
        pub chams: ChamsConfig,
        pub glow: GlowConfig,
        pub health: PickupESPConfig,
        pub ammo: PickupESPConfig,
    }
}

impl Default for ESPConfig {
    fn default() -> Self {
        ESPConfig {
            master: false,
            player_enemy: Default::default(),
            player_friendly: Default::default(),
            sentry_enemy: Default::default(),
            sentry_friendly: Default::default(),
            dispenser_enemy: Default::default(),
            dispenser_friendly: Default::default(),
            teleporter_enemy: Default::default(),
            teleporter_friendly: Default::default(),
            aimbot_target: false,
            conds: Default::default(),
            ignore_invis: false,
            chams: Default::default(),
            glow: Default::default(),
            health: PickupESPConfig::new(Color::hex(HEALTH_COLOR)),
            ammo: PickupESPConfig::new(Color::hex(AMMO_COLOR)),
        }
    }
}

/// Health packs and ammo boxes by default
const HEALTH_COLOR: u32 = 0x60ff60;
const AMMO_COLOR: u32 = 0xd0d0d0;

struct_with_serialize! {
    #[derive(Clone)]
    pub struct PickupESPConfig {
        pub names: bool,
        /// How long until it's back while it's picked up
        pub timer: bool,
        pub name_color: Color,
        pub timer_color: Color,
    }
}

impl PickupESPConfig {
    fn new(color: Color) -> Self {
        PickupESPConfig {
            names: false,
            timer: false,
            name_color: color,
            timer_color: color,
        }
    }

    pub fn bool(&self) -> bool {
        self.names || self.timer
    }
}

impl Default for PickupESPConfig {
    fn default() -> Self {
        PickupESPConfig::new(Color::hex(0xffffff))
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct ChamsConfig {
        pub enabled: bool,
        pub enemy: ChamsGroupConfig,
        pub friendly: ChamsGroupConfig,
        pub local: ChamsGroupConfig,
        pub building_enemy: ChamsGroupConfig,
        pub building_friendly: ChamsGroupConfig,
        pub category1: ChamsGroupConfig,
        pub category2: ChamsGroupConfig,
        pub category3: ChamsGroupConfig,
        pub category4: ChamsGroupConfig,
        pub hands: ChamsGroupConfig,
        pub weapon: ChamsGroupConfig,
        pub backtrack: ChamsGroupConfig,
        pub backtrack_target: ChamsGroupConfig,
        pub aimbot_target: ChamsTargetConfig,
        pub health: ChamsGroupConfig,
        pub ammo: ChamsGroupConfig,
    }
}

impl Default for ChamsConfig {
    fn default() -> Self {
        let categories = PlayerCategoryColors::default();
        ChamsConfig {
            enabled: false,
            enemy: ChamsGroupConfig::new(true, 0xff4040, 0x9a0000),
            friendly: ChamsGroupConfig::new(false, 0x40ff40, 0x008a00),
            local: ChamsGroupConfig::new(false, 0xffffff, 0x808080),
            building_enemy: ChamsGroupConfig::new(false, 0xffa500, 0x9a5a00),
            building_friendly: ChamsGroupConfig::new(false, 0x40c0ff, 0x005f8a),
            category1: ChamsGroupConfig::from_color(categories.category1),
            category2: ChamsGroupConfig::from_color(categories.category2),
            category3: ChamsGroupConfig::from_color(categories.category3),
            category4: ChamsGroupConfig::from_color(categories.category4),
            hands: ChamsGroupConfig::new(false, 0x8080ff, 0x8080ff),
            weapon: ChamsGroupConfig::new(false, 0xffffff, 0xffffff),
            backtrack: ChamsGroupConfig {
                visible_color: Color {
                    a: 90,
                    ..Color::hex(0xffffff)
                },
                occluded_color: Color {
                    a: 50,
                    ..Color::hex(0xffffff)
                },
                ..ChamsGroupConfig::new(false, 0, 0)
            },
            backtrack_target: ChamsGroupConfig {
                visible_color: Color {
                    a: 140,
                    ..Color::hex(0xffd000)
                },
                occluded_color: Color {
                    a: 90,
                    ..Color::hex(0xffd000)
                },
                ..ChamsGroupConfig::new(false, 0, 0)
            },
            aimbot_target: ChamsTargetConfig::default(),
            health: ChamsGroupConfig::new(false, HEALTH_COLOR, 0x208a20),
            ammo: ChamsGroupConfig::new(false, AMMO_COLOR, 0x707070),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct GlowConfig {
        pub enabled: bool,
        /// Outline width in pixels
        pub thickness: i32,
        pub enemy: GlowGroupConfig,
        pub friendly: GlowGroupConfig,
        pub local: GlowGroupConfig,
        pub building_enemy: GlowGroupConfig,
        pub building_friendly: GlowGroupConfig,
        pub category1: GlowGroupConfig,
        pub category2: GlowGroupConfig,
        pub category3: GlowGroupConfig,
        pub category4: GlowGroupConfig,
        pub aimbot_target: GlowGroupConfig,
        pub health: GlowGroupConfig,
        pub ammo: GlowGroupConfig,
    }
}

impl Default for GlowConfig {
    fn default() -> Self {
        let categories = PlayerCategoryColors::default();
        GlowConfig {
            enabled: false,
            thickness: 1,
            enemy: GlowGroupConfig::new(true, Color::hex(0xff4040)),
            friendly: GlowGroupConfig::new(false, Color::hex(0x40ff40)),
            local: GlowGroupConfig::new(false, Color::hex(0xffffff)),
            building_enemy: GlowGroupConfig::new(false, Color::hex(0xffa500)),
            building_friendly: GlowGroupConfig::new(false, Color::hex(0x40c0ff)),
            category1: GlowGroupConfig::new(false, categories.category1),
            category2: GlowGroupConfig::new(false, categories.category2),
            category3: GlowGroupConfig::new(false, categories.category3),
            category4: GlowGroupConfig::new(false, categories.category4),
            aimbot_target: GlowGroupConfig::new(false, Color::hex(0xffd000)),
            health: GlowGroupConfig::new(false, Color::hex(HEALTH_COLOR)),
            ammo: GlowGroupConfig::new(false, Color::hex(AMMO_COLOR)),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone, Copy)]
    pub struct GlowGroupConfig {
        pub enabled: bool,
        pub color: Color,
    }
}

impl GlowGroupConfig {
    fn new(enabled: bool, color: Color) -> Self {
        GlowGroupConfig { enabled, color }
    }
}

impl Default for GlowGroupConfig {
    fn default() -> Self {
        GlowGroupConfig::new(false, Color::hex(0xffffff))
    }
}

struct_with_serialize! {
    // Colors the aimbot target's chams are drawn in instead of its group's, with its group's
    // materials
    #[derive(Clone, Copy)]
    pub struct ChamsTargetConfig {
        pub visible: bool,
        pub occluded: bool,
        pub visible_color: Color,
        pub occluded_color: Color,
    }
}

impl Default for ChamsTargetConfig {
    fn default() -> Self {
        ChamsTargetConfig {
            visible: false,
            occluded: false,
            visible_color: Color::hex(0xffd000),
            occluded_color: Color::hex(0x9a7d00),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone, Copy)]
    pub struct ChamsLayerConfig {
        /// An overlay in use, one that isn't is never drawn
        pub enabled: bool,
        // Index into chams::MATERIALS
        pub material: usize,
        // Draw where the entity can be seen
        pub visible: bool,
        // Draw through walls
        pub occluded: bool,
        pub visible_color: Color,
        pub occluded_color: Color,
    }
}

impl Default for ChamsLayerConfig {
    fn default() -> Self {
        ChamsLayerConfig {
            enabled: false,
            material: 0,
            visible: false,
            occluded: false,
            visible_color: Color::hex(0xffffff),
            occluded_color: Color::hex(0xffffff),
        }
    }
}

/// Mutable access to one layer of a group
pub struct ChamsLayerMut<'a> {
    pub visible: &'a mut bool,
    pub occluded: &'a mut bool,
    pub visible_color: &'a mut Color,
    pub occluded_color: &'a mut Color,
}

impl ChamsLayerConfig {
    fn as_mut(&mut self) -> ChamsLayerMut<'_> {
        ChamsLayerMut {
            visible: &mut self.visible,
            occluded: &mut self.occluded,
            visible_color: &mut self.visible_color,
            occluded_color: &mut self.occluded_color,
        }
    }
}

struct_with_serialize! {
    #[derive(Clone, Copy)]
    pub struct ChamsGroupConfig {
        /// The first layer, its fields stay at this level so configs from before layers load.
        /// Without a visible pass on any layer the normal model is drawn where it can be seen
        pub material: usize,
        pub visible: bool,
        pub occluded: bool,
        pub visible_color: Color,
        pub occluded_color: Color,
        // Drawn on top of the first layer, in order
        pub overlay1: ChamsLayerConfig,
        pub overlay2: ChamsLayerConfig,
    }
}

impl ChamsGroupConfig {
    pub const LAYERS: usize = 3;

    fn new(enabled: bool, visible: u32, occluded: u32) -> Self {
        ChamsGroupConfig {
            material: 0,
            visible: enabled,
            occluded: enabled,
            visible_color: Color::hex(visible),
            occluded_color: Color::hex(occluded),
            overlay1: ChamsLayerConfig::default(),
            overlay2: ChamsLayerConfig::default(),
        }
    }

    fn from_color(color: Color) -> Self {
        let dim = |c: u8| (c as u16 * 3 / 5) as u8;
        ChamsGroupConfig {
            visible_color: color,
            occluded_color: Color {
                r: dim(color.r),
                g: dim(color.g),
                b: dim(color.b),
                a: color.a,
            },
            ..ChamsGroupConfig::new(false, 0, 0)
        }
    }

    /// Every layer, bottom first. Overlays not in use have both passes off.
    pub fn layers(&self) -> [ChamsLayerConfig; Self::LAYERS] {
        let overlay = |l: ChamsLayerConfig| ChamsLayerConfig {
            visible: l.enabled && l.visible,
            occluded: l.enabled && l.occluded,
            ..l
        };
        [
            ChamsLayerConfig {
                enabled: true,
                material: self.material,
                visible: self.visible,
                occluded: self.occluded,
                visible_color: self.visible_color,
                occluded_color: self.occluded_color,
            },
            overlay(self.overlay1),
            overlay(self.overlay2),
        ]
    }

    pub fn layer_mut(&mut self, index: usize) -> ChamsLayerMut<'_> {
        match index {
            0 => ChamsLayerMut {
                visible: &mut self.visible,
                occluded: &mut self.occluded,
                visible_color: &mut self.visible_color,
                occluded_color: &mut self.occluded_color,
            },
            1 => self.overlay1.as_mut(),
            _ => self.overlay2.as_mut(),
        }
    }

    pub fn active(&self) -> bool {
        self.layers().iter().any(|l| l.visible || l.occluded)
    }
}

impl Default for ChamsGroupConfig {
    fn default() -> Self {
        ChamsGroupConfig::new(false, 0xffffff, 0xffffff)
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct CondDisplayConfig {
        pub enabled: bool,
        pub color: Color,
    }
}

impl Default for CondDisplayConfig {
    fn default() -> Self {
        CondDisplayConfig {
            enabled: true,
            color: Color::hex(0xffffff),
        }
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct CondsDisplayConfig {
        pub disguised: CondDisplayConfig,
        pub taunting: CondDisplayConfig,
        pub zoomed: CondDisplayConfig,
        pub invisible: CondDisplayConfig,
        pub milked: CondDisplayConfig,
        pub ubercharged: CondDisplayConfig,
        pub mg: CondDisplayConfig,
        pub butter: CondDisplayConfig,
        pub category: bool,
        /// Whether teammates get condition labels too
        pub teammates: bool,
    }
}

impl Default for CondsDisplayConfig {
    fn default() -> Self {
        CondsDisplayConfig {
            disguised: Default::default(),
            taunting: Default::default(),
            zoomed: Default::default(),
            invisible: Default::default(),
            milked: Default::default(),
            ubercharged: Default::default(),
            mg: Default::default(),
            butter: Default::default(),
            category: false,
            teammates: true,
        }
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct EntityESPConfig {
        pub boxes: bool,
        pub names: bool,
        pub health: bool,
        /// Health as a number over the health bar
        pub health_number: bool,
        pub conds: bool,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct AimbotConfig {
        pub master: bool,
        pub silent_aim: bool,
        pub building_aim: bool,
        pub key: KeyConfig,
        /// With the aim key on, also aim shots fired normally
        pub aim_when_firing: bool,
        pub fov: i32,
        /// Narrow the field of view, and for projectiles raise the hit chance, the further away a
        /// target is, from `close_range` to `far_range`. `fov` and each weapon's hit chance apply
        /// up close and far away respectively.
        pub range_scale: bool,
        pub close_range: i32,
        pub far_range: i32,
        /// Field of view at `far_range` and beyond
        pub far_fov: i32,
        /// Percent of the weapon's hit chance a projectile shot needs at `close_range` and closer
        pub close_hit_chance: i32,
        pub draw_fov: bool,
        pub fov_color: Color,
        pub ignore: IgnoreConfig,
        /// Player categories aimed at before anyone else
        pub prioritize: CategorySet,
        pub disable_when_spectated: usize,
        /// Keeps the aimbot on while spectated
        pub spectated_key: KeyConfig,
        /// Turns the aimbot off, all but auto detonate
        pub disable_key: KeyConfig,
        pub melee: bool,
        /// Keep the medigun on the teammates in range that need it most
        pub medigun: bool,
        /// Player categories the medigun heals before anyone else
        pub medigun_prioritize: CategorySet,
        pub auto_swing: bool,
        pub swing_prediction: bool,
        pub auto_backstab: bool,
        /// Predict players turning as they move on the ground
        pub strafe_ground: bool,
        /// Predict players turning as they move in the air
        pub strafe_air: bool,
        pub projectile: bool,
        /// How far ahead to simulate targets for projectiles, in milliseconds
        pub max_sim_time: i32,
        /// Only take projectile shots aimed at a point inside the field of view, not just at a target
        /// that is inside it now
        pub aim_inside_fov: bool,
        /// Hit chance and waiting, for each projectile weapon
        pub weapons: ProjectileWeaponsConfig,
        /// Switches whether the aim key charges the weapons set to
        pub charge_key: KeyConfig,
        /// Hit surfaces near targets that explosives can't hit directly
        pub splash: bool,
        pub auto_detonate: bool,
        pub draw_prediction: bool,
        /// Fired shots and where they land
        pub shot_path_color: Color,
        /// How where a fired shot lands is marked, a cube or a player sized box
        pub shot_marker: usize,
        /// Where the target of a fired shot was predicted to go
        pub target_path_color: Color,
        /// How long a fired shot's paths stay before they start to fade out, in milliseconds
        pub shot_fade_delay: i32,
        /// Draw where a shot along the view would go, every frame
        pub draw_view_path: bool,
        pub view_path_color: Color,
        /// How where the view path ends is marked, a cube or a square lying on the surface
        pub view_path_marker: usize,
        /// Draw where the shot the aimbot would take lands, before it's fired
        pub draw_aim_point: bool,
        pub aim_point_color: Color,
        /// How the aim point is marked, a cube or a crosshair
        pub aim_point_marker: usize,
        /// A notification and log line for each projectile shot, hit or miss
        pub shot_notifications: bool,
    }
}

struct_with_serialize! {
    /// Players the aimbot leaves alone
    #[derive(Default, Clone)]
    pub struct IgnoreConfig {
        pub invisible: bool,
        pub ubercharged: bool,
        pub categories: CategorySet,
    }
}

struct_with_serialize! {
    /// Some of the player categories
    #[derive(Default, Clone)]
    pub struct CategorySet {
        pub category1: bool,
        pub category2: bool,
        pub category3: bool,
        pub category4: bool,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct ProjectileWeaponConfig {
        /// Least chance in percent a shot aimed by the key must have to land, 0 takes every shot
        pub hit_chance: i32,
        /// Hold fire on a target until our explosive already on its way to them lands
        pub wait_for_shot: bool,
        /// Charge while the aim key is held, otherwise only start one once there's a shot and let
        /// go right away. Only for weapons that charge.
        pub charge: bool,
        /// Aim at where the target will be once the projectile can go off rather than when it gets
        /// there. Only for weapons whose projectiles have to arm.
        pub wait_for_arm: bool,
        /// Player categories aimed at first in place of the aimbot's own. Only for weapons that
        /// aim at teammates too.
        pub prioritize: CategorySet,
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct ProjectileWeaponsConfig {
        pub rocket_launcher: ProjectileWeaponConfig,
        pub direct_hit: ProjectileWeaponConfig,
        pub cow_mangler: ProjectileWeaponConfig,
        pub righteous_bison: ProjectileWeaponConfig,
        pub pomson: ProjectileWeaponConfig,
        pub grenade_launcher: ProjectileWeaponConfig,
        pub loose_cannon: ProjectileWeaponConfig,
        pub stickybomb_launcher: ProjectileWeaponConfig,
        pub flare_gun: ProjectileWeaponConfig,
        pub manmelter: ProjectileWeaponConfig,
        pub huntsman: ProjectileWeaponConfig,
        pub crossbow: ProjectileWeaponConfig,
        pub rescue_ranger: ProjectileWeaponConfig,
    }
}

struct_with_serialize! {
    #[derive(Clone)]
    pub struct BacktrackConfig {
        pub enabled: bool,
        pub length: i32,
        pub fake_ping: i32,
        pub disable_interpolation: bool,
    }
}

impl CategorySet {
    /// Whether the category with index `category` is in the set, 0 being no category
    pub fn contains(&self, category: usize) -> bool {
        match category {
            1 => self.category1,
            2 => self.category2,
            3 => self.category3,
            4 => self.category4,
            _ => false,
        }
    }

    pub fn any(&self) -> bool {
        self.category1 || self.category2 || self.category3 || self.category4
    }

    /// Take the categories in `other` out of the set
    pub fn remove(&mut self, other: &CategorySet) {
        self.category1 &= !other.category1;
        self.category2 &= !other.category2;
        self.category3 &= !other.category3;
        self.category4 &= !other.category4;
    }
}

impl Default for ProjectileWeaponConfig {
    fn default() -> Self {
        ProjectileWeaponConfig {
            hit_chance: 0,
            wait_for_shot: false,
            charge: true,
            wait_for_arm: true,
            prioritize: Default::default(),
        }
    }
}

impl Default for AimbotConfig {
    fn default() -> Self {
        AimbotConfig {
            master: false,
            silent_aim: false,
            building_aim: false,
            key: KeyConfig::default(),
            aim_when_firing: false,
            fov: 0,
            range_scale: false,
            close_range: 400,
            far_range: 2000,
            far_fov: 5,
            close_hit_chance: 25,
            draw_fov: false,
            fov_color: Color::hex(0xffffff),
            ignore: Default::default(),
            prioritize: Default::default(),
            disable_when_spectated: 0,
            spectated_key: KeyConfig::default(),
            disable_key: KeyConfig::default(),
            melee: false,
            medigun: false,
            medigun_prioritize: Default::default(),
            auto_swing: false,
            swing_prediction: false,
            auto_backstab: false,
            strafe_ground: true,
            strafe_air: true,
            projectile: false,
            max_sim_time: 2000,
            aim_inside_fov: false,
            weapons: Default::default(),
            charge_key: KeyConfig::default(),
            splash: true,
            auto_detonate: false,
            draw_prediction: false,
            shot_path_color: Color::hex(0xffd000),
            shot_marker: 0,
            target_path_color: Color::hex(0xffffff),
            shot_fade_delay: 5000,
            draw_view_path: false,
            view_path_color: Color::hex(0x00c8ff),
            view_path_marker: 0,
            draw_aim_point: false,
            aim_point_color: Color::hex(0xffd000),
            aim_point_marker: 0,
            shot_notifications: false,
        }
    }
}

impl Default for BacktrackConfig {
    fn default() -> Self {
        BacktrackConfig {
            enabled: false,
            length: 200,
            fake_ping: 0,
            disable_interpolation: true,
        }
    }
}

struct_with_serialize! {
    #[derive(Default, Clone)]
    pub struct KeyConfig {
        pub use_key: bool,
        /// Hold or toggle, see `Bind::mode`
        pub mode: usize,
        pub is_mouse_button: bool,
        pub code: u32,
    }
}

impl Config {
    pub fn write() -> RwLockWriteGuard<'static, Config> {
        C.write().unwrap()
    }

    pub fn read() -> RwLockReadGuard<'static, Config> {
        C.read().unwrap()
    }

    pub fn list_configs() -> RwLockReadGuard<'static, Vec<String>> {
        L.read().unwrap()
    }

    pub fn refresh_configs() {
        let mut w = L.write().unwrap();
        w.clear();
        w.extend(Config::get_config_names());
        if let Some(pos) = w.iter().position(|s| s == "default") {
            w.swap(0, pos);
        }
        info!("Refreshed config list, found {}", w.len());
    }

    // TODO: Clean this up
    fn get_config_names() -> Vec<String> {
        let home = match env::var("HOME") {
            Ok(h) => h,
            Err(e) => {
                warn!("Can't list configs, HOME is unset: {e}");
                return Vec::new();
            }
        };
        let mut configs = Vec::new();
        let dir = match fs::read_dir(&home) {
            Ok(d) => d,
            Err(e) => {
                warn!("Can't list configs in {home}: {e}");
                return Vec::new();
            }
        };
        for entry in dir.flatten() {
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with('.') && file_name.ends_with(".tf_rs.cfg") {
                configs.push(file_name.to_string());
            }
        }

        configs
            .iter()
            .map(|s| {
                s.trim_start_matches('.')
                    .trim_end_matches(".tf_rs.cfg")
                    .to_string()
            })
            .collect()
    }

    pub fn load(&mut self, name: &str) -> anyhow::Result<()> {
        let path = Config::get_path(name)?;

        let s = fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("Failed to read {}: {e}", path.display()))?;
        *self = s
            .parse::<Config>()
            .map_err(|e| anyhow::anyhow!("Failed to parse {}: {e}", path.display()))?;

        info!("Loaded config {name}");
        Ok(())
    }

    pub fn save(&self, name: &str) -> anyhow::Result<()> {
        let path = Config::get_path(name)?;

        fs::write(&path, self.to_string())
            .map_err(|e| anyhow::anyhow!("Failed to write {}: {e}", path.display()))?;

        info!("Saved config {name}");
        Ok(())
    }

    fn load_or_create(name: &str) -> anyhow::Result<Self> {
        let path = Config::get_path(name)?;

        if path.exists() {
            match fs::read_to_string(&path) {
                Ok(s) => match s.parse::<Config>() {
                    Ok(cfg) => {
                        info!("Loaded config {name}");
                        return Ok(cfg);
                    }
                    Err(e) => warn!(
                        "Failed to parse {}, overwriting with defaults: {e}",
                        path.display()
                    ),
                },
                Err(e) => warn!(
                    "Failed to read {}, overwriting with defaults: {e}",
                    path.display()
                ),
            }
        }

        let cfg = Config::default();

        fs::write(&path, cfg.to_string())
            .map_err(|e| anyhow::anyhow!("Failed to write {}: {e}", path.display()))?;
        info!("Created config {name} at {}", path.display());

        Ok(cfg)
    }

    fn get_path(name: &str) -> anyhow::Result<PathBuf> {
        let home = env::var("HOME")?;

        let mut path = PathBuf::from(home);
        path.push(format!(".{}.tf_rs.cfg", name));

        Ok(path)
    }
}

impl EntityESPConfig {
    pub fn bool(&self) -> bool {
        self.boxes || self.names || self.health || self.health_number || self.conds
    }
}
