//! Temporary window trying the new widgets on real settings, beside the old menu

use std::sync::Mutex;

use nuklear::{Color, Nuklear, Rect, flags::PanelFlags};

use super::{
    Ui,
    model::*,
    popups,
    render::{card_height, draw_card},
};
use crate::config::Config;

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn cards() -> Vec<Card> {
    vec![
        Card::new(
            "Aimbot",
            vec![
                toggle("Silent aim", get!(aimbot.silent_aim)),
                toggle("Building aim", get!(aimbot.building_aim)),
                toggle_key(
                    "Aim key",
                    get!(aimbot.key.use_key),
                    get!(aimbot.key),
                    |g| &mut g.aimbot_key_editing,
                ),
                toggle("Aim when firing", get!(aimbot.aim_when_firing))
                    .dep(test!(aimbot.key.use_key)),
                select(
                    "Disable when spectated",
                    get!(aimbot.disable_when_spectated),
                    &["Off", "On", "Firstperson only"],
                ),
            ],
        )
        .master(get!(aimbot.master)),
        Card::new(
            "Field of view",
            vec![
                slider("Field of view", get!(aimbot.fov), 1, 100, 1, "°").label_dyn(|c| {
                    if c.aimbot.range_scale {
                        "Close field of view".into()
                    } else {
                        "Field of view".into()
                    }
                }),
                toggle("Scale with range", get!(aimbot.range_scale)),
                slider("Far field of view", get!(aimbot.far_fov), 1, 100, 1, "°")
                    .max_dyn(|c| c.aimbot.fov)
                    .dep(test!(aimbot.range_scale)),
            ],
        )
        .gate(test!(aimbot.master)),
        Card::new(
            "Prediction visuals",
            vec![
                swatch("Shot path", get!(aimbot.shot_path_color)),
                toggle_color(
                    "View path",
                    get!(aimbot.draw_view_path),
                    get!(aimbot.view_path_color),
                ),
            ],
        )
        .master(get!(aimbot.draw_prediction)),
        Card::new(
            "ESP",
            vec![multi(
                "Enemies",
                vec![
                    item_color("Box", get!(esp.player_enemy.boxes), get!(colors.boxes.enemy)),
                    item_color("Name", get!(esp.player_enemy.names), get!(colors.names.enemy)),
                    item("Health bar", get!(esp.player_enemy.health)),
                    item("Health #", get!(esp.player_enemy.health_number)),
                ],
            )],
        ),
        Card::new(
            "Chams",
            vec![
                chams("Enemies", get!(esp.chams.enemy)),
                Row {
                    label: Label::Static("Aimbot target"),
                    kind: Kind::ChamsTarget {
                        target: get!(esp.chams.aimbot_target),
                    },
                    dep: None,
                },
                chams("Hands", get!(esp.chams.hands)).first_person(),
            ],
        )
        .master(get!(esp.chams.enabled)),
    ]
}

pub(super) fn draw(nk: &Nuklear, menu: Rect) {
    let mut guard = UI.lock().unwrap_or_else(|e| e.into_inner());
    let ui = guard.get_or_insert_with(Ui::default);
    let rect = Rect::new(menu.x + menu.w + 8.0, menu.y, 400.0, menu.h);
    let cards = cards();
    let mut config = Config::write();

    ui.popups.handle_press(nk);
    nk.window_set_bounds("Kit preview", rect);
    nk.push_window_spacing(10.0, 0.0);
    let p = super::palette(nk);
    if nk.begin_bg("Kit preview", PanelFlags::NO_SCROLLBAR, rect, p.bg) {
        let heights: Vec<f32> = cards
            .iter()
            .map(|c| card_height(&c.rows.iter().collect::<Vec<_>>(), &config, 1000.0))
            .collect();
        let total: f32 = heights.iter().sum::<f32>() + 10.0 * cards.len() as f32;
        let w = nk.space_begin(total);
        let mut y = 0.0;
        for (card, h) in cards.iter().zip(heights) {
            let rows: Vec<&Row> = card.rows.iter().collect();
            let r = Rect::new(0.0, y, w, h);
            draw_card(nk, card, &rows, card.title, r, &mut config, true, ui);
            y += h + 10.0;
        }
        nk.space_end();
    }
    nk.end();
    nk.pop_window_spacing();
    popups::draw(nk, &mut config, rect, ui);
    let _ = Color::WHITE;
}
