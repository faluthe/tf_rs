//! Flights of projectiles with drag

use std::sync::{Arc, Mutex};

use super::{
    physics,
    weapon::{ProjectileInfo, launch_velocity},
};
use crate::{interfaces::Interfaces, types::Vec3};

/// Physics steps a physics projectile has already taken on the tick it's fired
pub(super) const PHYSICS_HEAD_START: usize = 1;

/// One tick of a physics projectile's flight: gravity and drag change its velocity, then it moves.
/// The simpler model, for when the game's physics can't be used or the projectile's shape isn't
/// known.
pub(super) fn physics_step(pos: &mut Vec3, vel: &mut Vec3, dt: f32, info: &ProjectileInfo) {
    vel.z -= info.gravity * dt;
    let slow = (info.drag * vel.length() * dt).min(1.0);
    *vel = *vel * (1.0 - slow);
    *pos += *vel * dt;
}

/// Where a physics projectile launched from `pos` at `vel`, facing `angles`, is after its head
/// start and then after each of `ticks` more
pub(super) fn flight(
    info: &ProjectileInfo,
    (pos, vel): (Vec3, Vec3),
    angles: &Vec3,
    ticks: usize,
) -> Vec<Vec3> {
    if let Some(body) = &info.body
        && let Some(path) =
            physics::flight(body, info, (pos, vel), angles, PHYSICS_HEAD_START, ticks)
    {
        return path;
    }
    let tick = Interfaces::global_vars().interval_per_tick;
    let (mut pos, mut vel) = (pos, vel);
    for _ in 0..PHYSICS_HEAD_START {
        physics_step(&mut pos, &mut vel, tick, info);
    }
    let mut out = Vec::with_capacity(ticks + 1);
    out.push(pos);
    for _ in 0..ticks {
        physics_step(&mut pos, &mut vel, tick, info);
        out.push(pos);
    }
    out
}

/// Launch speeds a charging launcher's tables are built at. Its speed changes every tick, so
/// tables for exactly that speed would be rebuilt every few commands.
const SPEED_STEP: f32 = 50.0;

/// The arc tables a launch is solved against
pub(super) struct Arcs {
    low: Arc<ArcTable>,
    /// A charging launcher's table at the next speed up, and how far between the two it is
    high: Option<(Arc<ArcTable>, f32)>,
}

impl Arcs {
    /// Tables for flights up to `max_time` long
    pub(super) fn new(info: &ProjectileInfo, max_time: f32) -> Self {
        let table = |speed: f32| {
            let mut info = *info;
            info.speed = speed;
            ArcTable::for_launch(&info, max_time)
        };
        if !info.charge {
            return Arcs {
                low: table(info.speed),
                high: None,
            };
        }
        let low = (info.speed / SPEED_STEP).floor() * SPEED_STEP;
        let between = (info.speed - low) / SPEED_STEP;
        Arcs {
            low: table(low),
            high: (between > 1e-3).then(|| (table(low + SPEED_STEP), between)),
        }
    }

    /// The low arc's pitch (radians, up positive) and flight time to `distance` out and `height` up
    pub(super) fn solve(&self, distance: f32, height: f32) -> Option<(f32, f32)> {
        let (pitch, time) = self.low.solve(distance, height)?;
        let Some((high, between)) = &self.high else {
            return Some((pitch, time));
        };
        let (high_pitch, high_time) = high.solve(distance, height)?;
        Some((
            pitch + (high_pitch - pitch) * between,
            time + (high_time - time) * between,
        ))
    }
}

/// Distance and height every tick of a physics projectile launched at each whole degree of pitch.
/// Drag leaves no closed form for the arc, so it's solved against this.
pub(super) struct ArcTable {
    /// Pitch in degrees, up positive, lowest first
    pitches: Vec<f32>,
    arcs: Vec<Vec<(f32, f32)>>,
}

