use std::ffi::c_void;

use crate::types::Vec3;

#[repr(C)]
pub struct UserCmd {
    pub something: *mut c_void,
    pub command_number: i32,
    pub tick_count: i32,
    pub view_angles: Vec3,
    pub forward_move: f32,
    pub side_move: f32,
    pub up_move: f32,
    pub buttons: i32,
    pub impulse: u8,
    pub weapon_select: i32,
    pub weapon_subtype: i32,
    pub random_seed: i32,
    pub mouse_dx: i16,
    pub mouse_dy: i16,
    pub has_been_predicted: bool,
}

#[repr(i32)]
pub enum Buttons {
    InAttack = 1 << 0,
    InJump = 1 << 1,
    InDuck = 1 << 2,
    // InForward = 1 << 3,
    // InBack = 1 << 4,
    // InUse = 1 << 5,
    // InCancel = 1 << 6,
    // InLeft = 1 << 7,
    // InRight = 1 << 8,
    // InMoveLeft = 1 << 9,
    // InMoveRight = 1 << 10,
    // InAttack2 = 1 << 11,
    // InRun = 1 << 12,
    // InReload = 1 << 13,
    // InAlt1 = 1 << 14,
    // InAlt2 = 1 << 15,
    // InScore = 1 << 16,
    // InSpeed = 1 << 17,
    // InWalk = 1 << 18,
    // InZoom = 1 << 19,
    // InWeapon1 = 1 << 20,
    // InWeapon2 = 1 << 21,
    // InBullrush = 1 << 22,
    // InGrenade1 = 1 << 23,
    // InGrenade2 = 1 << 24,
    // InAttack3 = 1 << 25,
}
