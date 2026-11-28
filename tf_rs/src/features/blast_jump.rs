use crate::{
    config::Config,
    interfaces::{Interfaces, Surface},
    types::{Cond, Player, rgba},
};

const TEXT: &str = "BLAST JUMPING";

/// Text under the crosshair while the server counts us as blast jumping, which is when the rocket
/// and sticky jumper whistle plays
pub fn draw(localplayer: &Player, surface: &Surface, config: &Config) {
    if !config.blast_jump_indicator || !localplayer.in_cond(Cond::BlastJumping) {
        return;
    }

    let (width, height) = Interfaces::engine_client().get_screen_size();
    let (w, _) = surface.get_text_size(super::esp::esp_font(surface), TEXT);

    surface.draw_set_text_color_c(&rgba::ORANGE);
    surface.draw_set_text_pos(((width - w) / 2).max(0) as u32, (height / 2 + 40) as u32);
    surface.draw_print_text(TEXT);
}
