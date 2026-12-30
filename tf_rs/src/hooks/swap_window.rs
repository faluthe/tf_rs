use std::ffi::c_void;

use nuklear::Nuklear;

use crate::{
    config::Config,
    features::{
        attack, binds, crits, menu, no_spread, notifications, preview,
        projectile::ProjectileWeapon, shot_feed, spectator_list, theme,
    },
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

    let in_game = Interfaces::engine_client().is_in_game();
    let localplayer = in_game.then(helpers::get_localplayer).flatten();
    let held = localplayer
        .filter(|p| !p.is_dead())
        .and_then(|p| p.active_weapon())
        .and_then(|w| ProjectileWeapon::of(&w));

    if Nuklear::should_draw() {
        menu::draw(&nuklear, held);
    } else {
        menu::hide();
        preview::hide();
    }

    shot_feed::frame();
    let alive = localplayer.is_some_and(|p| !p.is_dead());
    if !alive {
        attack::reset();
    }
    crits::frame(alive, in_game);
    no_spread::frame(in_game);
    let (moved, is_spectated) = {
        let config = Config::read();
        let spectators =
            localplayer.map(|localplayer| spectator_list::draw(&localplayer, &config, &nuklear));
        let moved = [
            notifications::draw(&nuklear, &config),
            in_game.then(|| binds::draw(&nuklear, &config)).flatten(),
            spectators.and_then(|(_, moved)| moved),
            in_game.then(|| crits::draw(&nuklear, &config)).flatten(),
            in_game
                .then(|| no_spread::draw(&nuklear, &config))
                .flatten(),
        ];
        (moved, spectators.map(|(is_spectated, _)| is_spectated))
    };
    if let Some(is_spectated) = is_spectated {
        Globals::write().is_spectated = is_spectated;
    }
    if moved.iter().any(Option::is_some) {
        let layout = &mut Config::write().layout;
        let fields = [
            (&mut layout.notifications_x, &mut layout.notifications_y),
            (&mut layout.binds_x, &mut layout.binds_y),
            (&mut layout.spectators_x, &mut layout.spectators_y),
            (&mut layout.crits_x, &mut layout.crits_y),
            (&mut layout.no_spread_x, &mut layout.no_spread_y),
        ];
        for ((x, y), moved) in fields.into_iter().zip(moved) {
            if let Some((nx, ny)) = moved {
                (*x, *y) = (nx.round() as i32, ny.round() as i32);
            }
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
