use crate::{
    config::Config,
    features::projectile,
    globals::Globals,
    interfaces::{Interfaces, Surface},
    types::{Color, Player, rgba},
};

/// One line under the crosshair, below where the blast jump indicator goes, while holding a
/// projectile weapon: the hit chance the hit chance key has on, orange for the low one, then the
/// average hit chance of the newest shots found and how many of them would have caught the target
/// out of how many were found, e.g. `HC 40% · Real 35% 3/5`
pub fn draw(localplayer: &Player, surface: &Surface, config: &Config) {
    let aim = &config.aimbot;
    if !aim.master || !aim.projectile {
        return;
    }
    if !localplayer
        .active_weapon()
        .is_some_and(|w| projectile::is_projectile_weapon(&w))
    {
        return;
    }

    let set = (aim.hit_chance_key.use_key && aim.hit_chance_indicator).then(|| {
        if Globals::read().hit_chance_low {
            (aim.hit_chance_low, rgba::ORANGE)
        } else {
            (aim.hit_chance, rgba::WHITE)
        }
    });
    let real = projectile::calibration()
        .map(|(chance, caught, n)| format!("Real {:.0}% {caught}/{n}", chance * 100.0));

    // Each piece with its color, drawn one after another
    let mut parts: Vec<(String, Color)> = Vec::new();
    if let Some((percent, color)) = set {
        parts.push(("HC ".to_string(), rgba::WHITE));
        parts.push((format!("{percent}%"), color));
    }
    if let Some(real) = real {
        let gap = if parts.is_empty() { "" } else { " \u{b7} " };
        parts.push((format!("{gap}{real}"), rgba::WHITE));
    }
    if parts.is_empty() {
        return;
    }

    let font = super::esp::esp_font(surface);
    let widths: Vec<i32> = parts
        .iter()
        .map(|(text, _)| surface.get_text_size(font, text).0)
        .collect();
    let (width, height) = Interfaces::engine_client().get_screen_size();
    let mut x = ((width - widths.iter().sum::<i32>()) / 2).max(0);
    for ((text, color), w) in parts.iter().zip(widths) {
        surface.draw_set_text_color_c(color);
        surface.draw_set_text_pos(x as u32, (height / 2 + 56) as u32);
        surface.draw_print_text(text);
        x += w;
    }
}
