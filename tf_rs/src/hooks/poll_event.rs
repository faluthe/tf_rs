use std::ffi::c_void;

use nuklear::{Input, Nuklear, SDL_Scancode};

use crate::{
    config::{Config, KeyConfig},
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
        handle_key_edit(&mut globals.aimbot_key_editing, &mut config.aimbot.key);
        handle_key_edit(
            &mut globals.hit_chance_key_editing,
            &mut config.aimbot.hit_chance_key,
        );
        handle_key_edit(
            &mut globals.thirdperson_key_editing,
            &mut config.thirdperson,
        );

        Nuklear::capture_input(event);
        return rc;
    }

    if rc != 0 {
        globals.aimbot_key_down =
            Nuklear::is_input_pressed(config.aimbot.key.code, config.aimbot.key.is_mouse_button);
        let hc = &config.aimbot.hit_chance_key;
        let down = hc.use_key && Nuklear::is_input_pressed(hc.code, hc.is_mouse_button);
        if down && !globals.hit_chance_key_down {
            globals.hit_chance_low = !globals.hit_chance_low;
        }
        globals.hit_chance_key_down = down;
        globals.thirdperson_pressed =
            Nuklear::is_input_pressed(config.thirdperson.code, config.thirdperson.is_mouse_button);
    }

    rc
}

fn handle_key_edit(editing_flag: &mut bool, key_config: &mut KeyConfig) {
    if !*editing_flag {
        return;
    }

    match Nuklear::get_input_pressed() {
        Input::Key(code) => {
            *editing_flag = false;
            if code != SDL_Scancode::SDL_SCANCODE_ESCAPE {
                key_config.is_mouse_button = false;
                key_config.code = code as u32;
            }
        }
        Input::MouseButton(btn) => {
            *editing_flag = false;
            key_config.is_mouse_button = true;
            key_config.code = btn;
        }
        Input::None => {}
    }
}
