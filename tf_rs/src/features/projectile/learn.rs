//! Keeps the hit chance model up to date with where targets really go.
//!
//! Whenever a search finds a shot, what it predicted is kept until the server says where the
//! target really was by then. Each of those works out how likely each way was to be the one they
//! took, and adds to:
//! - the error model, for everyone: a regression of how far off each way ended up, held towards
//!   the fitted model by as many made-up samples as it was fitted to
//! - which ways targets go, for everyone and for each player, each player held towards everyone
//!
//! Older samples count for less and less. What's learned for everyone is saved to
//! `~/.tf_rs_hitchance.cfg` every so often and on unload, and loaded on inject. Deleting it starts
//! over from the fit. Each player's is kept by their GUID until the game closes.

use std::{
    collections::{HashMap, VecDeque},
    env, fs,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use once_cell::sync::Lazy;

use super::hitchance::{Inputs, Model, TERMS, VARIANCE, WAYS, log_error};
use crate::{
    interfaces::Interfaces,
    types::{Player, Vec3},
};

/// Samples it takes for one to count half as much, for everyone and for a player
const HALF_LIFE: f64 = 20_000.0;
const PLAYER_HALF_LIFE: f64 = 150.0;
/// Made-up samples holding the error model to the fit, which ways everyone goes to the fit, and
/// which ways a player goes to everyone
const PRIOR: f64 = 400.0;
const PLAYER_PRIOR: f64 = 40.0;
/// Least seconds between samples of the same target, ones closer together say much the same
const SAMPLE_GAP: f32 = 0.1;
/// Most seconds between two updates a position is worked out between, and fastest a target can
/// move between them before it counts as teleporting
const UPDATE_GAP: f32 = 0.1;
const TELEPORT_SPEED: f32 = 2000.0;
/// Newest samples the calibration readout compares chances against hits over
const CALIBRATION_WINDOW: usize = 200;
const SAVE_EVERY: Duration = Duration::from_secs(60);
const FILE: &str = ".tf_rs_hitchance.cfg";
/// First line of the file, changed whenever what's in it changes
const VERSION: &str = "tf_rs hitchance 1";

/// What a search predicted for a target, waiting for where they really were
struct Sample {
    guid: String,
    /// Simulation time the prediction was for
    land: f32,
    inputs: Inputs,
    predicted: Vec3,
    /// Each way, flat from `predicted`
    ways: [Vec3; WAYS],
    /// What the shot covered, flat from `predicted`, and its chance of catching them
    aim: (Vec3, f32, f32),
}

/// What's learned for everyone, older samples counting less
#[derive(Clone, Default)]
struct Shared {
    /// Weighted sums of the terms times each other and times ln(error), and of ln(error) squared
    xx: [[f64; TERMS]; TERMS],
    xy: [f64; TERMS],
    yy: f64,
    /// Weighted samples behind the error model
    weight: f64,
    /// Weighted samples that took each way
    ways: [f64; WAYS],
}

#[derive(Default)]
struct Learner {
    shared: Shared,
    /// Which ways each player went, by GUID
    players: HashMap<String, [f64; WAYS]>,
    /// Waiting samples and the last update seen, by entity index
    pending: HashMap<i32, Vec<Sample>>,
    last_update: HashMap<i32, (f32, Vec3)>,
    /// The model as of the last sample, for everyone
    model: Option<Model>,
    changed: bool,
    saved: Option<Instant>,
    /// Chance and whether it caught them, newest last
    calibration: VecDeque<(f32, bool)>,
}

static LEARNER: Lazy<Mutex<Learner>> = Lazy::new(Default::default);

/// GUID of the player at entity `index`, by name for bots, who all share one
pub(super) fn guid(index: i32) -> String {
    let info = Interfaces::engine_client().get_player_info(index);
    let text = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_string()
    };
    let guid = text(&info.guid);
    if guid == "BOT" || guid.is_empty() {
        format!("BOT:{}", text(&info.name))
    } else {
        guid
    }
}

/// The model for the player with `guid`
pub(super) fn model(guid: &str) -> Model {
    let mut learner = LEARNER.lock().unwrap();
    let shared = learner.shared_model();
    match learner.players.get(guid) {
        Some(ways) => Model {
            shares: blend(ways, &shared.shares, PLAYER_PRIOR),
            ..shared
        },
        None => shared,
    }
}

