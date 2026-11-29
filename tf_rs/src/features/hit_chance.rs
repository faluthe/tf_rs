use crate::{
    config::Config,
    features::projectile,
    globals::Globals,
    interfaces::{Interfaces, Surface},
    types::{Player, rgba},
};

/// Text under the crosshair saying which hit chance the hit chance key has on, while holding a
/// projectile weapon. Below where the blast jump indicator goes.
pub fn draw(localplayer: &Player, surface: &Surface, config: &Config) {
    let aim = &config.aimbot;
    if !aim.master || !aim.projectile || !aim.hit_chance_key.use_key || !aim.hit_chance_indicator {
        return;
    }
    if !localplayer
        .active_weapon()
        .is_some_and(|w| projectile::is_projectile_weapon(&w))
    {
        return;
    }

    let (text, color) = if Globals::read().hit_chance_low {
        (
            format!("LOW HIT CHANCE {}%", aim.hit_chance_low),
            &rgba::ORANGE,
        )
    } else {
        (format!("HIGH HIT CHANCE {}%", aim.hit_chance), &rgba::WHITE)
    };
    let (width, height) = Interfaces::engine_client().get_screen_size();
    let (w, _) = surface.get_text_size(super::esp::esp_font(surface), &text);

    surface.draw_set_text_color_c(color);
    surface.draw_set_text_pos(((width - w) / 2).max(0) as u32, (height / 2 + 56) as u32);
    surface.draw_print_text(&text);
}
