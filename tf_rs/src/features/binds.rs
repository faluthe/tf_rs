//! Keys that switch a setting, by holding them or by pressing to toggle. Which key and whether
//! it's used are saved in the config, whether it's on is kept here.
//!
//! A new bind is a `KeyConfig` in the config, a line in `binds!` and a `bind` row in the menu.
//! The feature then reads it with `allows` (the setting only applies while the bind is on) or
//! `on` (e.g. to choose between two values).

use std::sync::atomic::{AtomicBool, Ordering};

use nuklear::Nuklear;

use crate::{
    config::{Config, KeyConfig},
    features::{
        movement::AUTOSTRAFE_OFF,
        overlay::{self, Grab, Row},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// On while the key is down
    Hold,
    /// Each press flips it
    Toggle,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Hold, Mode::Toggle];
    pub const NAMES: [&str; 2] = ["Hold", "Toggle"];
}

/// `Id: "name", default Mode, path.to.key_config, whether what it switches is set to do anything;`
macro_rules! binds {
    ($($id:ident: $name:literal, $mode:ident, $($key:ident).+, $shown:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Bind {
            $($id),*
        }

        impl Bind {
            pub const ALL: &[Bind] = &[$(Bind::$id),*];

            /// Shown in the binds list
            pub fn name(self) -> &'static str {
                match self {
                    $(Bind::$id => $name),*
                }
            }

            /// Mode used until one is picked in the menu
            fn default_mode(self) -> Mode {
                match self {
                    $(Bind::$id => Mode::$mode),*
                }
            }

            pub fn key(self, c: &Config) -> &KeyConfig {
                match self {
                    $(Bind::$id => &c.$($key).+),*
                }
            }

            pub fn key_mut(self, c: &mut Config) -> &mut KeyConfig {
                match self {
                    $(Bind::$id => &mut c.$($key).+),*
                }
            }

            /// Whether what it switches is set to do anything, so it's worth listing
            fn shown(self, c: &Config) -> bool {
                match self {
                    $(Bind::$id => ($shown)(c)),*
                }
            }
        }
    };
}

binds! {
    Aim: "Aimbot", Hold, aimbot.key, |c: &Config| {
        c.aimbot.master && !Bind::AimDisable.on(c)
    };
    AimDisable: "Aimbot disabled", Toggle, aimbot.disable_key, |c: &Config| c.aimbot.master;
    AimSpectated: "Aim while spectated", Toggle, aimbot.spectated_key, |c: &Config| {
        c.aimbot.master && c.aimbot.disable_when_spectated != 0 && !Bind::AimDisable.on(c)
    };
    Crit: "Force crits", Hold, crits.key, |_: &Config| true;
    Thirdperson: "Thirdperson", Toggle, thirdperson, |_: &Config| true;
    Autostrafe: "Autostrafe", Toggle, autostrafe_key, |c: &Config| c.autostrafe != AUTOSTRAFE_OFF;
    Charge: "Charge", Toggle, aimbot.charge_key, |c: &Config| {
        let a = &c.aimbot;
        let charge = a.weapons.stickybomb_launcher.charge || a.weapons.huntsman.charge;
        a.master && a.projectile && a.key.use_key && charge
    };
}

const COUNT: usize = Bind::ALL.len();

/// Whether each key was down at the last event
static DOWN: [AtomicBool; COUNT] = [const { AtomicBool::new(false) }; COUNT];
/// Whether each bind is on, held or toggled
static ACTIVE: [AtomicBool; COUNT] = [const { AtomicBool::new(false) }; COUNT];

impl Bind {
    /// `KeyConfig::mode` is 0 for the bind's default, otherwise one past the index in `Mode::ALL`
    pub fn mode(self, c: &Config) -> Mode {
        match self.key(c).mode {
            0 => self.default_mode(),
            m => Mode::ALL.get(m - 1).copied().unwrap_or(self.default_mode()),
        }
    }

    pub fn set_mode(self, c: &mut Config, mode: Mode) {
        self.key_mut(c).mode = Mode::ALL.iter().position(|&m| m == mode).unwrap_or(0) + 1;
    }

    /// Held or toggled on, whether or not the bind is used
    pub fn active(self) -> bool {
        ACTIVE[self as usize].load(Ordering::Relaxed)
    }

    /// The bind is used and on
    pub fn on(self, c: &Config) -> bool {
        self.key(c).use_key && self.active()
    }

    /// Whether the setting it switches applies: always without the bind, only while on with it
    pub fn allows(self, c: &Config) -> bool {
        !self.key(c).use_key || self.active()
    }
}

/// Read the bound keys, from PollEvent while the menu isn't taking input
pub fn update(config: &Config) {
    for &bind in Bind::ALL {
        let key = bind.key(config);
        let i = bind as usize;
        let down = key.use_key && Nuklear::is_input_pressed(key.code, key.is_mouse_button);
        let was_down = DOWN[i].swap(down, Ordering::Relaxed);
        if !key.use_key {
            // Turned off from the menu, a toggle starts off again next time
            ACTIVE[i].store(false, Ordering::Relaxed);
            continue;
        }
        match bind.mode(config) {
            Mode::Hold => ACTIVE[i].store(down, Ordering::Relaxed),
            Mode::Toggle => {
                if down && !was_down {
                    ACTIVE[i].fetch_xor(true, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Binds that are on and switch something that's set up
pub fn listed(config: &Config) -> impl Iterator<Item = Bind> + '_ {
    Bind::ALL
        .iter()
        .copied()
        .filter(|b| b.on(config) && b.shown(config))
}

static GRAB: Grab = Grab::new();

/// Draw the binds that are on, from SwapWindow. Returns where the list was dragged to.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    if !config.bind_list {
        return None;
    }
    let rows: Vec<Row> = listed(config)
        .map(|b| {
            let key = b.key(config);
            Row {
                left: b.name().to_string(),
                right: Nuklear::key_name(key.code, key.is_mouse_button),
                right_color: None,
            }
        })
        .collect();
    let pos = (config.layout.binds_x, config.layout.binds_y);
    overlay::list(nk, &GRAB, "Binds", "", pos, &rows)
}
