use nuklear::{
    Nuklear, Rect,
    flags::{PanelFlags, TextAlignment},
};

use crate::{
    config::Config,
    globals::Globals,
    interfaces::{Interfaces, Surface},
    types::{Player, rgba},
};

/// Draw who's spectating us when the list is on, and whether the aimbot should hold off for them.
/// Spectators count whether or not the list is drawn.
pub fn draw(localplayer: &Player, config: &Config, nk: &Nuklear) -> bool {
    let mut spectators = Vec::new();
    let local = if localplayer.is_dead() {
        localplayer.observer_target()
    } else {
        Some(localplayer.ent)
    };

    let Some(local) = local else {
        return false;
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

            let (observer_mode, color) = match player.observer_mode() {
                1 => ("Deathcam", &rgba::WHITE),
                2 => ("Freecam", &rgba::WHITE),
                3 => ("Fixed", &rgba::WHITE),
                4 => {
                    is_spectated |= disable != 0;
                    ("Firstperson", &rgba::RED)
                }
                5 => {
                    is_spectated |= disable == 1;
                    ("Thirdperson", &rgba::WHITE)
                }
                6 => ("Point of Interest", &rgba::WHITE),
                7 => ("Roaming", &rgba::WHITE),
                _ => ("Unknown", &rgba::WHITE),
            };

            let name = Interfaces::engine_client().get_player_info(i).name;
            let spectator = format!(
                "[{}] {}",
                observer_mode,
                str::from_utf8(&name).unwrap_or("").trim_end_matches('\0')
            );

            spectators.push((spectator, color));
        }
    }

    if !config.spectator_list || spectators.is_empty() {
        return is_spectated;
    }

    let (screen_w, screen_h) = Interfaces::engine_client().get_screen_size();
    let row_h = 20.0;
    let w = 300.0;
    let h = spectators.len() as f32 * row_h + 45.0;
    let x = screen_w as f32 - w;
    let y = screen_h as f32 / 3.0;

    if nk.begin(
        "Spectators",
        PanelFlags::TITLE | PanelFlags::NO_SCROLLBAR,
        Rect { x, y, w, h },
    ) {
        for (spec, color) in spectators {
            nk.row_dynamic(20.0, 1).colored_label(
                spec.as_str(),
                TextAlignment::LEFT,
                color.r,
                color.g,
                color.b,
                color.a,
            );
        }
    }
    nk.end();

    is_spectated
}

/// Red text under the crosshair, below the blast jump indicator, while the aimbot is holding off
/// for a spectator
pub fn draw_disabled(surface: &Surface, config: &Config) {
    if !config.aimbot.master || !Globals::read().is_spectated {
        return;
    }
    let text = "Aimbot disabled: spectated";
    let (width, height) = Interfaces::engine_client().get_screen_size();
    let (w, _) = surface.get_text_size(super::esp::esp_font(surface), text);

    surface.draw_set_text_color_c(&rgba::RED);
    surface.draw_set_text_pos(((width - w) / 2).max(0) as u32, (height / 2 + 88) as u32);
    surface.draw_print_text(text);
}
