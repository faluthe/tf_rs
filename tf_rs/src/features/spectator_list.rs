use nuklear::{Color, Nuklear};

use crate::{
    config::Config,
    features::{
        aimbot,
        overlay::{self, Grab, Row},
    },
    interfaces::{Interfaces, Surface},
    types::{Player, rgba},
};

static GRAB: Grab = Grab::new();

/// Who's spectating us and whether the aimbot should hold off for them, drawn when the list is on.
/// Spectators count whether or not the list is drawn. Also returns where the list was dragged to.
pub fn draw(localplayer: &Player, config: &Config, nk: &Nuklear) -> (bool, Option<(f32, f32)>) {
    let mut spectators = Vec::new();
    let local = if localplayer.is_dead() {
        localplayer.observer_target()
    } else {
        Some(localplayer.ent)
    };

    let Some(local) = local else {
        return (false, None);
    };

    let mut is_spectated = false;
    // Off, on, or only for spectators seeing what we see
    let disable = config.aimbot.disable_when_spectated;

    for i in 1..=Interfaces::engine_client().get_max_clients() {
        if let Some(player) = Interfaces::entity_list().get_client_entity::<Player>(i) {
            if player.is_dormant() || player.ent == local || !player.is_dead() {
                continue;
            }

            let Some(obs_target) = player.observer_target() else {
                continue;
            };

            if obs_target != local {
                continue;
            }

            // Firstperson sees what we see, so it stands out
            let (observer_mode, color) = match player.observer_mode() {
                1 => ("Deathcam", None),
                2 => ("Freecam", None),
                3 => ("Fixed", None),
                4 => {
                    is_spectated |= disable != 0;
                    ("Firstperson", Some(Color::ERROR))
                }
                5 => {
                    is_spectated |= disable == 1;
                    ("Thirdperson", None)
                }
                6 => ("Point of Interest", None),
                7 => ("Roaming", None),
                _ => ("Unknown", None),
            };

            let name = Interfaces::engine_client().get_player_info(i).name;
            spectators.push(Row {
                left: str::from_utf8(&name)
                    .unwrap_or("")
                    .trim_end_matches('\0')
                    .to_string(),
                right: observer_mode.to_string(),
                right_color: color,
            });
        }
    }

    if !config.spectator_list {
        return (is_spectated, None);
    }
    let side = if spectators.is_empty() {
        String::new()
    } else {
        spectators.len().to_string()
    };
    let pos = (config.layout.spectators_x, config.layout.spectators_y);
    let moved = overlay::list(nk, &GRAB, "Spectators", &side, pos, &spectators);
    (is_spectated, moved)
}

/// Red text under the crosshair, below the blast jump indicator, while the aimbot is holding off
/// for a spectator
pub fn draw_disabled(surface: &Surface, config: &Config) {
    if !aimbot::enabled(config) || !aimbot::held_off(config) {
        return;
    }
    let text = "Aimbot disabled: spectated";
    let (width, height) = Interfaces::engine_client().get_screen_size();
    let (w, _) = surface.get_text_size(super::esp::esp_font(surface), text);

    surface.draw_set_text_color_c(&rgba::RED);
    surface.draw_set_text_pos(((width - w) / 2).max(0) as u32, (height / 2 + 88) as u32);
    surface.draw_print_text(text);
}
