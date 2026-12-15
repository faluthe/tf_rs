use once_cell::sync::OnceCell;

use crate::{
    config::Config,
    features::binds::Bind,
    interfaces::Interfaces,
    types::{ConVar, Player, UserCmd, Vec3, user_cmd::Buttons, vec3::normalize_angle},
};

static mut WAS_JUMPING: bool = false;
static mut LAST_JUMP: bool = false;
static mut FLIP: bool = false;

pub const AUTOSTRAFE_OFF: usize = 0;
pub const AUTOSTRAFE_MOUSE: usize = 1;
pub const AUTOSTRAFE_DIRECTIONAL: usize = 2;

/// Largest move the game reads from a command, the default cl_forwardspeed and cl_sidespeed
const MOVE_SPEED: f32 = 450.0;
/// Speed air acceleration can add along the wish direction, CTFGameMovement::GetAirSpeedCap
const AIR_SPEED_CAP: f32 = 30.0;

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

/// Steer in the air: with the mouse (side move follows the turn) or toward the held movement keys
/// (velocity is turned toward them each tick at the angle that gains the most speed).
pub fn autostrafe(localplayer: &Player, cmd: &mut UserCmd, config: &Config) {
    let jump = cmd.buttons & (Buttons::InJump as i32) != 0;
    let new_jump = jump && unsafe { !LAST_JUMP };
    unsafe { LAST_JUMP = jump };

    // A jump pressed in the air (a double jump or a parachute) goes where the keys point
    if config.autostrafe == AUTOSTRAFE_OFF
        || !Bind::Autostrafe.allows(config)
        || localplayer.is_on_ground()
        || localplayer.is_swimming()
        || new_jump
    {
        return;
    }

    match config.autostrafe {
        AUTOSTRAFE_MOUSE => mouse_strafe(cmd),
        AUTOSTRAFE_DIRECTIONAL => directional_strafe(localplayer, cmd),
        _ => {}
    }
}

fn mouse_strafe(cmd: &mut UserCmd) {
    if cmd.side_move != 0.0 {
        return;
    }
    if cmd.mouse_dx < 0 {
        cmd.side_move = -MOVE_SPEED;
    } else if cmd.mouse_dx > 0 {
        cmd.side_move = MOVE_SPEED;
    }
}

fn directional_strafe(localplayer: &Player, cmd: &mut UserCmd) {
    let velocity = localplayer.velocity();
    let speed = velocity.length_2d();
    if speed < 1.0 {
        return;
    }

    let view_yaw = cmd.view_angles.y;
    let velocity_yaw = velocity.yaw();
    let held = cmd.forward_move != 0.0 || cmd.side_move != 0.0;
    let target_yaw = if held {
        view_yaw + (-cmd.side_move).atan2(cmd.forward_move).to_degrees()
    } else {
        velocity_yaw
    };

    // Wish direction off the velocity that gains the most speed: the cap minus the tick's
    // acceleration along the velocity, or square to it once the acceleration reaches the cap
    let accel =
        air_accelerate() * localplayer.max_speed() * Interfaces::global_vars().interval_per_tick;
    let angle = ((AIR_SPEED_CAP - accel) / speed)
        .clamp(0.0, 1.0)
        .acos()
        .to_degrees();

    let delta = normalize_angle(target_yaw - velocity_yaw);
    let left = if delta == 0.0 {
        // Already heading there, alternate sides to keep gaining speed in a straight line
        unsafe {
            FLIP = !FLIP;
            FLIP
        }
    } else {
        delta > 0.0
    };
    let move_yaw = velocity_yaw + if left { angle } else { -angle };

    let (sin, cos) = (move_yaw - view_yaw).to_radians().sin_cos();
    cmd.forward_move = cos * MOVE_SPEED;
    cmd.side_move = -sin * MOVE_SPEED;
}

fn air_accelerate() -> f32 {
    static AIR_ACCELERATE: OnceCell<Option<ConVar>> = OnceCell::new();
    AIR_ACCELERATE
        .get_or_init(|| Interfaces::cvar().find_var("sv_airaccelerate"))
        .as_ref()
        .map_or(10.0, |c| c.float())
}
