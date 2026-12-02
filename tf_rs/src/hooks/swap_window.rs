use std::ffi::c_void;

use nuklear::Nuklear;

use crate::{
    config::Config,
    features::{menu, notifications, preview, shot_feed, spectator_list, theme},
    globals::Globals,
    helpers,
    hooks::Hooks,
    interfaces::Interfaces,
};

pub extern "C" fn hk_swap_window(window: *mut c_void) -> i32 {
    let nuklear = Nuklear::get_or_init(window);

    // Close the input window opened by the previous frame's swap (or init),
    // so that all poll_event/nk_sdl_handle_event calls this frame are committed.
    nuklear.input_end();

    theme::apply(&nuklear);

    if Nuklear::should_draw() {
        menu::draw(&nuklear);
    } else {
        preview::hide();
    }

    let in_game = Interfaces::engine_client().is_in_game();
    let localplayer = in_game.then(helpers::get_localplayer).flatten();
    shot_feed::frame();
    let (notifications_moved, is_spectated) = {
        let config = Config::read();
        let is_spectated = localplayer
            .map(|localplayer| spectator_list::draw(&localplayer, &config, &nuklear));
        let notifications_moved = notifications::draw(&nuklear, &config);
        (notifications_moved, is_spectated)
    };
    if let Some(is_spectated) = is_spectated {
        Globals::write().is_spectated = is_spectated;
    }
    if let Some((x, y)) = notifications_moved {
        let layout = &mut Config::write().layout;
        (layout.notifications_x, layout.notifications_y) = (x.round() as i32, y.round() as i32);
    }

    nuklear.render();

    let rc = Hooks::swap_window()
        .original
        .call_swap_window(window)
        .expect("Invalid SwapWindow function signature");

    // Open the input window for the next frame's poll_event calls.
    nuklear.input_begin();

    // Unload after the frame is presented so no hook is torn down mid-draw.
    if Globals::read().unload_requested {
        crate::unload();
    }

    rc
}
