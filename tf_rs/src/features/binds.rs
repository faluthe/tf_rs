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
    features::movement::AUTOSTRAFE_OFF,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// On while the key is down
    Hold,
    /// Each press flips it
    Toggle,
}

/// `Id: "name", Mode, path.to.key_config, whether what it switches is set to do anything;`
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

            pub fn mode(self) -> Mode {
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
    Aim: "Aimbot", Hold, aimbot.key, |c: &Config| c.aimbot.master;
    Thirdperson: "Thirdperson", Toggle, thirdperson, |_: &Config| true;
    Autostrafe: "Autostrafe", Toggle, autostrafe_key, |c: &Config| c.autostrafe != AUTOSTRAFE_OFF;
}

const COUNT: usize = Bind::ALL.len();

/// Whether each key was down at the last event
static DOWN: [AtomicBool; COUNT] = [const { AtomicBool::new(false) }; COUNT];
/// Whether each bind is on, held or toggled
static ACTIVE: [AtomicBool; COUNT] = [const { AtomicBool::new(false) }; COUNT];

impl Bind {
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
        match bind.mode() {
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
