//! Panel of how many of the projectile aimbot's shots landed, this life and this game

use nuklear::{
    Nuklear, Rect,
    flags::{LayoutFormat, PanelFlags, TextAlignment},
};

use crate::{
    config::Config,
    features::shot_feed::{self, Stats},
};

const ROW: f32 = 20.0;
const ROWS: [&str; 6] = [
    "Shots",
    "Hits",
    "Misses",
    "Hit rate",
    "Hit chance",
    "Damage",
];

const WIDTH: f32 = 230.0;

fn percent(part: f32, whole: u32) -> String {
    if whole == 0 {
        "-".to_string()
    } else {
        format!("{:.0}%", part / whole as f32 * 100.0)
    }
}

fn column(s: &Stats) -> [String; ROWS.len()] {
    [
        s.shots.to_string(),
        s.hits.to_string(),
        (s.shots - s.hits).to_string(),
        percent(s.hits as f32, s.shots),
        percent(s.chance, s.shots),
        s.damage.to_string(),
    ]
}

/// Draw the panel when it's on, from SwapWindow. Returns where it was dragged to with the menu
/// open.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    if !config.aimbot.shot_stats {
        return None;
    }
    let (life, game) = shot_feed::stats();
    let (life, game) = (column(&life), column(&game));

    let (x, y) = (
        config.layout.shot_stats_x as f32,
        config.layout.shot_stats_y as f32,
    );
    let bounds = Rect {
        x,
        y,
        w: WIDTH,
        // Title, the header row and the rows, with the window's spacing between
        h: 34.0 + (ROWS.len() + 1) as f32 * (ROW + 4.0) + 8.0,
    };
    // Follow the config, nuklear otherwise keeps where the window was
    nk.window_set_bounds("Shot stats", bounds);
    let mut moved = None;
    // Nuklear sees the mouse while playing too, only move it with the menu open
    let moving = if Nuklear::should_draw() {
        PanelFlags::MOVABLE
    } else {
        PanelFlags::NO_INPUT
    };
    if nk.begin(
        "Shot stats",
        PanelFlags::BORDER | PanelFlags::TITLE | PanelFlags::NO_SCROLLBAR | moving,
        bounds,
    ) {
        let now = nk.window_get_bounds();
        if (now.x, now.y) != (x, y) {
            moved = Some((now.x, now.y));
        }
        let row = |nk: &Nuklear, label: &str, a: &str, b: &str, heading: bool| {
            nk.layout_row_begin(LayoutFormat::DYNAMIC, ROW, 3)
                .layout_row_push(0.44);
            if heading {
                nk.label(label, TextAlignment::LEFT);
            } else {
                nk.dim_label(label, TextAlignment::LEFT);
            }
            nk.layout_row_push(0.28);
            if heading {
                nk.dim_label(a, TextAlignment::LEFT);
            } else {
                nk.label(a, TextAlignment::LEFT);
            }
            nk.layout_row_push(0.28);
            if heading {
                nk.dim_label(b, TextAlignment::LEFT);
            } else {
                nk.label(b, TextAlignment::LEFT);
            }
            nk.layout_row_end();
        };
        row(nk, "", "Life", "Game", true);
        for (i, name) in ROWS.iter().enumerate() {
            row(nk, name, &life[i], &game[i], false);
        }
    }
    nk.end();
    moved
}
