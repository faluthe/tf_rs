use std::ffi::c_void;

use nuklear::{Input, Nuklear, SDL_Scancode};

use crate::{
    config::{Config, KeyConfig},
    features::binds,
    globals::Globals,
    hooks::Hooks,
    interfaces::Interfaces,
};

pub extern "C" fn hk_poll_event(event: *mut c_void) -> i32 {
    let rc = Hooks::poll_event()
        .original
        .call_poll_event(event as _)
        .expect("Invalid PollEvent function signature");

    if rc != 0 && Nuklear::is_delete_keyup(event) {
        Nuklear::handle_event(event);
        let now_drawing = !Nuklear::should_draw();
        Nuklear::set_draw(now_drawing);
        Interfaces::surface().set_cursor_visible(now_drawing);
        if !now_drawing {
            Nuklear::capture_input(event);
        }
        return rc;
    }

    let mut globals = Globals::write();
    let mut config = Config::write();

    if rc != 0 && Nuklear::handle_event(event) && Nuklear::should_draw() {
        if let Some(bind) = globals.editing_bind
            && handle_key_edit(bind.key_mut(&mut config))
        {
            globals.editing_bind = None;
        }

        Nuklear::capture_input(event);
        return rc;
    }

    if rc != 0 {
        binds::update(&config);
    }

    rc
}

/// Set the key from the input pressed, if any. Returns whether editing is done.
fn handle_key_edit(key_config: &mut KeyConfig) -> bool {
    match Nuklear::get_input_pressed() {
        Input::Key(code) => {
            if code != SDL_Scancode::SDL_SCANCODE_ESCAPE {
                key_config.is_mouse_button = false;
                key_config.code = code as u32;
            }
            true
        }
        Input::MouseButton(btn) => {
            key_config.is_mouse_button = true;
            key_config.code = btn;
            true
        }
        Input::None => false,
    }
}
