//! Flights of physics projectiles run through the game's own physics, the way the server flies
//! them: drag that depends on which way the tumbling projectile faces, at the server's air
//! density and speed limits.

use std::sync::Mutex;

use log::{info, warn};

use super::weapon::ProjectileInfo;
use crate::{
    interfaces::{Interfaces, ObjectParams, PerformanceParams, PhysicsEnvironment, PhysicsObject},
    types::Vec3,
};

/// How a physics projectile's shape slows it, from its model's collision
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Body {
    /// Drag against moving and turning along each of its axes
    pub(super) drag: Vec3,
    pub(super) angular_drag: Vec3,
    /// Angular velocity it leaves with
    pub(super) spin: Vec3,
}

impl Body {
    /// Pipes tumble end over end at a random rate up to 1200 degrees a second, which turns their
    /// long side into the wind and back. Half the most is the typical rate.
    const PIPE_SPIN: Vec3 = Vec3 {
        x: 600.0,
        y: 600.0,
        z: 0.0,
    };

    pub(super) const GRENADE: Body = Body {
        drag: Vec3 {
            x: 0.003902,
            y: 0.009962,
            z: 0.009962,
        },
        angular_drag: Vec3 {
            x: 0.003618,
            y: 0.001514,
            z: 0.001514,
        },
        spin: Self::PIPE_SPIN,
    };

    pub(super) const STICKYBOMB: Body = Body {
        drag: Vec3 {
            x: 0.007491,
            y: 0.007491,
            z: 0.007306,
        },
        angular_drag: Vec3 {
            x: 0.002777,
            y: 0.002842,
            z: 0.002812,
        },
        spin: Self::PIPE_SPIN,
    };

    pub(super) const CANNONBALL: Body = Body {
        drag: Vec3 {
            x: 0.020971,
            y: 0.019420,
            z: 0.020971,
        },
        angular_drag: Vec3 {
            x: 0.012997,
            y: 0.013496,
            z: 0.013714,
        },
        spin: Self::PIPE_SPIN,
    };
}

/// The server's air density for physics objects
const AIR_DENSITY: f32 = 2.0;
/// Pipes' speed and turning limits, k_flMaxVelocity and k_flMaxAngularVelocity
const MAX_VELOCITY: f32 = 2000.0;
const MAX_ANGULAR_VELOCITY: f32 = 3600.0;

struct Sim {
    env: PhysicsEnvironment,
    object: PhysicsObject,
}

/// Made the first time it's needed. None inside when the game's physics can't be used.
static SIM: Mutex<Option<Option<Sim>>> = Mutex::new(None);

fn create() -> Option<Sim> {
    let physics = Interfaces::physics();
    let collision = Interfaces::physics_collision();
    if !physics.is_valid() || !collision.is_valid() {
        warn!("Game physics unavailable, physics projectiles use the simpler flight model");
        return None;
    }
    let env = physics.create_environment()?;
    let collide =
        collision.bbox_to_collide(&Vec3::new(-2.0, -2.0, -2.0), &Vec3::new(2.0, 2.0, 2.0));
    if collide.is_null() {
        warn!("Couldn't make a collision model, physics projectiles use the simpler flight model");
        return None;
    }
    // Nothing for it to collide with or be slowed by but the drag set on each flight
    let mut params = ObjectParams {
        mass_center_override: std::ptr::null_mut(),
        mass: 1.0,
        inertia: 0.0,
        damping: 0.0,
        rot_damping: 0.0,
        rot_inertia_limit: 0.0,
        name: c"DEFAULT".as_ptr(),
        game_data: std::ptr::null_mut(),
        volume: 0.0,
        drag_coefficient: 1.0,
        enable_collisions: false,
    };
    let object =
        env.create_poly_object(collide, 0, &Vec3::default(), &Vec3::default(), &mut params)?;
    if !object.layout_matches() {
        warn!("Physics object layout changed, physics projectiles use the simpler flight model");
        return None;
    }
    object.wake();
    env.set_air_density(AIR_DENSITY);
    env.set_performance_settings(&PerformanceParams {
        max_velocity: MAX_VELOCITY,
        max_angular_velocity: MAX_ANGULAR_VELOCITY,
        ..PerformanceParams::default()
    });
    info!("Physics projectiles fly through the game's physics");
    Some(Sim { env, object })
}

/// Where a projectile of `body` launched from `pos` at `velocity`, facing `angles`, is after
/// each of `head_start + ticks` ticks, only the last `ticks + 1` kept. None when the game's physics
/// can't be used.
pub(super) fn flight(
    body: &Body,
    info: &ProjectileInfo,
    (pos, velocity): (Vec3, Vec3),
    angles: &Vec3,
    head_start: usize,
    ticks: usize,
) -> Option<Vec<Vec3>> {
    let mut sim = SIM.lock().unwrap();
    let Sim { env, object } = sim.get_or_insert_with(create).as_ref()?;
    let tick = Interfaces::global_vars().interval_per_tick;

    env.set_gravity(&Vec3::new(0.0, 0.0, -info.gravity));
    env.reset_simulation_clock();
    object.set_drag_coefficient(1.0, 1.0);
    object.set_drag_basis(&body.drag, &body.angular_drag);
    object.set_position(&pos, angles, true);
    object.set_velocity(&velocity, &body.spin);

    for _ in 0..head_start {
        env.simulate(tick);
    }
    let mut out = Vec::with_capacity(ticks + 1);
    out.push(object.position().0);
    for _ in 0..ticks {
        env.simulate(tick);
        out.push(object.position().0);
    }
    Some(out)
}
