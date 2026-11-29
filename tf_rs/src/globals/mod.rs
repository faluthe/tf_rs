use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use once_cell::sync::Lazy;

use crate::types::Vec3;

#[derive(Default)]
pub struct Globals {
    pub target: Option<Target>,
    pub aimbot_key_down: bool,
    pub aimbot_key_editing: bool,
    pub hit_chance_key_editing: bool,
    /// The hit chance key was down at the last event, so a press is only counted once
    pub hit_chance_key_down: bool,
    /// The hit chance key has switched to the low hit chance
    pub hit_chance_low: bool,
    pub thirdperson_pressed: bool,
    pub thirdperson_key_editing: bool,
    pub is_spectated: bool,
    pub unload_requested: bool,
    pub prediction: Option<PredictionPaths>,
    /// Where the shot the projectile aimbot would take lands, and the realtime to stop drawing at
    pub aim_preview: Option<(Vec3, f32)>,
}

#[derive(Default, Clone)]
pub struct Target {
    pub target_index: i32,
    pub should_headshot: bool,
}

/// Where the projectile aimbot expected its last shot and target to go
#[derive(Default, Clone)]
pub struct PredictionPaths {
    pub player: Vec<Vec3>,
    pub projectile: Vec<Vec3>,
    /// Outline of where the target could get to by the time it lands
    pub reach: Vec<Vec3>,
    /// Where an explosive blasts from and how far out it still counts as a hit
    pub blast: Option<(Vec3, f32)>,
    /// Realtime to stop drawing at
    pub until: f32,
}

// TODO: Use arc swap?
static G: Lazy<RwLock<Globals>> = Lazy::new(|| RwLock::new(Globals::default()));

impl Globals {
    pub fn write() -> RwLockWriteGuard<'static, Globals> {
        G.write().unwrap()
    }

    pub fn read() -> RwLockReadGuard<'static, Globals> {
        G.read().unwrap()
    }

    /// Read without waiting, none while something is writing
    pub fn try_read() -> Option<RwLockReadGuard<'static, Globals>> {
        G.try_read().ok()
    }
}
