use std::ffi::c_void;

use crate::{
    features::crits::Predicted,
    hooks::Hooks,
    interfaces::Interfaces,
    traits::FromRaw,
    types::{Player, UserCmd},
};

/// Prediction runs our commands through here, again whenever the server disagreed about one
pub extern "C" fn hk_run_command(
    this: *mut c_void,
    player: *mut c_void,
    cmd: *mut UserCmd,
    move_helper: *mut c_void,
) {
    let rerun = !Interfaces::prediction().first_time_predicted() && !player.is_null();
    let crits = rerun
        .then(|| Predicted::before_rerun(&Player::from_raw(player)))
        .flatten();
    Hooks::run_command()
        .call_run_command(this, player, cmd, move_helper)
        .expect("Invalid RunCommand function signature");
    if let Some(crits) = crits {
        crits.restore();
    }
}