/// Keep what a search predicted for target `index` until where they really were comes in.
/// `land` is the simulation time it's for, `ways` flat from `predicted`.
pub(super) fn predicted(
    index: i32,
    guid: String,
    land: f32,
    inputs: Inputs,
    predicted: Vec3,
    ways: [Vec3; WAYS],
    aim: (Vec3, f32, f32),
) {
    let mut learner = LEARNER.lock().unwrap();
    let pending = learner.pending.entry(index).or_default();
    if pending
        .last()
        .is_some_and(|s| s.guid == guid && (land - s.land).abs() < SAMPLE_GAP)
    {
        return;
    }
    pending.push(Sample {
        guid,
        land,
        inputs,
        predicted,
        ways,
        aim,
    });
}

/// Learn from waiting samples the server has now said where their target was for, after an
/// update came in
pub fn observe() {
    let mut learner = LEARNER.lock().unwrap();
    if learner.pending.is_empty() {
        return;
    }
    let entities = Interfaces::entity_list();
    let indexes: Vec<i32> = learner.pending.keys().copied().collect();
    for index in indexes {
        let Some(target) = entities
            .get_client_entity::<Player>(index)
            .filter(|t| !t.is_dormant() && !t.is_dead())
        else {
            learner.pending.remove(&index);
            learner.last_update.remove(&index);
            continue;
        };
        let (time, origin) = (target.simulation_time(), target.network_origin());
        let last = learner.last_update.insert(index, (time, origin));
        let Some((last_time, last_origin)) = last.filter(|(t, _)| *t < time) else {
            continue;
        };
        let gap = time - last_time;
        let teleported = origin.distance_to(&last_origin) > TELEPORT_SPEED * gap;
        let mut pending = learner.pending.remove(&index).unwrap_or_default();
        let mut ready = Vec::new();
        pending.retain_mut(|s| {
            // Still to come, they're dropped with the target once it's gone
            if s.land > time {
                return true;
            }
            if s.land > last_time && gap <= UPDATE_GAP && !teleported {
                let real = last_origin + (origin - last_origin) * ((s.land - last_time) / gap);
                let offset = (real - s.predicted).to_2d();
                ready.push((std::mem::take(&mut s.guid), s.inputs, offset, s.ways, s.aim));
            }
            false
        });
        if pending.is_empty() {
            learner.last_update.remove(&index);
        } else {
            learner.pending.insert(index, pending);
        }
        if ready.is_empty() {
            continue;
        }
        let guid = self::guid(index);
        for (sample_guid, inputs, offset, ways, (center, radius, chance)) in ready {
            // The slot went to someone else
            if sample_guid != guid {
                continue;
            }
            let caught = (offset - center).length_2d() <= radius;
            if learner.calibration.len() == CALIBRATION_WINDOW {
                learner.calibration.pop_front();
            }
            learner.calibration.push_back((chance, caught));
            learner.learn(&sample_guid, &inputs, &ways, &offset);
        }
    }
    if learner.changed && learner.saved.is_none_or(|s| s.elapsed() >= SAVE_EVERY) {
        learner.save();
    }
}

impl Learner {
    fn shared_model(&mut self) -> Model {
        let shared = &self.shared;
        *self.model.get_or_insert_with(|| shared.model())
    }

    fn learn(&mut self, guid: &str, inputs: &Inputs, ways: &[Vec3; WAYS], offset: &Vec3) {
        let shared = self.shared_model();
        let player = self.players.entry(guid.to_string()).or_insert([0.0; WAYS]);
        let model = Model {
            shares: blend(player, &shared.shares, PLAYER_PRIOR),
            ..shared
        };
        let took = model.took(inputs, ways, offset);

        let keep = 0.5f64.powf(1.0 / PLAYER_HALF_LIFE);
        for (count, t) in player.iter_mut().zip(took) {
            *count = *count * keep + t as f64;
        }

        let keep = 0.5f64.powf(1.0 / HALF_LIFE);
        let s = &mut self.shared;
        let x = inputs.terms().map(f64::from);
        for row in &mut s.xx {
            for v in row.iter_mut() {
                *v *= keep;
            }
        }
        for v in s.xy.iter_mut().chain(s.ways.iter_mut()) {
            *v *= keep;
        }
        s.yy *= keep;
        s.weight *= keep;
        for k in 0..WAYS {
            let t = took[k] as f64;
            let y = log_error((*offset - ways[k]).length_2d()) as f64;
            for i in 0..TERMS {
                for j in 0..TERMS {
                    s.xx[i][j] += t * x[i] * x[j];
                }
                s.xy[i] += t * x[i] * y;
            }
            s.yy += t * y * y;
            s.weight += t;
            s.ways[k] += t;
        }
        self.model = Some(self.shared.model());
        self.changed = true;
    }

