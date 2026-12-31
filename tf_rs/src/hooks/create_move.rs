use std::ffi::c_void;

use crate::{
    config::Config,
    features::{
        aimbot, attack, backtrack, binds::Bind, crits, engine_prediction::Prediction, fake_ping,
        movement, no_spread, projectile, sticky,
    },
    helpers,
    hooks::Hooks,
    interfaces::Interfaces,
    types::UserCmd,
};

/// Thirdperson state last set on the player
static mut TP: i32 = 0;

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
    movement::autostrafe(&localplayer, unsafe { &mut *cmd }, &config);
    let move_angles = unsafe { (*cmd).view_angles };
    let prediction = Prediction::start(&localplayer, cmd);
    let choice = aimbot::run(&localplayer, cmd, &config);
    if config.aimbot.master && config.aimbot.projectile && config.aimbot.auto_detonate {
        sticky::run(&localplayer, unsafe { &mut *cmd }, &config);
    }
    backtrack::run(&localplayer, cmd, &config, choice);
    drop(prediction);
    let attacks = attack::attacks(&localplayer, unsafe { &*cmd });
    crits::run(&localplayer, unsafe { &mut *cmd }, &config, attacks);
    let corrected = no_spread::run(&localplayer, unsafe { &mut *cmd }, &config, attacks);
    movement::fix_movement(unsafe { &mut *cmd }, move_angles);

    let tp = Bind::Thirdperson.on(&config) as i32;
    unsafe {
        if tp != TP {
            TP = tp;
            localplayer.set_thirdperson(TP);
        }
    }

    // Anything else would turn our own view to the command's
    if config.aimbot.silent_aim || corrected {
        0
    } else {
        rc
    }
}
