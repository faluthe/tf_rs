//! How often shots really catch their target, against the hit chance they were found with.
//!
//! Whenever a search finds a shot, what it predicted is kept until the server says where the
//! target really was by then. Each then counts whether the target was within what the shot
//! covered, for the calibration readout.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

use once_cell::sync::Lazy;

use crate::{
    interfaces::Interfaces,
    types::{Player, Vec3},
};

/// Least seconds between samples of the same target, ones closer together say much the same
const SAMPLE_GAP: f32 = 0.1;
/// Most seconds between two updates a position is worked out between, and fastest a target can
/// move between them before it counts as teleporting
const UPDATE_GAP: f32 = 0.1;
const TELEPORT_SPEED: f32 = 2000.0;
/// Newest samples the calibration readout compares chances against hits over
const CALIBRATION_WINDOW: usize = 200;

/// What a search predicted for a target, waiting for where they really were
struct Sample {
    guid: String,
    /// Simulation time the prediction was for
    land: f32,
    predicted: Vec3,
    /// What the shot covered, flat from `predicted`, and its chance of catching them
    aim: (Vec3, f32, f32),
}

#[derive(Default)]
struct Calibration {
    /// Waiting samples and the last update seen, by entity index
    pending: HashMap<i32, Vec<Sample>>,
    last_update: HashMap<i32, (f32, Vec3)>,
    /// Chance and whether it caught them, newest last
    samples: VecDeque<(f32, bool)>,
}

static CALIBRATION: Lazy<Mutex<Calibration>> = Lazy::new(Default::default);

/// GUID of the player at entity `index`, by name for bots, who all share one
fn guid(index: i32) -> String {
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

/// Keep what a search predicted for target `index` until where they really were comes in.
/// `land` is the simulation time it's for, `aim` the circle the shot covers flat from
/// `predicted` and its chance.
pub(super) fn predicted(index: i32, land: f32, predicted: Vec3, aim: (Vec3, f32, f32)) {
    let guid = guid(index);
    let mut calibration = CALIBRATION.lock().unwrap();
    let pending = calibration.pending.entry(index).or_default();
    if pending
        .last()
        .is_some_and(|s| s.guid == guid && (land - s.land).abs() < SAMPLE_GAP)
    {
        return;
    }
    pending.push(Sample {
        guid,
        land,
        predicted,
        aim,
    });
}

/// Count waiting samples the server has now said where their target was for, after an update
/// came in
pub fn observe() {
    let mut calibration = CALIBRATION.lock().unwrap();
    if calibration.pending.is_empty() {
        return;
    }
    let entities = Interfaces::entity_list();
    let indexes: Vec<i32> = calibration.pending.keys().copied().collect();
    for index in indexes {
        let Some(target) = entities
            .get_client_entity::<Player>(index)
            .filter(|t| !t.is_dormant() && !t.is_dead())
        else {
            calibration.pending.remove(&index);
            calibration.last_update.remove(&index);
            continue;
        };
        let (time, origin) = (target.simulation_time(), target.network_origin());
        let last = calibration.last_update.insert(index, (time, origin));
        let Some((last_time, last_origin)) = last.filter(|(t, _)| *t < time) else {
            continue;
        };
        let gap = time - last_time;
        let teleported = origin.distance_to(&last_origin) > TELEPORT_SPEED * gap;
        let mut pending = calibration.pending.remove(&index).unwrap_or_default();
        let mut ready = Vec::new();
        pending.retain_mut(|s| {
            // Still to come, they're dropped with the target once it's gone
            if s.land > time {
                return true;
            }
            if s.land > last_time && gap <= UPDATE_GAP && !teleported {
                let real = last_origin + (origin - last_origin) * ((s.land - last_time) / gap);
                let offset = (real - s.predicted).to_2d();
                ready.push((std::mem::take(&mut s.guid), offset, s.aim));
            }
            false
        });
        if pending.is_empty() {
            calibration.last_update.remove(&index);
        } else {
            calibration.pending.insert(index, pending);
        }
        if ready.is_empty() {
            continue;
        }
        let guid = self::guid(index);
        for (sample_guid, offset, (center, radius, chance)) in ready {
            // The slot went to someone else
            if sample_guid != guid {
                continue;
            }
            let caught = (offset - center).length_2d() <= radius;
            if calibration.samples.len() == CALIBRATION_WINDOW {
                calibration.samples.pop_front();
            }
            calibration.samples.push_back((chance, caught));
        }
    }
}

/// Average chance over the newest samples, how many of them caught their target, and how many
pub fn calibration() -> Option<(f32, usize, usize)> {
    let calibration = CALIBRATION.lock().unwrap();
    let samples = &calibration.samples;
    let n = samples.len();
    if n == 0 {
        return None;
    }
    let chance: f32 = samples.iter().map(|(c, _)| c).sum();
    let caught = samples.iter().filter(|(_, c)| *c).count();
    Some((chance / n as f32, caught, n))
}
