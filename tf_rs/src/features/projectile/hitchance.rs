//! How likely a shot is to land where the target really ends up.
//!
//! A target either carries on as predicted or does one of the things the futures simulate:
//! turning 60 or 120 degrees either way, turning back, or stopping. Each is given a share, and
//! where they really end up is spread around it evenly every way, how far off being log-normal
//! with its middle growing with how far ahead it looks. Fitted to where real players being shot
//! at ended up against the futures logged with each shot, in shots.csv and shot_target.csv:
//! targets with a good track record are likelier to carry on and predicted better, slow ones
//! less likely to carry on but nearer whichever way they go, and turning ones predicted worse.
//!
//! A shot's chance is the share of all that it lands near enough to.

use super::reach::FUTURES;
use crate::types::Vec3;

/// ln(error + `ERROR_FLOOR`) = BASE + TIME * ln(seconds ahead) + TRACK * ln(track + TRACK_FLOOR)
///                             + TURNING if turning + SLOW * how far under `SLOW_SPEED`
const BASE: f32 = 4.245;
const TIME: f32 = 1.162;
const TRACK: f32 = 0.089;
const TURNING: f32 = 0.122;
const SLOW: f32 = -0.711;
const ERROR_FLOOR: f32 = 3.0;
const TRACK_FLOOR: f32 = 4.0;
/// Spread of ln(error) around the middle
const SPREAD: f32 = 0.842;
/// Seconds old a prediction the track record was fitted against
const TRACK_AGE: f32 = 0.3;
/// Track record taken for targets without one, worse than most
const UNKNOWN_TRACK: f32 = 30.0;
/// Speed `SLOW` stops applying at, all of it applies standing still
const SLOW_SPEED: f32 = 250.0;
/// How likely each way is next to carrying on, as the log of its odds: turning 60 degrees either
/// way, 120 either way, turning back and stopping, in the order the futures are simulated
const SHARES: [f32; FUTURES] = [-1.125, -1.125, -2.135, -2.135, -2.019, -0.564];
/// How much likelier carrying on gets per ln(track + `TRACK_FLOOR`) over that of
/// `TYPICAL_TRACK`, and per how far under `SLOW_SPEED`
const CARRY_TRACK: f32 = -0.102;
const CARRY_SLOW: f32 = -0.227;
const TYPICAL_TRACK: f32 = 30.0;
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

impl Inputs {
    /// ln(track + `TRACK_FLOOR`)
    fn track(&self) -> f32 {
        let track = self
            .track
            .map_or(UNKNOWN_TRACK, |(err, age)| err * TRACK_AGE / age.max(0.1));
        (track + TRACK_FLOOR).ln()
    }

    /// How far under `SLOW_SPEED`, 0 to 1
    fn slow(&self) -> f32 {
        (1.0 - self.speed / SLOW_SPEED).max(0.0)
    }
}

/// Where a target could end up, flat from the prediction: each way they could go with how
/// likely, and how far off from it they could be
pub(super) struct Spread {
    ways: [(Vec3, f32); FUTURES + 1],
    sizes: [f32; QUANTILES.len()],
}

impl Spread {
    /// `futures` are where each simulated way puts them, flat from the prediction. Any missing
    /// are taken as the prediction.
    pub(super) fn new(inputs: &Inputs, futures: impl Iterator<Item = Vec3>) -> Self {
        let (track, slow) = (inputs.track(), inputs.slow());
        let mut middle = BASE + TIME * inputs.ahead.max(0.01).ln() + TRACK * track + SLOW * slow;
        if inputs.turning {
            middle += TURNING;
        }
        let sizes = QUANTILES.map(|z| ((middle + SPREAD * z).exp() - ERROR_FLOOR).max(0.0));

        let carry = CARRY_TRACK * (track - (TYPICAL_TRACK + TRACK_FLOOR).ln()) + CARRY_SLOW * slow;
        let mut ways = [(Vec3::default(), 0.0); FUTURES + 1];
        ways[0].1 = carry.exp();
        let mut futures = futures;
        for (way, share) in ways[1..].iter_mut().zip(SHARES) {
            *way = (futures.next().unwrap_or_default().to_2d(), share.exp());
        }
        let total: f32 = ways.iter().map(|(_, w)| w).sum();
        for (_, w) in &mut ways {
            *w /= total;
        }
        Spread { ways, sizes }
    }

