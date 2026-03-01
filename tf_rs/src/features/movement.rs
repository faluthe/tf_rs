use crate::{
    config::Config,
    globals::Globals,
types::{Player, UserCmd, Vec3, user_cmd::Buttons, weapon::WeaponClass},
};

static mut WAS_JUMPING: bool = false;
static mut HOLD_TICKS: i32 = 0;
static mut HOLD_ANGLE: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

pub fn rocket_jump_shoot(
    localplayer: &Player,
    cmd: *mut UserCmd,
    config: &Config,
    globals: &Globals,
) {
    if !config.jump.landing_shoot {
        return;
    }

    if config.jump.landing_shoot_key.use_key && !globals.landing_shoot_key_down {
        return;
    }

    // Keep holding duck, attack, and view angle for the remainder of the countdown.
    unsafe {
        if HOLD_TICKS > 0 {
            (*cmd).view_angles = HOLD_ANGLE;
            (*cmd).buttons |= Buttons::InDuck as i32 | Buttons::InAttack as i32;
            HOLD_TICKS -= 1;
            return;
        }
    }

    if localplayer.is_on_ground() {
        return;
    }

    let Some(weapon) = localplayer.active_weapon() else {
        return;
    };

    if !matches!(
        weapon.weapon_class(),
        WeaponClass::Rocketlauncher | WeaponClass::RocketlauncherDirecthit
    ) {
        return;
    }

    let Some(projectile_speed) = weapon.projectile_speed() else {
        return;
    };

    let Some(land_pos) = super::esp::predict_landing(localplayer, 10.0) else {
        return;
    };

    // Solve for time-to-land using the same ballistic model as predict_landing:
    // z(t) = origin.z + vel.z*t - 400*t^2 = land_pos.z
    // => 400*t^2 - vel.z*t + (land_pos.z - origin.z) = 0
    let origin = localplayer.origin();
    let vel = localplayer.velocity();
    let b = -vel.z;
    let c = land_pos.z - origin.z;
    let disc = b * b - 4.0 * 400.0 * c;
    if disc < 0.0 {
        return;
    }
    let sqrt_disc = disc.sqrt();
    let time_to_land = [(-b + sqrt_disc) / 800.0, (-b - sqrt_disc) / 800.0]
        .into_iter()
        .filter(|&t| t > 0.0)
        .reduce(f32::min);
    let Some(time_to_land) = time_to_land else {
        return;
    };

    // Shoot when the rocket's travel time matches time-to-land so it explodes on impact.
    let travel_time = localplayer.eye_pos().distance_to(&land_pos) / projectile_speed;
    if time_to_land > travel_time {
        return;
    }

    unsafe {
        HOLD_ANGLE = if config.jump.landing_shoot_use_pitch {
            Vec3 {
                x: config.jump.landing_shoot_pitch,
                y: (*cmd).view_angles.y,
                z: 0.0,
            }
        } else {
            (*cmd).view_angles
        };
        (*cmd).view_angles = HOLD_ANGLE;
        (*cmd).buttons |= Buttons::InAttack as i32 | Buttons::InDuck as i32;
        HOLD_TICKS = 30;
    }
}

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
