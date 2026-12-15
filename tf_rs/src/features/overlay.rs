//! The look shared by the on-screen panels (notifications, binds, spectators): a rounded card
//! with a shadow, an accent bar down its left and a title over rows of text. With the menu open
//! they're shown even when empty and can be dragged around.

use std::sync::Mutex;

use nuklear::{Color, Nuklear, Rect, flags::PanelFlags};

use crate::interfaces::Interfaces;

pub const ROUNDING: f32 = 7.0;
/// Left edge of text in a card, clear of the accent bar
pub const TEXT_X: f32 = 20.0;
pub const PAD_R: f32 = 12.0;
/// Top of the title in a card
pub const TITLE_Y: f32 = 8.0;
/// Gap between lines of a list
const ROW_GAP: f32 = 3.0;
const PAD_B: f32 = 10.0;
/// Width of every card
pub const WIDTH: f32 = 260.0;
/// Room left around a card inside its window, for the shadow
const MARGIN: f32 = 4.0;

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
}

impl Colors {
    pub fn of(nk: &Nuklear) -> Colors {
        let p = nk.palette();
        Colors {
            bg: p.map_or(Color::hex(0x16171a), |p| p.panel),
            text: p.map_or(Color::hex(0xe6e6e6), |p| p.text),
            dim: p.map_or(Color::hex(0x9a9a9a), |p| p.text_dim),
            accent: p.map_or(Color::hex(0x4c8bf5), |p| p.accent),
        }
    }
}

pub fn faded(color: Color, alpha: f32) -> Color {
    Color {
        a: (color.a as f32 * alpha.clamp(0.0, 1.0)).round() as u8,
        ..color
    }
}

/// Shadow, background and accent bar of a card, `alpha` fades all of it
pub fn card(nk: &Nuklear, r: Rect, colors: &Colors, accent: Color, alpha: f32) {
    let shadow = Rect {
        x: r.x - 1.0,
        y: r.y + 2.0,
        w: r.w + 2.0,
        h: r.h + 2.0,
    };
    nk.fill_rect(
        shadow,
        ROUNDING + 1.0,
        faded(Color::hex(0x000000), 0.35 * alpha),
    );
    nk.fill_rect(
        r,
        ROUNDING,
        faded(
            Color {
                a: 240,
                ..colors.bg
            },
            alpha,
        ),
    );
    let bar = Rect {
        x: r.x + 8.0,
        y: r.y + 10.0,
        w: 3.0,
        h: (r.h - 20.0).max(3.0),
    };
    nk.fill_rect(bar, 1.5, faded(accent, alpha));
}

/// `left` and `right` along a line at `y` across card `r`, `right` against its right edge
pub fn line(
    nk: &Nuklear,
    r: Rect,
    y: f32,
    heading: bool,
    (left, left_color): (&str, Color),
    (right, right_color): (&str, Color),
) {
    let h = nk.font_height(heading);
    let right_w = nk.font_text_width(right, heading);
    let right_x = r.x + r.w - PAD_R - right_w;
    nk.draw_text(
        Rect {
            x: r.x + TEXT_X,
            y,
            w: right_x - r.x - TEXT_X - 8.0,
            h,
        },
        left,
        heading,
        left_color,
    );
    if !right.is_empty() {
        nk.draw_text(
            Rect {
                x: right_x,
                y,
                w: right_w + 1.0,
                h,
            },
            right,
            heading,
            right_color,
        );
    }
}

/// Keeps the press where a panel was grabbed while it follows the mouse
pub struct Grab(Mutex<Option<Rect>>);

impl Grab {
    pub const fn new() -> Grab {
        Grab(Mutex::new(None))
    }

    /// Drag `area`, call inside its window. Returns its new top left, kept on screen down to
    /// `min_h` of it.
    pub fn drag(&self, nk: &Nuklear, area: Rect, min_h: f32) -> Option<(f32, f32)> {
        let mut grab = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match nk.drag(grab.unwrap_or(area)) {
            Some((dx, dy)) => {
                grab.get_or_insert(area);
                Some(clamp_to_screen(area.x + dx, area.y + dy, area.w, min_h))
            }
            None => {
                *grab = None;
                None
            }
        }
    }
}

/// Top left moved so a `w` by `h` panel fits on the screen
pub fn clamp_to_screen(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let (screen_w, screen_h) = Interfaces::engine_client().get_screen_size();
    (
        x.clamp(0.0, (screen_w as f32 - w).max(0.0)),
        y.clamp(0.0, (screen_h as f32 - h).max(0.0)),
    )
}

/// One line of a list: text on the left and right, and the right's color
pub struct Row {
    pub left: String,
    pub right: String,
    pub right_color: Option<Color>,
}

/// A list card titled `title`, in a window of that name, with `side` on the right of the title.
/// Draws nothing while empty unless the menu is open. Returns where it was dragged to.
pub fn list(
    nk: &Nuklear,
    grab: &Grab,
    title: &str,
    side: &str,
    pos: (i32, i32),
    rows: &[Row],
) -> Option<(f32, f32)> {
    let editing = Nuklear::should_draw();
    if rows.is_empty() && !editing {
        return None;
    }
    let colors = Colors::of(nk);
    let title_h = nk.font_height(true);
    let body_h = nk.font_height(false);
    let head_h = TITLE_Y + title_h + TITLE_Y;
    let h = head_h
        + rows.len() as f32 * (body_h + ROW_GAP)
        + if rows.is_empty() {
            0.0
        } else {
            PAD_B - ROW_GAP
        };
    let (x, y) = clamp_to_screen(pos.0 as f32, pos.1 as f32, WIDTH, head_h);
    let r = Rect { x, y, w: WIDTH, h };
    let bounds = Rect {
        x: x - MARGIN,
        y: y - MARGIN,
        w: WIDTH + MARGIN * 2.0,
        h: h + MARGIN * 2.0,
    };

    let mut moved = None;
    let flags = PanelFlags::NO_INPUT | PanelFlags::BACKGROUND | PanelFlags::NO_SCROLLBAR;
    if nk.begin_bg(title, flags, bounds, Color::TRANSPARENT) {
        // Nuklear keeps a window's own bounds after the first frame
        nk.window_set_bounds(title, bounds);
        if editing {
            moved = grab.drag(nk, r, head_h);
        }

        card(nk, r, &colors, colors.accent, 1.0);
        line(
            nk,
            r,
            y + TITLE_Y,
            true,
            (title, colors.accent),
            (side, colors.text),
        );
        let mut line_y = y + head_h;
        for row in rows {
            line(
                nk,
                r,
                line_y,
                false,
                (&row.left, colors.text),
                (&row.right, row.right_color.unwrap_or(colors.dim)),
            );
            line_y += body_h + ROW_GAP;
        }
    }
    nk.end();
    moved
}
