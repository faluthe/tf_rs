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
    let (stats_moved, notifications_moved, is_spectated) = {
        let config = Config::read();
        let (stats_moved, is_spectated) = match localplayer {
            Some(localplayer) => (
                shot_stats::draw(&nuklear, &config),
                Some(spectator_list::draw(&localplayer, &config, &nuklear)),
            ),
            None => (None, None),
        };
        let notifications_moved = notifications::draw(&nuklear, &config);
        (stats_moved, notifications_moved, is_spectated)
    };
    if let Some(is_spectated) = is_spectated {
        Globals::write().is_spectated = is_spectated;
    }
    if stats_moved.is_some() || notifications_moved.is_some() {
        let layout = &mut Config::write().layout;
        if let Some((x, y)) = stats_moved {
            (layout.shot_stats_x, layout.shot_stats_y) = (x.round() as i32, y.round() as i32);
        }
        if let Some((x, y)) = notifications_moved {
            (layout.notifications_x, layout.notifications_y) = (x.round() as i32, y.round() as i32);
        }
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
