//! What the aimbot recently predicted for each target, to tell how far to trust the next one.
//!
//! Each search remembers where it simulated its targets going. Once the server has sent where
//! they really went, the old prediction's error is a track record: players moving predictably
//! keep it small, ones dodging or changing direction don't.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

use once_cell::sync::Lazy;

use crate::{interfaces::Interfaces, types::Vec3};

/// Seconds of predictions kept per target
const KEEP: f32 = 1.0;

struct Made {
    /// Simulation time of the update the prediction started from
    start_time: f32,
    /// Where it had the target every tick from `start_time` on
    positions: Vec<Vec3>,
}

static TRACKS: Lazy<Mutex<HashMap<i32, VecDeque<Made>>>> = Lazy::new(Default::default);

/// Remember where a search had target `index` going, every tick from simulation time
/// `start_time`
pub(super) fn remember(index: i32, start_time: f32, positions: Vec<Vec3>) {
    let mut tracks = TRACKS.lock().unwrap();
    let made = tracks.entry(index).or_default();
    // Ones from after this update are from an earlier life or server
    made.retain(|m| m.start_time <= start_time && start_time - m.start_time <= KEEP);
    // Searches between updates all start from the same one, keep the newest
    if made.back().is_some_and(|m| m.start_time == start_time) {
        made.pop_back();
    }
    made.push_back(Made {
        start_time,
        positions,
    });
}

fn at(made: &Made, time: f32) -> Option<Vec3> {
    let tick = Interfaces::global_vars().interval_per_tick;
    let i = ((time - made.start_time) / tick).round();
    (i >= 0.0).then(|| made.positions.get(i as usize).copied())?
}

/// How far the prediction made nearest `horizon` seconds before simulation time `time` had
/// target `index` from `actual`, where they really were then, and how many seconds before it was
/// made
pub(super) fn recent_error(
    index: i32,
    time: f32,
    actual: &Vec3,
    horizon: f32,
) -> Option<(f32, f32)> {
    let tracks = TRACKS.lock().unwrap();
    let made = tracks
        .get(&index)?
        .iter()
        .filter(|m| m.start_time < time)
        .min_by(|a, b| {
            let off = |m: &Made| (time - m.start_time - horizon).abs();
            off(a).total_cmp(&off(b))
        })?;
    let predicted = at(made, time)?;
    Some((predicted.distance_to(actual), time - made.start_time))
}

/// How far the newest prediction made from an update before `start_time` had target `index` at
/// simulation time `time` from `position`. How much the latest update moved the prediction.
pub(super) fn jump(index: i32, start_time: f32, time: f32, position: &Vec3) -> Option<f32> {
    let tracks = TRACKS.lock().unwrap();
    let made = tracks
        .get(&index)?
        .iter()
        .rev()
        .find(|m| m.start_time < start_time)?;
    Some(at(made, time)?.distance_to(position))
}