impl ArcTable {
    /// Arcs launched at `speed`, each `max_time` long. `view_pitch` is the pitch a launch heads
    /// at from a level view, pipes leave angled up from it and tumble from the view's facing.
    fn new(info: &ProjectileInfo, speed: f32, view_pitch: f32, max_time: f32) -> Self {
        let tick = Interfaces::global_vars().interval_per_tick;
        let ticks = (max_time / tick).ceil() as usize;
        let pitches: Vec<f32> = (-89..=89).map(|p| p as f32).collect();
        let started = std::time::Instant::now();
        let arcs: Vec<Vec<(f32, f32)>> = pitches
            .iter()
            .map(|pitch| {
                let (sin, cos) = pitch.to_radians().sin_cos();
                let vel = Vec3::new(cos * speed, 0.0, sin * speed);
                let facing = Vec3::new(-pitch - view_pitch, 0.0, 0.0);
                flight(info, (Vec3::default(), vel), &facing, ticks)
                    .iter()
                    .map(|p| (p.x, p.z))
                    .collect()
            })
            .collect();
        // DEBUG: temporary, how long the game's physics takes to build a table
        log::info!(
            "Arc table, {} arcs of {} ticks, built in {:.1} ms",
            arcs.len(),
            ticks,
            started.elapsed().as_secs_f64() * 1000.0
        );
        ArcTable { pitches, arcs }
    }

    /// The table for `info`'s launch, with flights up to `max_time` long
    fn for_launch(info: &ProjectileInfo, max_time: f32) -> Arc<Self> {
        let v = launch_velocity(&Vec3::default(), info);
        let speed = v.length();
        // Splash can land the blast radius short of a target, so flights that much longer count
        let max_time = (max_time + info.splash_radius / speed).min(info.lifetime);
        // The view is above where pipes head by as much as the launch angles them up
        Self::cached(info, speed, v.to_angles().x, max_time)
    }

    /// A table built before if nothing changed since, building one every command is too slow.
    /// Enough are kept for every speed a charging launcher's grid goes through.
    fn cached(
        info: &ProjectileInfo,
        speed: f32,
        view_pitch: f32,
        max_time: f32,
    ) -> Arc<Self> {
        const KEPT: usize = 40;
        type Key = [u32; 12];
        static TABLES: Mutex<Vec<(Key, Arc<ArcTable>)>> = Mutex::new(Vec::new());
        let tick = Interfaces::global_vars().interval_per_tick;
        let body = info.body.map_or([0.0; 6], |b| {
            [b.drag.x, b.drag.y, b.drag.z, b.spin.x, b.spin.y, b.spin.z]
        });
        let key: Key = [
            speed,
            info.drag,
            info.gravity,
            (max_time / tick).ceil(),
            view_pitch,
            info.body.is_some() as u8 as f32,
            body[0],
            body[1],
            body[2],
            body[3],
            body[4],
            body[5],
        ]
        .map(f32::to_bits);
        let mut tables = TABLES.lock().unwrap();
        if let Some(i) = tables.iter().position(|(k, _)| *k == key) {
            // Newest at the back
            let entry = tables.remove(i);
            let table = entry.1.clone();
            tables.push(entry);
            return table;
        }
        let table = Arc::new(ArcTable::new(info, speed, view_pitch, max_time));
        if tables.len() == KEPT {
            tables.remove(0);
        }
        tables.push((key, table.clone()));
        table
    }

    /// Height and time an arc is at when it's `distance` out, if it gets that far
    fn at(arc: &[(f32, f32)], distance: f32, tick: f32) -> Option<(f32, f32)> {
        if arc.last()?.0 < distance {
            return None;
        }
        let i = arc.partition_point(|(d, _)| *d < distance);
        if i == 0 {
            return Some((arc[0].1, 0.0));
        }
        let ((d0, z0), (d1, z1)) = (arc[i - 1], arc[i]);
        let a = if d1 > d0 {
            (distance - d0) / (d1 - d0)
        } else {
            0.0
        };
        Some((z0 + (z1 - z0) * a, (i as f32 - 1.0 + a) * tick))
    }

    /// The low arc's pitch (radians, up positive) and flight time to `distance` out and `height` up
    fn solve(&self, distance: f32, height: f32) -> Option<(f32, f32)> {
        let tick = Interfaces::global_vars().interval_per_tick;
        // Height at a distance rises with pitch up to the furthest arc, so the first pitch high
        // enough is the low arc
        let mut below: Option<(f32, f32, f32)> = None;
        for (pitch, arc) in self.pitches.iter().zip(&self.arcs) {
            let Some((z, t)) = Self::at(arc, distance, tick) else {
                below = None;
                continue;
            };
            let over = z - height;
            if over >= 0.0 {
                let (pitch, t) = match below {
                    Some((p0, o0, t0)) => {
                        let a = -o0 / (over - o0);
                        (p0 + (pitch - p0) * a, t0 + (t - t0) * a)
                    }
                    None => (*pitch, t),
                };
                return Some((pitch.to_radians(), t));
            }
            below = Some((*pitch, over, t));
        }
        None
    }
}
