//! Cards stacked down the left of the screen that slide in, wait and fade out. The newest is on
//! top, the rest ease down to make room and close up when one leaves. With the menu open the
//! area they go in is shown and can be dragged around.

use std::{sync::Mutex, time::Instant};

use nuklear::{Color, Nuklear, Rect, flags::PanelFlags};

use crate::interfaces::Interfaces;

/// Seconds a card is shown for, sliding in included
const LIFETIME: f32 = 4.5;
const ENTER: f32 = 0.28;
const EXIT: f32 = 0.35;
/// More than this and the oldest start leaving early
const MAX_SHOWN: usize = 5;

const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 50.0;
const GAP: f32 = 8.0;
const ROUNDING: f32 = 7.0;
/// How far a card slides while entering and leaving
const SLIDE: f32 = 36.0;
/// Room left around the cards inside their window, for its padding, the shadow and the slide
const MARGIN: f32 = 24.0;

#[derive(Clone, Copy)]
pub enum Kind {
    Good,
    Bad,
}

impl Kind {
    fn color(self) -> Color {
        match self {
            Kind::Good => Color::hex(0x4cc38a),
            Kind::Bad => Color::hex(0xe5534b),
        }
    }
}

struct Card {
    kind: Kind,
    title: String,
    body: String,
    /// Shown on the right of the title
    side: String,
    born: Instant,
    /// When it started leaving, early when pushed out
    leaving: Option<Instant>,
}

impl Card {
    /// How far along entering and leaving it is, each 0 to 1
    fn progress(&self, now: Instant) -> (f32, f32) {
        let age = now.duration_since(self.born).as_secs_f32();
        let enter = (age / ENTER).min(1.0);
        let left = self.leaving.map_or_else(
            || (age - (LIFETIME - EXIT)) / EXIT,
            |at| now.duration_since(at).as_secs_f32() / EXIT,
        );
        (enter, left.clamp(0.0, 1.0))
    }
}

static CARDS: Mutex<Vec<Card>> = Mutex::new(Vec::new());

/// Top left of the newest card once it has slid in, none until it's first placed
static POS: Mutex<Option<(f32, f32)>> = Mutex::new(None);
/// Where the area was when it was grabbed, the press stays there while it moves
static GRAB: Mutex<Option<Rect>> = Mutex::new(None);

