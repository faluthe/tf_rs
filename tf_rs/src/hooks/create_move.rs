use std::{ffi::c_void, ptr, sync::OnceLock};

use libc::{RTLD_NOLOAD, dlopen};
use log::info;
use once_cell::sync::Lazy;

use crate::{
    config::Config,
    features::{aimbot, movement},
    globals::Globals,
    helpers,
    hooks::Hooks,
    interfaces::Interfaces,
    types::UserCmd,
};

// Thirdperson toggle state
static mut TP: i32 = 0;
static mut LAST_TP: bool = false;

// static mut GLOW_MANAGER: Lazy<*mut c_void> = Lazy::new(|| {
//     let client_handle = dlopen("./tf/bin/linux64/client.so", flag, RTLD_NOLOAD | RTLD_NOW);

// })

pub extern "C" fn hk_create_move(this: *mut c_void, sample_time: f32, cmd: *mut UserCmd) -> i64 {
    let rc = Hooks::create_move()
        .original
        .call_create_move(this, sample_time, cmd)
        .expect("Invalid CreateMove function signature");

    if !Interfaces::engine_client().is_in_game() {
        return rc;
    }

    let localplayer = helpers::get_localplayer().expect("Failed to get localplayer");

    info!("Localplayer at {:p}", localplayer.ent.this);
    info!("Localplayer glow enabled: {}", localplayer.glow_enabled());

    let vtable = unsafe { *(Interfaces::client_mode() as *mut *mut *mut c_void) };
    info!("ClientMode Vtable: {:p}", vtable);
    info!("ClientMode[22]: {:p}", unsafe { *vtable.add(22) });
    let do_post_screen_space_effects = unsafe { *vtable.add(40) };
    info!("ClientMode[40]: {:p}", do_post_screen_space_effects);
    let eaddr = unsafe {
        ptr::read_unaligned((do_post_screen_space_effects as usize + 0x2F) as *const u32)
    };
    info!("eaddr: {:X}", eaddr);
    let ip = do_post_screen_space_effects as usize + 0x33;
    let glow_object_definitions =
        unsafe { ptr::read_unaligned((ip + eaddr as usize) as *const *mut c_void) };
    info!("GlowObjectDefinitions at {:p}", glow_object_definitions);

    localplayer.set_glow_enabled(true);

    if localplayer.is_dead() {
        return rc;
    }

    let config = Config::read();

    movement::bunnyhop(&localplayer, cmd, &config);
    aimbot::run(&localplayer, cmd, &config);

    let pressed = Globals::read().thirdperson_pressed;
    unsafe {
        if pressed && !LAST_TP {
            TP = if TP == 0 { 1 } else { 0 };
            localplayer.set_thirdperson(TP);
        }

        LAST_TP = pressed;
    }

    if config.aimbot.silent_aim != 0 { 0 } else { rc }
}