    fn save(&mut self) {
        self.saved = Some(Instant::now());
        let Some(path) = path() else { return };
        if let Err(e) = fs::write(&path, self.shared.write()) {
            log::error!(
                "Couldn't save the hit chance model to {}: {e}",
                path.display()
            );
            return;
        }
        self.changed = false;
    }
}

/// `counts` of each way held towards `prior` by `strength` made-up samples
fn blend(counts: &[f64; WAYS], prior: &[f32; WAYS], strength: f64) -> [f32; WAYS] {
    let total: f64 = counts.iter().sum::<f64>() + strength;
    std::array::from_fn(|k| ((counts[k] + strength * prior[k] as f64) / total) as f32)
}

impl Shared {
    /// The fitted model moved by what's been learned
    fn model(&self) -> Model {
        let fitted = Model::fitted();
        // Least squares with `PRIOR` made-up samples of the fit, their terms varying as much as
        // logged shots' do
        let mut a = self.xx;
        let mut b = self.xy;
        for i in 0..TERMS {
            let hold = PRIOR * VARIANCE[i] as f64;
            a[i][i] += hold;
            b[i] += hold * fitted.error[i] as f64;
        }
        let Some(error) = solve(a, b) else {
            return fitted;
        };
        // What's left over around it, and the fit's spread for the made-up samples
        let mut left = self.yy;
        for i in 0..TERMS {
            left -= 2.0 * error[i] * self.xy[i];
            for j in 0..TERMS {
                left += error[i] * self.xx[i][j] * error[j];
            }
        }
        let prior_spread = (fitted.spread as f64).powi(2);
        let spread = ((left.max(0.0) + PRIOR * prior_spread) / (self.weight + PRIOR)).sqrt();
        Model {
            error: error.map(|e| e as f32),
            spread: spread as f32,
            shares: blend(&self.ways, &fitted.shares, PRIOR),
        }
    }

    fn write(&self) -> String {
        let line = |name: &str, values: &[f64]| {
            let values: Vec<String> = values.iter().map(|v| format!("{v:e}")).collect();
            format!("{name} {}\n", values.join(" "))
        };
        let mut out = format!("{VERSION}\n");
        for (i, row) in self.xx.iter().enumerate() {
            out += &line(&format!("xx{i}"), row);
        }
        out += &line("xy", &self.xy);
        out += &line("yy", &[self.yy]);
        out += &line("weight", &[self.weight]);
        out += &line("ways", &self.ways);
        out
    }

    fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != VERSION {
            return None;
        }
        let mut s = Shared::default();
        for line in lines {
            let mut words = line.split_whitespace();
            let name = words.next()?;
            let values: Vec<f64> = words.map(str::parse).collect::<Result<_, _>>().ok()?;
            if values.iter().any(|v| !v.is_finite()) {
                return None;
            }
            let into = |dest: &mut [f64]| {
                (values.len() == dest.len()).then(|| dest.copy_from_slice(&values))
            };
            match name {
                "xy" => into(&mut s.xy)?,
                "yy" => into(std::slice::from_mut(&mut s.yy))?,
                "weight" => into(std::slice::from_mut(&mut s.weight))?,
                "ways" => into(&mut s.ways)?,
                _ => {
                    let i: usize = name.strip_prefix("xx")?.parse().ok()?;
                    into(s.xx.get_mut(i)?)?
                }
            }
        }
        Some(s)
    }
}

