//! How likely a shot is to land where the target really ends up.
//!
//! How far off a prediction ends up is modelled as log-normal, its middle growing with how far
//! ahead it looks. Fitted to how far real players being shot at ended up from where the shots
//! predicted them, in shots.csv and shot_target.csv: slower targets, ones whose last prediction
//! came true and ones not turning are predicted better. Slow targets less so than ones that aren't
//! being shot at, they start moving when they see it coming.
//!
//! Which way it's off comes from how far they could get each way. An error is spread evenly over
//! the ways they could get that far, and one further than they can get any way is taken as the
//! furthest they can. A shot's chance is the share of that spread it lands near enough to, so a
//! blast that covers everywhere they could get to is a sure hit.

use super::reach::{DIRECTIONS, Reach, directions};
use crate::types::Vec3;

/// ln(error + `ERROR_FLOOR`) = BASE + TIME * ln(seconds ahead) + TRACK * ln(track + TRACK_FLOOR)
///                             + TURNING if turning + SLOW * how far under `SLOW_SPEED`
const BASE: f32 = 4.411;
const TIME: f32 = 1.058;
const TRACK: f32 = 0.162;
const TURNING: f32 = 0.142;
const SLOW: f32 = -0.640;
const ERROR_FLOOR: f32 = 3.0;
const TRACK_FLOOR: f32 = 4.0;
/// Spread of ln(error) around the middle
const SPREAD: f32 = 0.876;
/// Seconds old a prediction the track record was fitted against
const TRACK_AGE: f32 = 0.3;
/// Track record taken for targets without one, worse than most
const UNKNOWN_TRACK: f32 = 30.0;
/// Speed `SLOW` stops applying at, all of it applies standing still
const SLOW_SPEED: f32 = 250.0;
/// Standard normal at the middle of twenty equally likely slices, the error sizes sampled
const QUANTILES: [f32; 20] = [
    -1.9600, -1.4395, -1.1503, -0.9346, -0.7554, -0.5978, -0.4538, -0.3186, -0.1891, -0.0627,
    0.0627, 0.1891, 0.3186, 0.4538, 0.5978, 0.7554, 0.9346, 1.1503, 1.4395, 1.9600,
];

/// What a shot's chance is worked out from
pub(super) struct Inputs {
    /// Seconds from the target's last update to the shot landing
    pub(super) ahead: f32,
    /// How far an earlier prediction was off and how many seconds old it was
    pub(super) track: Option<(f32, f32)>,
    pub(super) turning: bool,
    pub(super) speed: f32,
}

/// Middle of ln(error + `ERROR_FLOOR`) for a shot taken with `inputs`
fn middle(inputs: &Inputs) -> f32 {
    let track = inputs
        .track
        .map_or(UNKNOWN_TRACK, |(err, age)| err * TRACK_AGE / age.max(0.1));
    let mut m = BASE + TIME * inputs.ahead.max(0.01).ln() + TRACK * (track + TRACK_FLOOR).ln();
    if inputs.turning {
        m += TURNING;
    }
    m + SLOW * (1.0 - inputs.speed / SLOW_SPEED).max(0.0)
}

/// Where a target could end up, flat from the prediction, each with how likely
pub(super) struct Spread {
    points: Vec<(Vec3, f32)>,
}

impl Spread {
    pub(super) fn new(inputs: &Inputs, reach: &Reach) -> Self {
        let m = middle(inputs);
        let furthest = reach.extents.iter().copied().fold(0.0, f32::max);
        let mut points = Vec::with_capacity(QUANTILES.len() * DIRECTIONS);
        for z in QUANTILES {
            let size = ((m + SPREAD * z).exp() - ERROR_FLOOR).clamp(0.0, furthest);
            let ways = || (0..DIRECTIONS).filter(|&d| reach.extents[d] >= size);
            let weight = 1.0 / (QUANTILES.len() * ways().count().max(1)) as f32;
            points.extend(ways().map(|d| (directions()[d] * size, weight)));
        }
        Spread { points }
    }

    /// Chance of ending up within `radius` of flat `center`, both from the prediction
    pub(super) fn within(&self, center: &Vec3, radius: f32) -> f32 {
        let r2 = radius * radius;
        self.points
            .iter()
            .filter(|(p, _)| {
                let d = *p - *center;
                d.x * d.x + d.y * d.y <= r2
            })
            .map(|(_, w)| w)
            .sum()
    }

    /// Where they'd be on average, flat from the prediction
    pub(super) fn mean(&self) -> Vec3 {
        self.points
            .iter()
            .fold(Vec3::default(), |sum, (p, w)| sum + *p * *w)
    }
}
