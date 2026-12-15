//! Cards stacked down the left of the screen that slide in, wait and fade out. The newest is on
//! top, the rest ease down to make room and close up when one leaves. With the menu open the
//! area they go in is shown and can be dragged around.

use std::{sync::Mutex, time::Instant};

use nuklear::{Color, Nuklear, Rect, flags::PanelFlags};

use crate::{
    config::Config,
    features::overlay::{self, Colors, Grab, ROUNDING, TITLE_Y, WIDTH, faded},
};

/// Seconds a card is shown for, sliding in included
const LIFETIME: f32 = 4.5;
const ENTER: f32 = 0.28;
const EXIT: f32 = 0.35;
/// More than this and the oldest start leaving early
const MAX_SHOWN: usize = 5;

const HEIGHT: f32 = 50.0;
const GAP: f32 = 8.0;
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

static GRAB: Grab = Grab::new();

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

/// Draw the cards, from SwapWindow. Returns where they were dragged to with the menu open.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    let now = Instant::now();
    let editing = Nuklear::should_draw();
    let mut cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    cards.retain(|c| c.progress(now).1 < 1.0);
    if cards.is_empty() && !editing {
        return None;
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

    let colors = Colors::of(nk);
    let (left, top) = (
        config.layout.notifications_x as f32,
        config.layout.notifications_y as f32,
    );
    let mut moved = None;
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

        if editing {
            nk.fill_rect(area, ROUNDING, faded(colors.text, 0.06));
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
                faded(colors.dim, 0.8),
            );
            moved = GRAB.drag(nk, area, HEIGHT);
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

            let accent = card.kind.color();
            overlay::card(nk, rect, &colors, accent, alpha);
            overlay::line(
                nk,
                rect,
                rect.y + TITLE_Y,
                true,
                (&card.title, faded(accent, alpha)),
                (&card.side, faded(colors.text, alpha)),
            );
            overlay::line(
                nk,
                rect,
                rect.y + TITLE_Y + 2.0 + title_h,
                false,
                (&card.body, faded(colors.dim, alpha)),
                ("", colors.dim),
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
    moved
}
