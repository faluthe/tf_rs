use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use once_cell::sync::Lazy;

use crate::types::Vec3;

#[derive(Default)]
pub struct Globals {
    pub target: Option<Target>,
    pub aimbot_key_down: bool,
    pub aimbot_key_editing: bool,
    pub thirdperson_pressed: bool,
    pub thirdperson_key_editing: bool,
    pub landing_shoot_key_down: bool,
    pub landing_shoot_key_editing: bool,
}

#[derive(Default)]
pub struct Target {
    pub index: i32,
    pub should_headshot: bool,
    pub projectile_pred: Option<ProjectileTarget>,
}

#[derive(Default)]
pub struct ProjectileTarget {
    pub proj_start: Vec3,
    pub proj_end: Vec3,
    pub travel_time: f32,
    pub direction: Vec3,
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
}