/// Show a card. `side` goes on the right of the title, `body` under it.
pub fn push(kind: Kind, title: String, body: String, side: String) {
    let mut cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    cards.push(Card {
        kind,
        title,
        body,
        side,
        born: Instant::now(),
        leaving: None,
    });
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn faded(color: Color, alpha: f32) -> Color {
    Color {
        a: (color.a as f32 * alpha.clamp(0.0, 1.0)).round() as u8,
        ..color
    }
}

/// Draw the cards, from SwapWindow
pub fn draw(nk: &Nuklear) {
    let now = Instant::now();
    let editing = Nuklear::should_draw();
    let mut cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    cards.retain(|c| c.progress(now).1 < 1.0);
    if cards.is_empty() && !editing {
        return;
    }
    // Newest first, the ones past the limit make way
    let staying = cards.iter().filter(|c| c.leaving.is_none()).count();
    let mut excess = staying.saturating_sub(MAX_SHOWN);
    for card in cards.iter_mut() {
        if excess == 0 {
            break;
        }
        if card.leaving.is_none() {
            card.leaving = Some(now);
            excess -= 1;
        }
    }

    let palette = nk.palette();
    let bg = palette.map_or(Color::hex(0x16171a), |p| p.panel);
    let text = palette.map_or(Color::hex(0xe6e6e6), |p| p.text);
    let dim = palette.map_or(Color::hex(0x9a9a9a), |p| p.text_dim);

    let (screen_w, screen_h) = Interfaces::engine_client().get_screen_size();
    let (screen_w, screen_h) = (screen_w as f32, screen_h as f32);
    let mut pos = POS.lock().unwrap_or_else(|e| e.into_inner());
    let (left, top) = *pos.get_or_insert((MARGIN + SLIDE, (screen_h * 0.28).round()));
    let area = Rect {
        x: left,
        y: top,
        w: WIDTH,
        h: MAX_SHOWN as f32 * (HEIGHT + GAP) - GAP,
    };
    let room = (MAX_SHOWN + 2) as f32 * (HEIGHT + GAP);
    let bounds = Rect {
        x: left - MARGIN - SLIDE,
        y: top - MARGIN,
        w: WIDTH + MARGIN * 2.0 + SLIDE,
        h: room + MARGIN * 2.0,
    };
    let flags = PanelFlags::NO_INPUT | PanelFlags::BACKGROUND | PanelFlags::NO_SCROLLBAR;
    if nk.begin_bg("Notifications", flags, bounds, Color::TRANSPARENT) {
        // Nuklear keeps a window's own bounds after the first frame
        nk.window_set_bounds("Notifications", bounds);
        let title_h = nk.font_height(true);
        let body_h = nk.font_height(false);

        if editing {
            nk.fill_rect(area, ROUNDING, faded(text, 0.06));
            let label = "Notifications";
            let label_w = nk.font_text_width(label, true);
            nk.draw_text(
                Rect {
                    x: area.x + (area.w - label_w) / 2.0,
                    y: area.y + (area.h - title_h) / 2.0,
                    w: label_w + 1.0,
                    h: title_h,
                },
                label,
                true,
                faded(dim, 0.8),
            );
            let mut grab = GRAB.lock().unwrap_or_else(|e| e.into_inner());
            match nk.drag(grab.unwrap_or(area)) {
                Some((dx, dy)) => {
                    grab.get_or_insert(area);
                    *pos = Some((
                        (left + dx).clamp(0.0, (screen_w - WIDTH).max(0.0)),
                        (top + dy).clamp(0.0, (screen_h - HEIGHT).max(0.0)),
                    ));
                }
                None => *grab = None,
            }
        }

        let mut y = top;
        for card in cards.iter().rev() {
            let (enter, leave) = card.progress(now);
            let (enter, leave) = (ease_out(enter), ease_in_out(leave));
            let alpha = enter * (1.0 - leave);
            // Slides in from the left and back out, and its slot grows and shrinks with it
            let x = left - SLIDE * (1.0 - enter) - SLIDE * leave;
            let slot = (HEIGHT + GAP) * enter.min(1.0 - leave);
            let rect = Rect {
                x: x.round(),
                y: y.round(),
                w: WIDTH,
                h: HEIGHT,
            };
            y += slot;

            let shadow = Rect {
                x: rect.x - 1.0,
                y: rect.y + 2.0,
                w: rect.w + 2.0,
                h: rect.h + 2.0,
            };
            nk.fill_rect(
                shadow,
                ROUNDING + 1.0,
                faded(Color::hex(0x000000), 0.35 * alpha),
            );
            nk.fill_rect(rect, ROUNDING, faded(Color { a: 240, ..bg }, alpha));

            let accent = card.kind.color();
            let bar = Rect {
                x: rect.x + 8.0,
                y: rect.y + 10.0,
                w: 3.0,
                h: rect.h - 20.0,
            };
            nk.fill_rect(bar, 1.5, faded(accent, alpha));

            let pad = 20.0;
            let side_w = nk.font_text_width(&card.side, true);
            let side_x = rect.x + rect.w - 12.0 - side_w;
            nk.draw_text(
                Rect {
                    x: rect.x + pad,
                    y: rect.y + 8.0,
                    w: side_x - rect.x - pad - 8.0,
                    h: title_h,
                },
                &card.title,
                true,
                faded(accent, alpha),
            );
            nk.draw_text(
                Rect {
                    x: side_x,
                    y: rect.y + 8.0,
                    w: side_w + 1.0,
                    h: title_h,
                },
                &card.side,
                true,
                faded(text, alpha),
            );
            nk.draw_text(
                Rect {
                    x: rect.x + pad,
                    y: rect.y + 10.0 + title_h,
                    w: rect.w - pad - 12.0,
                    h: body_h,
                },
                &card.body,
                false,
                faded(dim, alpha),
            );

            // How long it has left, running down along the bottom
            let age = now.duration_since(card.born).as_secs_f32();
            let left = if card.leaving.is_some() {
                0.0
            } else {
                (1.0 - age / LIFETIME).clamp(0.0, 1.0)
            };
            let track = rect.w - 2.0 * ROUNDING;
            nk.fill_rect(
                Rect {
                    x: rect.x + ROUNDING,
                    y: rect.y + rect.h - 3.0,
                    w: (track * left).max(0.0),
                    h: 2.0,
                },
                1.0,
                faded(accent, 0.55 * alpha),
            );
        }
    }
    nk.end();
}
