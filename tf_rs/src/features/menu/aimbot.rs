use nuklear::{Nuklear, ToggleColor};

use super::{ROW, field, key_button};
use crate::{config::Config, features::fake_ping, globals::Globals, player_db};

pub(super) fn aimbot_tab(nk: &Nuklear, config: &mut Config) {
    let aim = &mut config.aimbot;

    nk.section("Aimbot", true)
        .row_dynamic(ROW, 1)
        .checkbox("Enabled", &mut aim.master);

    if aim.master {
        aimbot_settings(nk, config);
    }

    let bt = &mut config.backtrack;
    nk.section("Backtrack", false)
        .row_dynamic(ROW, 1)
        .checkbox("Enabled", &mut bt.enabled);
    if !bt.enabled {
        return;
    }
    nk.row_dynamic(ROW, 1)
        .checkbox("Disable interpolation", &mut bt.disable_interpolation);
    field(nk, &format!("Length ({} ms)", bt.length), |nk| {
        nk.slider_int(0, &mut bt.length, 400, 5);
    });
    field(nk, &format!("Fake ping ({} ms)", bt.fake_ping), |nk| {
        nk.slider_int(0, &mut bt.fake_ping, fake_ping::MAX_MS, 10);
    });
}

fn aimbot_settings(nk: &Nuklear, config: &mut Config) {
    let aim = &mut config.aimbot;

    nk.row_dynamic(ROW, 1)
        .checkbox("Silent aim", &mut aim.silent_aim)
        .checkbox("Building aim", &mut aim.building_aim)
        .checkbox("Ignore invisible", &mut aim.ignore_invis);

    nk.row_dynamic(ROW, 2)
        .checkbox("Aim key", &mut aim.key.use_key);
    if aim.key.use_key {
        let mut g = Globals::write();
        key_button(
            nk,
            &mut g.aimbot_key_editing,
            aim.key.code,
            aim.key.is_mouse_button,
        );
        drop(g);
        nk.row_dynamic(ROW, 1)
            .checkbox("Aim when firing", &mut aim.aim_when_firing);
    } else {
        nk.spacing(1);
    }

    nk.section("Targeting", false);
    let fov_label = if aim.range_scale {
        "Close field of view"
    } else {
        "Field of view"
    };
    field(nk, &format!("{fov_label} ({})", aim.fov), |nk| {
        nk.slider_int(1, &mut aim.fov, 100, 1);
    });
    nk.row_dynamic(ROW, 1)
        .checkbox("Scale with range", &mut aim.range_scale);
    if aim.range_scale {
        field(nk, &format!("Far field of view ({})", aim.far_fov), |nk| {
            nk.slider_int(1, &mut aim.far_fov, aim.fov.max(1), 1);
        });
        field(nk, &format!("Close range ({})", aim.close_range), |nk| {
            nk.slider_int(0, &mut aim.close_range, 3000, 50);
        });
        field(nk, &format!("Far range ({})", aim.far_range), |nk| {
            nk.slider_int(0, &mut aim.far_range, 5000, 50);
        });
        aim.far_fov = aim.far_fov.min(aim.fov);
        aim.far_range = aim.far_range.max(aim.close_range);
    }
    nk.row_dynamic(ROW, 1)
        .checkbox("Draw FOV circle", &mut aim.draw_fov);
    field(nk, "Disable when spectated", |nk| {
        nk.single_select_combo(
            &["Off", "On", "Firstperson only"],
            &mut aim.disable_when_spectated,
        );
    });

    nk.section("Melee", false)
        .row_dynamic(ROW, 1)
        .checkbox("Enabled", &mut aim.melee);
    if aim.melee {
        nk.row_dynamic(ROW, 1)
            .checkbox("Auto swing", &mut aim.auto_swing)
            .checkbox("Swing prediction", &mut aim.swing_prediction)
            .checkbox("Auto backstab", &mut aim.auto_backstab);
    }

    nk.section("Projectile", false)
        .row_dynamic(ROW, 1)
        .checkbox("Enabled", &mut aim.projectile);
    if aim.projectile {
        field(
            nk,
            &format!("Max simulation time ({} ms)", aim.max_sim_time),
            |nk| {
                nk.slider_int(100, &mut aim.max_sim_time, 2500, 50);
            },
        );
        nk.row_dynamic(ROW, 2)
            .checkbox("Hit chance key", &mut aim.hit_chance_key.use_key);
        if aim.hit_chance_key.use_key {
            let mut g = Globals::write();
            key_button(
                nk,
                &mut g.hit_chance_key_editing,
                aim.hit_chance_key.code,
                aim.hit_chance_key.is_mouse_button,
            );
            // The one in use is marked
            let low = g.hit_chance_low;
            drop(g);
            let mark = |on: bool| if on { " *" } else { "" };
            field(
                nk,
                &format!("High hit chance ({}%){}", aim.hit_chance, mark(!low)),
                |nk| {
                    nk.slider_int(0, &mut aim.hit_chance, 95, 5);
                },
            );
            field(
                nk,
                &format!("Low hit chance ({}%){}", aim.hit_chance_low, mark(low)),
                |nk| {
                    nk.slider_int(0, &mut aim.hit_chance_low, 95, 5);
                },
            );
            nk.row_dynamic(ROW, 1)
                .checkbox("Hit chance indicator", &mut aim.hit_chance_indicator);
        } else {
            nk.spacing(1);
            field(nk, &format!("Hit chance ({}%)", aim.hit_chance), |nk| {
                nk.slider_int(0, &mut aim.hit_chance, 95, 5);
            });
        }
        if aim.range_scale {
            field(
                nk,
                &format!("Close hit chance ({}% of set)", aim.close_hit_chance),
                |nk| {
                    nk.slider_int(0, &mut aim.close_hit_chance, 100, 5);
                },
            );
        }
        nk.row_dynamic(ROW, 1)
            .checkbox("Splash", &mut aim.splash)
            .checkbox("Wait for previous shot", &mut aim.wait_for_shot)
            .checkbox("Auto detonate", &mut aim.auto_detonate)
            .checkbox("Draw prediction", &mut aim.draw_prediction);
        if aim.draw_prediction {
            nk.toggle_color_list(&mut [
                ToggleColor::color("Shot path", &mut aim.shot_path_color),
                ToggleColor::color("Target path", &mut aim.target_path_color),
                ToggleColor::new(
                    "View path",
                    &mut aim.draw_view_path,
                    Some(&mut aim.view_path_color),
                ),
                ToggleColor::new(
                    "Aim point",
                    &mut aim.draw_aim_point,
                    Some(&mut aim.aim_point_color),
                ),
            ]);
            field(nk, "Shot marker", |nk| {
                nk.single_select_combo(&["Cube", "Player box"], &mut aim.shot_marker);
            });
            if aim.draw_view_path {
                field(nk, "View path marker", |nk| {
                    nk.single_select_combo(&["Cube", "Flat"], &mut aim.view_path_marker);
                });
            }
            if aim.draw_aim_point {
                field(nk, "Aim point marker", |nk| {
                    nk.single_select_combo(&["Cube", "Crosshair"], &mut aim.aim_point_marker);
                });
            }
        }
        nk.row_dynamic(ROW, 1)
            .checkbox("Shot notifications", &mut aim.shot_notifications);
    }

    nk.section("Movement prediction", false)
        .row_dynamic(ROW, 1)
        .checkbox("Ground strafing", &mut aim.strafe_ground)
        .checkbox("Air strafing", &mut aim.strafe_air);

    nk.section("Player categories", false);
    let cat_names = player_db::get_names();
    let items = [
        "None",
        cat_names[0].as_str(),
        cat_names[1].as_str(),
        cat_names[2].as_str(),
        cat_names[3].as_str(),
    ];
    let old_ignore = aim.ignore_category as usize;
    let old_priority = aim.priority_category as usize;
    let mut ignore_idx = old_ignore;
    let mut priority_idx = old_priority;
    field(nk, "Ignore", |nk| {
        nk.single_select_combo(&items, &mut ignore_idx);
    });
    field(nk, "Prioritize", |nk| {
        nk.single_select_combo(&items, &mut priority_idx);
    });
    if ignore_idx > 0 && ignore_idx == priority_idx {
        if ignore_idx != old_ignore {
            priority_idx = 0;
        } else {
            ignore_idx = 0;
        }
    }
    aim.ignore_category = ignore_idx as u8;
    aim.priority_category = priority_idx as u8;
}
