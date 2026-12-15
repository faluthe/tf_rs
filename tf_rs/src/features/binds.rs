//! Keys that switch a setting, by holding them or by pressing to toggle. Which key and whether
//! it's used are saved in the config, whether it's on is kept here.
//!
//! A new bind is a `KeyConfig` in the config, a line in `binds!` and a `bind` row in the menu.
//! The feature then reads it with `allows` (the setting only applies while the bind is on) or
//! `on` (e.g. to choose between two values).

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use nuklear::{Color, Nuklear, Rect, flags::PanelFlags};

use crate::{
    config::{Config, KeyConfig},
    features::movement::AUTOSTRAFE_OFF,
    interfaces::Interfaces,
};

const WIDTH: f32 = 200.0;
const PAD: f32 = 10.0;
const ROW_GAP: f32 = 4.0;
const ROUNDING: f32 = 7.0;
/// Room left around the card inside its window, for the shadow
const MARGIN: f32 = 4.0;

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

/// Where the list was when it was grabbed, the press stays there while it moves
static GRAB: Mutex<Option<Rect>> = Mutex::new(None);

/// Draw the binds that are on, from SwapWindow. With the menu open it's always shown and can be
/// dragged, returns where to.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    if !config.bind_list {
        return None;
    }
    let editing = Nuklear::should_draw();
    let rows: Vec<(&str, String)> = listed(config)
        .map(|b| {
            let key = b.key(config);
            (b.name(), Nuklear::key_name(key.code, key.is_mouse_button))
        })
        .collect();
    if rows.is_empty() && !editing {
        return None;
    }

    let palette = nk.palette();
    let bg = palette.map_or(Color::hex(0x16171a), |p| p.panel);
    let text = palette.map_or(Color::hex(0xe6e6e6), |p| p.text);
    let dim = palette.map_or(Color::hex(0x9a9a9a), |p| p.text_dim);
    let accent = palette.map_or(Color::hex(0x4c8bf5), |p| p.accent);

    let title_h = nk.font_height(true);
    let body_h = nk.font_height(false);
    let head_h = PAD + title_h + PAD;
    let h =
        head_h + rows.len() as f32 * (body_h + ROW_GAP) + if rows.is_empty() { 0.0 } else { PAD };
    let (left, top) = (config.layout.binds_x as f32, config.layout.binds_y as f32);
    let card = Rect {
        x: left,
        y: top,
        w: WIDTH,
        h,
    };
    let bounds = Rect {
        x: left - MARGIN,
        y: top - MARGIN,
        w: WIDTH + MARGIN * 2.0,
        h: h + MARGIN * 2.0,
    };

    let mut moved = None;
    let flags = PanelFlags::NO_INPUT | PanelFlags::BACKGROUND | PanelFlags::NO_SCROLLBAR;
    if nk.begin_bg("Binds", flags, bounds, Color::TRANSPARENT) {
        // Nuklear keeps a window's own bounds after the first frame
        nk.window_set_bounds("Binds", bounds);

        if editing {
            let (screen_w, screen_h) = Interfaces::engine_client().get_screen_size();
            let mut grab = GRAB.lock().unwrap_or_else(|e| e.into_inner());
            match nk.drag(grab.unwrap_or(card)) {
                Some((dx, dy)) => {
                    grab.get_or_insert(card);
                    moved = Some((
                        (left + dx).clamp(0.0, (screen_w as f32 - WIDTH).max(0.0)),
                        (top + dy).clamp(0.0, (screen_h as f32 - head_h).max(0.0)),
                    ));
                }
                None => *grab = None,
            }
        }

        let shadow = Rect {
            x: card.x - 1.0,
            y: card.y + 2.0,
            w: card.w + 2.0,
            h: card.h + 2.0,
        };
        nk.fill_rect(
            shadow,
            ROUNDING + 1.0,
            Color {
                a: 90,
                ..Color::hex(0x000000)
            },
        );
        nk.fill_rect(card, ROUNDING, Color { a: 240, ..bg });

        nk.draw_text(
            Rect {
                x: card.x + PAD,
                y: card.y + PAD,
                w: WIDTH - PAD * 2.0,
                h: title_h,
            },
            "Binds",
            true,
            text,
        );
        nk.fill_rect(
            Rect {
                x: card.x + PAD,
                y: card.y + head_h - 2.0,
                w: WIDTH - PAD * 2.0,
                h: 2.0,
            },
            1.0,
            accent,
        );

        let mut y = card.y + head_h + PAD / 2.0;
        for (name, key) in &rows {
            let key_w = nk.font_text_width(key, false);
            let key_x = card.x + WIDTH - PAD - key_w;
            nk.draw_text(
                Rect {
                    x: card.x + PAD,
                    y,
                    w: key_x - card.x - PAD * 2.0,
                    h: body_h,
                },
                name,
                false,
                text,
            );
            nk.draw_text(
                Rect {
                    x: key_x,
                    y,
                    w: key_w + 1.0,
                    h: body_h,
                },
                key,
                false,
                dim,
            );
            y += body_h + ROW_GAP;
        }
    }
    nk.end();
    moved
}