    /// Chance of ending up within `radius` of flat `center`, both from the prediction
    pub(super) fn within(&self, center: &Vec3, radius: f32) -> f32 {
        let per_size = 1.0 / self.sizes.len() as f32;
        self.ways
            .iter()
            .map(|(way, weight)| {
                let d = *way - *center;
                let apart = (d.x * d.x + d.y * d.y).sqrt();
                let caught: f32 = self.sizes.iter().map(|&s| arc(s, apart, radius)).sum();
                weight * caught * per_size
            })
            .sum()
    }

    /// Where they'd be on average, flat from the prediction
    pub(super) fn mean(&self) -> Vec3 {
        self.ways
            .iter()
            .fold(Vec3::default(), |sum, (p, w)| sum + *p * *w)
    }
}

/// Share of a circle of `size` around a point `apart` from a center that's within `radius` of it
fn arc(size: f32, apart: f32, radius: f32) -> f32 {
    if size + apart <= radius {
        return 1.0;
    }
    if (size - apart).abs() >= radius {
        return 0.0;
    }
    // Neither is zero here, or one of the above would have held
    let cos = (size * size + apart * apart - radius * radius) / (2.0 * size * apart);
    cos.clamp(-1.0, 1.0).acos() / std::f32::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(ahead: f32, speed: f32) -> Inputs {
        Inputs {
            ahead,
            track: None,
            turning: false,
            speed,
        }
    }

    #[test]
    fn arc_matches_geometry() {
        assert_eq!(arc(10.0, 0.0, 20.0), 1.0);
        assert_eq!(arc(10.0, 0.0, 5.0), 0.0);
        assert_eq!(arc(0.0, 30.0, 20.0), 0.0);
        // A circle through the center: half of it within its own radius of the center
        assert!((arc(10.0, 10.0, 10.0) - 1.0 / 3.0).abs() < 1e-4);
    }

    #[test]
    fn shares_add_up() {
        let futures = (0..FUTURES).map(|i| Vec3::new(i as f32 * 50.0, 0.0, 0.0));
        let spread = Spread::new(&inputs(0.5, 300.0), futures);
        assert!((spread.within(&Vec3::default(), 1e6) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn further_ahead_is_less_sure() {
        let futures = || std::iter::repeat_n(Vec3::default(), FUTURES);
        let near = Spread::new(&inputs(0.3, 300.0), futures());
        let far = Spread::new(&inputs(1.0, 300.0), futures());
        let at = Vec3::default();
        assert!(near.within(&at, 60.0) > far.within(&at, 60.0));
    }

    #[test]
    fn mean_leans_where_they_can_go() {
        // Running along +x: the turns fall behind or to the sides
        let futures = [
            Vec3::new(-40.0, 100.0, 0.0),
            Vec3::new(-40.0, -100.0, 0.0),
            Vec3::new(-140.0, 120.0, 0.0),
            Vec3::new(-140.0, -120.0, 0.0),
            Vec3::new(-230.0, 0.0, 0.0),
            Vec3::new(-90.0, 0.0, 0.0),
        ];
        let spread = Spread::new(&inputs(0.6, 300.0), futures.into_iter());
        let mean = spread.mean();
        assert!(mean.x < -20.0, "{}", mean.x);
        assert!(mean.y.abs() < 1.0, "{}", mean.y);
        // A spot pulled back towards it catches more than one at the prediction
        let at_prediction = spread.within(&Vec3::default(), 88.0);
        let pulled_back = spread.within(&(mean * 0.75), 88.0);
        assert!(pulled_back > at_prediction, "{pulled_back} {at_prediction}");
    }
}
