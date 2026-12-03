//! Where on and around a target to aim

use std::cmp::Ordering;

use super::{count_trace, weapon::ProjectileInfo};
use crate::{
    interfaces::{Interfaces, mask},
    types::{Entity, Player, Ray, TraceFilter, Vec3},
};

/// Surface directions looked along around a target for splash
const SPLASH_DIRECTIONS: usize = 32;
/// Closest splash spots tried per tick
const SPLASH_CANDIDATES: usize = 6;
/// Ticks of a target's movement, at the speed they had when splash spots were looked for, before
/// looking again. The spots are found that much further out, so those in reach from anywhere
/// closer are among them.
const SPLASH_RESCAN_TICKS: f32 = 4.0;
/// Further out still, so a target speeding up doesn't send them looking again straight away
const SPLASH_RESCAN_SLACK: f32 = 4.0;

/// Points on a player to aim at, best first, relative to their origin
pub(super) fn aim_points(
    target: &Player,
    info: &ProjectileInfo,
    on_ground: bool,
    head_offset: Option<Vec3>,
) -> impl Iterator<Item = Vec3> {
    let (mins, maxs) = (target.mins(), target.maxs());
    let head = Vec3::new(0.0, 0.0, maxs.z - 5.0);
    let body = Vec3::new(0.0, 0.0, (maxs.z - mins.z) / 2.0);
    let feet = Vec3::new(0.0, 0.0, mins.z + 5.0);
    if info.headshot {
        // The head hitbox, or between the eyes and the top of the box without one
        let head = head_offset.unwrap_or_else(|| {
            let eye = target.view_offset().z.clamp(mins.z + 5.0, maxs.z - 5.0);
            Vec3::new(0.0, 0.0, eye + (maxs.z - eye) * 0.5)
        });
        [Some(head), Some(body), None]
    } else if info.splash && on_ground {
        [Some(feet), Some(body), None]
    } else {
        [Some(body), Some(head), Some(feet)]
    }
    .into_iter()
    .flatten()
}

/// Directions spread evenly over a sphere
fn sphere_directions() -> &'static [Vec3] {
    use once_cell::sync::OnceCell;
    static DIRS: OnceCell<Vec<Vec3>> = OnceCell::new();
    DIRS.get_or_init(|| {
        let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
        (0..SPLASH_DIRECTIONS)
            .map(|i| {
                let z = 1.0 - (i as f32 + 0.5) / SPLASH_DIRECTIONS as f32 * 2.0;
                let r = (1.0 - z * z).sqrt();
                let (sin, cos) = (golden * i as f32).sin_cos();
                Vec3::new(cos * r, sin * r, z)
            })
            .collect()
    })
}

/// Splash spots around one target, looked for again only once they've moved a little way
#[derive(Default)]
pub(super) struct SplashSpots {
    scanned: Option<Scan>,
}

/// Splash spots looked for around one center
struct Scan {
    center: Vec3,
    /// How far past reach they were looked for, so how far the target can get before looking again
    rescan: f32,
    /// Each spot's surface point and where to aim
    spots: Vec<(Vec3, Vec3)>,
}

impl SplashSpots {
    /// Spots on surfaces around a target standing at `origin` and covering `travel` a tick that a
    /// blast would reach them from, facing `eye` and closest first
    pub(super) fn near(
        &mut self,
        shooter: &Player,
        origin: Vec3,
        travel: f32,
        target: &Entity,
        info: &ProjectileInfo,
        eye: &Vec3,
    ) -> Vec<Vec3> {
        let (mins, maxs) = (target.mins(), target.maxs());
        let center = origin + Vec3::new(0.0, 0.0, (mins.z + maxs.z) / 2.0);
        // A little short of the full radius, the blast falls off and positions aren't exact
        let reach = info.splash_radius * 0.9;
        if self
            .scanned
            .as_ref()
            .is_none_or(|scan| scan.center.distance_to(&center) > scan.rescan)
        {
            let rescan = travel * SPLASH_RESCAN_TICKS + SPLASH_RESCAN_SLACK;
            let spots = scan(shooter, center, target, info, eye, reach + rescan);
            self.scanned = Some(Scan {
                center,
                rescan,
                spots,
            });
        }
        let spots = &self.scanned.as_ref().unwrap().spots;
        let mut near: Vec<(f32, Vec3)> = spots
            .iter()
            .map(|(surface, aim)| (surface.distance_to(&center), *aim))
            .filter(|(d, _)| *d <= reach)
            .collect();
        near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        near.into_iter()
            .take(SPLASH_CANDIDATES)
            .map(|(_, p)| p)
            .collect()
    }
}

/// Surface points within `reach` of `center` that face `eye`, with where to aim at each
fn scan(
    shooter: &Player,
    center: Vec3,
    target: &Entity,
    info: &ProjectileInfo,
    eye: &Vec3,
    reach: f32,
) -> Vec<(Vec3, Vec3)> {
    // Off the surface by the projectile's size so it doesn't clip it on the way in
    let lift = info.hull + 1.0;
    let filter = TraceFilter::simple(shooter, info.group, Some(target));
    sphere_directions()
        .iter()
        .filter_map(|dir| {
            let ray = Ray::init(&center, &(center + *dir * reach));
            count_trace();
            let trace = Interfaces::engine_trace().trace(&ray, mask::SOLID, &filter);
            if trace.start_solid || trace.fraction >= 1.0 {
                return None;
            }
            let normal = trace.plane_normal();
            let point = trace.end_pos + normal * lift;
            // The side of the surface we can hit
            (normal.dot(&(*eye - point)) > 0.0).then_some((trace.end_pos, point))
        })
        .collect()
}

/// Floors flatter than this can be aimed at under a target
const FLOOR_NORMAL: f32 = 0.7;

/// Where to aim on the floor under flat `spot`, at about the height of `predicted`, the origin of
/// a target on the ground there. None without floor, where the floor faces away from `eye`, or
/// where the world would keep a blast there from reaching them.
pub(super) fn floor_spot(
    shooter: &Player,
    spot: Vec3,
    predicted: &Vec3,
    target: &Entity,
    info: &ProjectileInfo,
    eye: &Vec3,
) -> Option<Vec3> {
    let filter = TraceFilter::simple(shooter, info.group, Some(target));
    let above = Vec3::new(spot.x, spot.y, predicted.z + 24.0);
    let below = Vec3::new(spot.x, spot.y, predicted.z - 48.0);
    count_trace();
    let trace = Interfaces::engine_trace().trace(&Ray::init(&above, &below), mask::SOLID, &filter);
    if trace.start_solid || trace.fraction >= 1.0 {
        return None;
    }
    let normal = trace.plane_normal();
    let point = trace.end_pos + normal * (info.hull + 1.0);
    if normal.z < FLOOR_NORMAL || normal.dot(&(*eye - point)) <= 0.0 {
        return None;
    }
    let center = *predicted + Vec3::new(0.0, 0.0, (target.mins().z + target.maxs().z) / 2.0);
    count_trace();
    let trace = Interfaces::engine_trace().trace(&Ray::init(&point, &center), mask::SOLID, &filter);
    (trace.fraction >= 1.0).then_some(point)
}