/// x with `a` x = `b`, by elimination with the largest pivot
fn solve(mut a: [[f64; TERMS]; TERMS], mut b: [f64; TERMS]) -> Option<[f64; TERMS]> {
    for col in 0..TERMS {
        let pivot = (col..TERMS).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let (top, top_b) = (a[col], b[col]);
        for row in col + 1..TERMS {
            let f = a[row][col] / top[col];
            for (v, t) in a[row][col..].iter_mut().zip(&top[col..]) {
                *v -= f * t;
            }
            b[row] -= f * top_b;
        }
    }
    let mut x = [0.0; TERMS];
    for row in (0..TERMS).rev() {
        let rest: f64 = (row + 1..TERMS).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / a[row][row];
    }
    Some(x)
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var("HOME").ok()?).join(FILE))
}

/// Pick up what was learned before, if it was saved
pub fn load() {
    let Some(path) = path() else { return };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            log::error!("Couldn't read the hit chance model {}: {e}", path.display());
            return;
        }
    };
    let Some(shared) = Shared::read(&text) else {
        log::warn!(
            "{} isn't a hit chance model this version reads, starting from the fit",
            path.display()
        );
        return;
    };
    let mut learner = LEARNER.lock().unwrap();
    log::info!(
        "Loaded a hit chance model learned from {:.0} samples",
        shared.weight
    );
    learner.shared = shared;
    learner.model = None;
}

/// Average chance and share caught over the newest samples, and how many
pub fn calibration() -> Option<(f32, f32, usize)> {
    let learner = LEARNER.lock().unwrap();
    let n = learner.calibration.len();
    if n == 0 {
        return None;
    }
    let chance: f32 = learner.calibration.iter().map(|(c, _)| c).sum();
    let caught = learner.calibration.iter().filter(|(_, c)| *c).count();
    Some((chance / n as f32, caught as f32 / n as f32, n))
}

/// Save what's been learned, if anything new was
pub fn save() {
    let mut learner = LEARNER.lock().unwrap();
    if learner.changed {
        learner.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(ahead: f32) -> Inputs {
        Inputs {
            ahead,
            track: None,
            turning: false,
            speed: 300.0,
        }
    }

    fn close(a: &Model, b: &Model) -> bool {
        a.error
            .iter()
            .zip(b.error)
            .all(|(x, y)| (x - y).abs() < 1e-3)
            && (a.spread - b.spread).abs() < 1e-3
            && a.shares
                .iter()
                .zip(b.shares)
                .all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn nothing_learned_is_the_fit() {
        assert!(close(&Shared::default().model(), &Model::fitted()));
    }

    #[test]
    fn saves_and_loads() {
        let mut learner = Learner::default();
        let ways = std::array::from_fn(|k| Vec3::new(k as f32 * 40.0, 0.0, 0.0));
        for i in 0..50 {
            let offset = Vec3::new(120.0 + i as f32, 10.0, 0.0);
            learner.learn("a", &inputs(0.5), &ways, &offset);
        }
        let read = Shared::read(&learner.shared.write()).unwrap();
        assert!(close(&read.model(), &learner.shared.model()));
        assert!(Shared::read("something else\n").is_none());
    }

    #[test]
    fn learns_which_way_a_player_goes() {
        let mut learner = Learner::default();
        // Ways far apart along x, they always turn back
        let ways: [Vec3; WAYS] = std::array::from_fn(|k| Vec3::new(k as f32 * 300.0, 0.0, 0.0));
        let back = 5;
        for _ in 0..100 {
            learner.learn("a", &inputs(0.3), &ways, &ways[back]);
        }
        let shares = blend(
            &learner.players["a"],
            &learner.shared.model().shares,
            PLAYER_PRIOR,
        );
        assert!(shares[back] > 0.6, "{shares:?}");
        // Everyone moves less, held to the fit by many more made-up samples
        let everyone = learner.shared.model().shares[back];
        assert!(everyone > Model::fitted().shares[back] && everyone < shares[back]);
    }

    #[test]
    fn learns_errors_are_bigger() {
        let mut learner = Learner::default();
        let ways = [Vec3::default(); WAYS];
        let fitted = Model::fitted();
        for i in 0..2000 {
            let inputs = inputs(0.2 + (i % 10) as f32 * 0.1);
            // Twice as far off as the fit says
            let offset = Vec3::new(2.0 * fitted.middle(&inputs).exp(), 0.0, 0.0);
            learner.learn("a", &inputs, &ways, &offset);
        }
        let learned = learner.shared.model();
        let typical = inputs(0.7);
        let moved = learned.middle(&typical) - fitted.middle(&typical);
        assert!((0.5..0.8).contains(&moved), "{moved}");
    }
}
