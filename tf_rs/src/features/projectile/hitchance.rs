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
//! A shot's chance is the share of all that it lands near enough to. The fit is only where the
//! model starts: `learn` keeps it up to date with where targets really go.

use super::reach::FUTURES;
use crate::types::Vec3;

/// Ways a target could go: carrying on as predicted, then each future in the order they're
/// simulated
pub(super) const WAYS: usize = FUTURES + 1;
/// Terms of the error's middle, each measured from what's typical of logged shots: a constant,
/// ln(seconds ahead), ln(track + `TRACK_FLOOR`), how far under `SLOW_SPEED`, and turning
pub(super) const TERMS: usize = 5;
const TYPICAL: [f32; TERMS] = [0.0, -0.331, 2.777, 0.260, 0.252];
/// How much each term varies in logged shots, how strongly the fit holds what's learned for it
pub(super) const VARIANCE: [f32; TERMS] = [1.0, 0.1613, 0.8955, 0.1109, 0.1887];
/// What the fit to logged shots found for the terms, and the spread of ln(error) around their sum
const ERROR: [f32; TERMS] = [3.953, 1.162, 0.089, -0.711, 0.122];
const SPREAD: f32 = 0.842;
const ERROR_FLOOR: f32 = 3.0;
const TRACK_FLOOR: f32 = 4.0;
/// Seconds old a prediction the track record was fitted against
const TRACK_AGE: f32 = 0.3;
/// Track record taken for targets without one, worse than most
const UNKNOWN_TRACK: f32 = 30.0;
/// Speed the slow term stops applying at, all of it applies standing still
const SLOW_SPEED: f32 = 250.0;
/// How likely each future is next to carrying on, as the log of its odds: turning 60 degrees
/// either way, 120 either way, turning back and stopping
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

/// How far off predictions end up and which ways targets go
#[derive(Clone, Copy, Debug)]
pub(super) struct Model {
    /// ln(error + `ERROR_FLOOR`) is these times the terms
    pub(super) error: [f32; TERMS],
    /// Spread of ln(error) around that
    pub(super) spread: f32,
    /// How likely each way is for a target with a typical track record at full speed
    pub(super) shares: [f32; WAYS],
}

impl Model {
    /// What the fit to logged shots found
    pub(super) fn fitted() -> Self {
        let mut shares = [1.0; WAYS];
        for (share, odds) in shares[1..].iter_mut().zip(SHARES) {
            *share = odds.exp();
        }
        let total: f32 = shares.iter().sum();
        Model {
            error: ERROR,
            spread: SPREAD,
            shares: shares.map(|s| s / total),
        }
    }

    /// Middle of ln(error + `ERROR_FLOOR`) for `inputs`
    pub(super) fn middle(&self, inputs: &Inputs) -> f32 {
        self.error
            .iter()
            .zip(inputs.terms())
            .map(|(e, t)| e * t)
            .sum()
    }

    /// How likely each way is for `inputs`
    fn weights(&self, inputs: &Inputs) -> [f32; WAYS] {
        let mut weights = self.shares;
        weights[0] *= inputs.carry_tilt().exp();
        let total: f32 = weights.iter().sum();
        weights.map(|w| w / total.max(1e-9))
    }

    /// How likely each way is to be the one a target took, having ended up `offset` from the
    /// prediction with the ways at `ways`, all flat
    pub(super) fn took(&self, inputs: &Inputs, ways: &[Vec3; WAYS], offset: &Vec3) -> [f32; WAYS] {
        let middle = self.middle(inputs);
        let weights = self.weights(inputs);
        let mut log_likely = [0.0; WAYS];
        for k in 0..WAYS {
            let apart = (*offset - ways[k]).length_2d().max(1.0);
            let z = ((apart + ERROR_FLOOR).ln() - middle) / self.spread;
            // Log-normal how far, spread evenly around
            log_likely[k] =
                weights[k].max(1e-9).ln() - 0.5 * z * z - (apart + ERROR_FLOOR).ln() - apart.ln();
        }
        let most = log_likely.iter().copied().fold(f32::MIN, f32::max);
        let likely = log_likely.map(|l| (l - most).exp());
        let total: f32 = likely.iter().sum();
        likely.map(|l| l / total)
    }
}

/// ln(error + `ERROR_FLOOR`) for a target that ended up `apart` from a way
pub(super) fn log_error(apart: f32) -> f32 {
    (apart + ERROR_FLOOR).ln()
}

