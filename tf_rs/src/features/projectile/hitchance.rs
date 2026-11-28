//! How likely a shot is to land where the target really ends up.
//!
//! How far off a prediction ends up is modelled as log-normal, its middle growing with how far
//! ahead it looks. Fitted to prediction.csv against real players: targets standing still, ones
//! whose last prediction came true and ones not turning are predicted better. Their errors when
//! being shot at run larger, players dodge what they see coming, so the whole is scaled to the
//! logged shots' errors.

use crate::features::shot_log::Prediction;

/// ln(error + `ERROR_FLOOR`) = BASE + TIME * ln(seconds ahead) + TRACK * ln(track + TRACK_FLOOR)
///                             + TURNING if turning + STILL if standing still
const BASE: f32 = 3.795;
const TIME: f32 = 1.188;
const TRACK: f32 = 0.221;
const TURNING: f32 = 0.245;
const STILL: f32 = -1.019;
const ERROR_FLOOR: f32 = 3.0;
const TRACK_FLOOR: f32 = 4.0;
/// Shots' errors over predictions' at the same inputs, in ln
const SHOT_SCALE: f32 = 0.6;
/// Spread of shots' ln(error) around the middle
const SPREAD: f32 = 0.9;
/// Seconds old a prediction the track record was fitted against
const TRACK_AGE: f32 = 0.3;
/// Track record taken for targets without one, worse than most
const UNKNOWN_TRACK: f32 = 30.0;
/// Slower than this counts as standing still
const STILL_SPEED: f32 = 50.0;

/// What a shot's chance is worked out from
pub(super) struct Inputs {
    /// Seconds from the target's last update to the shot landing
    pub(super) ahead: f32,
    /// How far an earlier prediction was off and how many seconds old it was
    pub(super) track: Option<(f32, f32)>,
    pub(super) turning: bool,
    pub(super) speed: f32,
}

impl Inputs {
    /// The inputs of a shot about to be taken
    pub(super) fn of(shot: &Prediction, tick: f32) -> Self {
        Inputs {
            ahead: (shot.choke + shot.latency_ticks + shot.ticks) as f32 * tick,
            track: (shot.recent_err >= 0.0).then_some((shot.recent_err, shot.recent_age)),
            turning: shot.average_yaw != 0.0,
            speed: shot.target_speed,
        }
    }
}

/// Middle of ln(error + `ERROR_FLOOR`) for a shot taken with `inputs`
fn middle(inputs: &Inputs) -> f32 {
    let track = inputs
        .track
        .map_or(UNKNOWN_TRACK, |(err, age)| err * TRACK_AGE / age.max(0.1));
    let mut m =
        BASE + SHOT_SCALE + TIME * inputs.ahead.max(0.01).ln() + TRACK * (track + TRACK_FLOOR).ln();
    if inputs.turning {
        m += TURNING;
    }
    if inputs.speed < STILL_SPEED {
        m += STILL;
    }
    m
}

/// Chance a shot taken with `inputs` lands within `radius` of where the target ends up
pub(super) fn chance(inputs: &Inputs, radius: f32) -> f32 {
    let z = ((radius + ERROR_FLOOR).ln() - middle(inputs)) / SPREAD;
    normal_cdf(z)
}

/// Standard normal cumulative distribution
fn normal_cdf(z: f32) -> f32 {
    0.5 * (1.0 + erf(z / std::f32::consts::SQRT_2))
}

/// Abramowitz and Stegun 7.1.26, within 1.5e-7
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_7 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let y = 1.0 - poly * (-x * x).exp();
    y.copysign(x)
}
