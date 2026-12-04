use std::ffi::c_void;

use crate::{
    config::Config,
    features::{
        aimbot, backtrack, engine_prediction::Prediction, fake_ping, movement, prediction_log,
        projectile, sticky,
    },
    globals::Globals,
    helpers,
    hooks::Hooks,
    interfaces::Interfaces,
    types::UserCmd,
};

/// Thirdperson toggle state
static mut TP: i32 = 0;
static mut LAST_TP: bool = false;

/// Put the local player back in firstperson if we left them in thirdperson.
pub fn reset_thirdperson() {
    unsafe {
        if TP == 0 {
            return;
        }
        TP = 0;
    }
    if !Interfaces::engine_client().is_in_game() {
        return;
    }
    if let Some(localplayer) = helpers::get_localplayer() {
        localplayer.set_thirdperson(0);
    }
}

pub extern "C" fn hk_create_move(this: *mut c_void, sample_time: f32, cmd: *mut UserCmd) -> i64 {
    let rc = Hooks::create_move()
        .call_create_move(this, sample_time, cmd)
        .expect("Invalid CreateMove function signature");

    if !Interfaces::engine_client().is_in_game() {
        return rc;
    }
    // The engine also calls this every frame with a throwaway command (CInput::ExtraMouseSample)
    // to turn the view smoothly between ticks. Nothing is sent from it, and running the features
    // on it doubles their cost.
    if cmd.is_null() || unsafe { (*cmd).command_number } == 0 {
        return rc;
    }

    // A copy, so no lock is held while calling into the game
    let config = Config::read().clone();
    fake_ping::update(&config.backtrack);

    let localplayer = helpers::get_localplayer().expect("Failed to get localplayer");

    if localplayer.is_dead() {
        return rc;
    }

    projectile::take_back_out(unsafe { &mut *cmd });
    movement::bunnyhop(&localplayer, cmd, &config);
    let prediction = Prediction::start(&localplayer, cmd);
    let choice = aimbot::run(&localplayer, cmd, &config);
    if config.aimbot.master
        && config.aimbot.projectile
        && config.aimbot.auto_detonate
        && !Globals::read().is_spectated
    {
        sticky::run(&localplayer, unsafe { &mut *cmd }, &config);
    }
    backtrack::run(&localplayer, cmd, &config, choice);
    drop(prediction);
    if config.aimbot.projectile && config.aimbot.log_prediction {
        prediction_log::sample(&localplayer, &config);
    }

    let pressed = Globals::read().thirdperson_pressed;
    unsafe {
        if !config.thirdperson.use_key {
            // Turned off from the menu while in thirdperson
            if TP != 0 {
                TP = 0;
                localplayer.set_thirdperson(TP);
            }
        } else if pressed && !LAST_TP {
            TP = if TP == 0 { 1 } else { 0 };
            localplayer.set_thirdperson(TP);
        }

        LAST_TP = pressed;
    }

    if config.aimbot.silent_aim { 0 } else { rc }
}