/// What a shot's chance is worked out from
#[derive(Clone, Copy)]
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

    /// What the error model's terms multiply
    pub(super) fn terms(&self) -> [f32; TERMS] {
        let terms = [
            1.0,
            self.ahead.max(0.01).ln(),
            self.track(),
            self.slow(),
            if self.turning { 1.0 } else { 0.0 },
        ];
        std::array::from_fn(|i| terms[i] - TYPICAL[i])
    }

    /// Log of how much likelier carrying on is than for a typical target at full speed
    fn carry_tilt(&self) -> f32 {
        CARRY_TRACK * (self.track() - (TYPICAL_TRACK + TRACK_FLOOR).ln()) + CARRY_SLOW * self.slow()
    }
}

/// Where a target could end up, flat from the prediction: each way they could go with how
/// likely, and how far off from it they could be
pub(super) struct Spread {
    ways: [(Vec3, f32); WAYS],
    sizes: [f32; QUANTILES.len()],
}

impl Spread {
    /// `ways` are where each could put them, flat from the prediction, carrying on first
    pub(super) fn new(model: &Model, inputs: &Inputs, ways: &[Vec3; WAYS]) -> Self {
        let middle = model.middle(inputs);
        let sizes = QUANTILES.map(|z| ((middle + model.spread * z).exp() - ERROR_FLOOR).max(0.0));
        let weights = model.weights(inputs);
        Spread {
            ways: std::array::from_fn(|k| (ways[k].to_2d(), weights[k])),
            sizes,
        }
    }

    /// Chance of ending up within `radius` of flat `center`, both from the prediction
    pub(super) fn within(&self, center: &Vec3, radius: f32) -> f32 {
        let per_size = 1.0 / self.sizes.len() as f32;
        self.ways
            .iter()
            .map(|(way, weight)| {
                let apart = (*way - *center).length_2d();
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

    fn ways(futures: [Vec3; FUTURES]) -> [Vec3; WAYS] {
        std::array::from_fn(|k| {
            if k == 0 {
                Vec3::default()
            } else {
                futures[k - 1]
            }
        })
    }

    #[test]
    fn arc_matches_geometry() {
        assert_eq!(arc(10.0, 0.0, 20.0), 1.0);
        assert_eq!(arc(10.0, 0.0, 5.0), 0.0);
        assert_eq!(arc(0.0, 30.0, 20.0), 0.0);
        // A circle through the center: a third of it within its own radius of the center
        assert!((arc(10.0, 10.0, 10.0) - 1.0 / 3.0).abs() < 1e-4);
    }

    #[test]
    fn shares_add_up() {
        let futures = std::array::from_fn(|i| Vec3::new(i as f32 * 50.0, 0.0, 0.0));
        let spread = Spread::new(&Model::fitted(), &inputs(0.5, 300.0), &ways(futures));
        assert!((spread.within(&Vec3::default(), 1e6) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn further_ahead_is_less_sure() {
        let model = Model::fitted();
        let still = [Vec3::default(); WAYS];
        let near = Spread::new(&model, &inputs(0.3, 300.0), &still);
        let far = Spread::new(&model, &inputs(1.0, 300.0), &still);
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
        let spread = Spread::new(&Model::fitted(), &inputs(0.6, 300.0), &ways(futures));
        let mean = spread.mean();
        assert!(mean.x < -20.0, "{}", mean.x);
        assert!(mean.y.abs() < 1.0, "{}", mean.y);
        // A spot pulled back towards it catches more than one at the prediction
        let at_prediction = spread.within(&Vec3::default(), 88.0);
        let pulled_back = spread.within(&(mean * 0.75), 88.0);
        assert!(pulled_back > at_prediction, "{pulled_back} {at_prediction}");
    }

    #[test]
    fn took_the_nearest_way() {
        let futures = std::array::from_fn(|i| Vec3::new(0.0, (i as f32 + 1.0) * 150.0, 0.0));
        let ways = ways(futures);
        let took = Model::fitted().took(&inputs(0.3, 300.0), &ways, &Vec3::new(5.0, 455.0, 0.0));
        let best = (0..WAYS)
            .max_by(|&a, &b| took[a].total_cmp(&took[b]))
            .unwrap();
        assert_eq!(best, 3);
        assert!((took.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}
