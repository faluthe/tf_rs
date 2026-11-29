use std::ffi::c_void;

use nuklear::Nuklear;

use crate::{
    config::Config,
    features::{menu, notifications, preview, shot_feed, shot_stats, spectator_list, theme},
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
    shot_feed::frame(localplayer.as_ref());
    if let Some(localplayer) = localplayer {
        let is_spectated = {
            let config = Config::read();
            shot_stats::draw(&nuklear, &config);
            spectator_list::draw(&localplayer, &config, &nuklear)
        };
        Globals::write().is_spectated = is_spectated;
    }
    notifications::draw(&nuklear);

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
