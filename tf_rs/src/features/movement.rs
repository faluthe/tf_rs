use crate::{
    config::Config,
    types::{Player, UserCmd, Vec3, user_cmd::Buttons},
};

static mut WAS_JUMPING: bool = false;

pub fn bunnyhop(localplayer: &Player, cmd: *mut UserCmd, config: &Config) {
    if !config.bunnyhop {
        return;
    }

    let is_jumping = unsafe { (*cmd).buttons & (Buttons::InJump as i32) != 0 };
    let is_on_ground = localplayer.is_on_ground();

    if (!is_on_ground) && unsafe { WAS_JUMPING } {
        unsafe { (*cmd).buttons &= !(Buttons::InJump as i32) };
    }

    unsafe {
        WAS_JUMPING = is_jumping;
    }
}

/// Keep the move pointing the same way in the world after the view yaw was changed from `old`.
/// Ground and air movement flatten the view to its yaw, so pitch needs no correcting.
pub fn fix_movement(cmd: &mut UserCmd, old: Vec3) {
    let (sin, cos) = (cmd.view_angles.y - old.y).to_radians().sin_cos();
    let (forward, side) = (cmd.forward_move, cmd.side_move);
    cmd.forward_move = forward * cos - side * sin;
    cmd.side_move = forward * sin + side * cos;
}
