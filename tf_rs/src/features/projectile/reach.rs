//! Where else a target could get to: the movement sim run again with them turning away or
//! stopping, and the outline of everywhere between

use std::cmp::Ordering;

use once_cell::sync::OnceCell;

use crate::{
    features::movesim::{MoveSim, Strafe},
    types::{Player, Vec3},
};

/// Futures simulated for each target
pub const FUTURES: usize = 6;
/// Flat directions spread evenly around, for growing points into octagons
const DIRECTIONS: usize = 32;
/// Turns from the way they're going simulated, in degrees, and stopping. Carrying on is the
/// prediction itself.
const TURNS: [Option<f32>; FUTURES] = [
    Some(60.0),
    Some(-60.0),
    Some(120.0),
    Some(-120.0),
    Some(180.0),
    None,
];

/// Flat unit directions spread evenly around
fn directions() -> &'static [Vec3; DIRECTIONS] {
    static DIRS: OnceCell<[Vec3; DIRECTIONS]> = OnceCell::new();
    DIRS.get_or_init(|| {
        std::array::from_fn(|i| {
            let (sin, cos) = (i as f32 / DIRECTIONS as f32 * std::f32::consts::TAU).sin_cos();
            Vec3::new(cos, sin, 0.0)
        })
    })
}

/// Where a target would be each tick after the shot leaves, had they turned away or stopped
/// once caught up to now
pub(super) struct Futures {
    paths: Vec<Vec<Vec3>>,
}

impl Futures {
    /// `ticks` ticks of each, after the `latency_ticks` before the shot leaves
    pub(super) fn simulate(target: &Player, latency_ticks: i32, ticks: usize) -> Self {
        let paths = TURNS
            .iter()
            .filter_map(|turn| {
                // One sim at a time, each is dropped before the next starts
                let mut sim = MoveSim::new(target, None, Strafe::NONE)?;
                let heading = sim.velocity().to_2d();
                let yaw = if heading.length_2d() > 1.0 {
                    heading.yaw()
                } else {
                    target.eye_yaw()
                };
                sim.steer(turn.map(|t| {
                    let (sin, cos) = (yaw + t).to_radians().sin_cos();
                    Vec3::new(cos, sin, 0.0)
                }));
                for _ in 0..latency_ticks {
                    sim.run_tick();
                }
                Some(
                    (0..ticks)
                        .map(|_| {
                            sim.run_tick();
                            sim.predicted_origin()
                        })
                        .collect(),
                )
            })
            .collect();
        Futures { paths }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Where each would be `ticks` after the shot leaves
    pub(super) fn at(&self, ticks: i32) -> impl Iterator<Item = Vec3> + '_ {
        let i = (ticks - 1).max(0) as usize;
        self.paths.iter().filter_map(move |p| p.get(i).copied())
    }
}

/// Where a target could get to, drawn with each shot
pub(super) struct Reach {
    /// Its edge, flat from the prediction and counterclockwise. Empty without a limit.
    pub(super) outline: Vec<Vec3>,
}

impl Reach {
    /// No limit any way
    pub(super) fn unbounded() -> Self {
        Reach {
            outline: Vec::new(),
        }
    }

    /// Anywhere between `predicted` and `others`, and `slack` further every way for what the
    /// sims get wrong
    pub(super) fn new(predicted: &Vec3, others: impl Iterator<Item = Vec3>, slack: f32) -> Self {
        let slack = slack.max(1.0);
        // Every point grown by the slack, as an octagon around it
        let corners: Vec<Vec3> = (0..8)
            .map(|i| directions()[i * DIRECTIONS / 8] * slack)
            .collect();
        let points: Vec<Vec3> = std::iter::once(Vec3::default())
            .chain(others.map(|o| (o - *predicted).to_2d()))
            .flat_map(|p| corners.iter().map(move |c| p + *c))
            .collect();
        Reach {
            outline: convex_hull(points),
        }
    }
}

/// Andrew's monotone chain, counterclockwise and flat
fn convex_hull(mut points: Vec<Vec3>) -> Vec<Vec3> {
    points.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(Ordering::Equal)
            .then(a.y.partial_cmp(&b.y).unwrap_or(Ordering::Equal))
    });
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross =
        |o: &Vec3, a: &Vec3, b: &Vec3| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut hull: Vec<Vec3> = Vec::with_capacity(points.len() * 2);
    let reversed: Vec<Vec3> = points.iter().rev().copied().collect();
    // Lower chain left to right, then upper right to left
    for pass in [&points[..], &reversed[..]] {
        let start = hull.len();
        for p in pass {
            while hull.len() >= start + 2
                && cross(&hull[hull.len() - 2], &hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(*p);
        }
        hull.pop();
    }
    hull
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_drops_inner_points() {
        let square = [
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, 1.0),
            (-1.0, 1.0),
            (0.0, 0.0),
            (0.5, 0.2),
        ];
        let hull = convex_hull(square.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect());
        assert_eq!(hull.len(), 4);
        // Counterclockwise: positive area
        let area: f32 = (0..hull.len())
            .map(|i| {
                let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
                a.x * b.y - b.x * a.y
            })
            .sum();
        assert!(area > 0.0);
    }

    #[test]
    fn reach_runs_back_not_forward() {
        // Predicted at the front, could have turned back 200 or to either side 150
        let predicted = Vec3::new(100.0, 0.0, 0.0);
        let others = [
            Vec3::new(-100.0, 0.0, 0.0),
            Vec3::new(0.0, 150.0, 0.0),
            Vec3::new(0.0, -150.0, 0.0),
        ];
        let reach = Reach::new(&predicted, others.into_iter(), 8.0);
        let forward = reach.outline.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let back = reach.outline.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        assert!(forward < 10.0, "forward {forward}");
        assert!((back + 208.0).abs() < 0.5, "back {back}");
    }
}
