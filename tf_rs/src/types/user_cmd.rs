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

impl UserCmd {
    /// CUserCmd::GetChecksum, the CRC-32 of each field in turn without the padding between them
    pub fn checksum(&self) -> u32 {
        let mut crc = Crc32::new();
        crc.add(&self.command_number.to_le_bytes());
        crc.add(&self.tick_count.to_le_bytes());
        for angle in [self.view_angles.x, self.view_angles.y, self.view_angles.z] {
            crc.add(&angle.to_le_bytes());
        }
        for speed in [self.forward_move, self.side_move, self.up_move] {
            crc.add(&speed.to_le_bytes());
        }
        crc.add(&self.buttons.to_le_bytes());
        crc.add(&[self.impulse]);
        crc.add(&self.weapon_select.to_le_bytes());
        crc.add(&self.weapon_subtype.to_le_bytes());
        crc.add(&self.random_seed.to_le_bytes());
        crc.add(&self.mouse_dx.to_le_bytes());
        crc.add(&self.mouse_dy.to_le_bytes());
        crc.finish()
    }
}

/// CInput's copy of a command as it was built, put back over the command when its CRC differs
#[repr(C)]
pub struct VerifiedUserCmd {
    pub cmd: UserCmd,
    pub crc: u32,
}

const _: () = {
    assert!(size_of::<UserCmd>() == 72);
    assert!(size_of::<VerifiedUserCmd>() == 80);
};

/// The CRC-32 the game checks commands with and mixes seeds with
pub struct Crc32(u32);

impl Crc32 {
    pub fn new() -> Self {
        Crc32(!0)
    }

    pub fn add(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= byte as u32;
            for _ in 0..8 {
                self.0 = (self.0 >> 1) ^ (0xEDB8_8320 & (self.0 & 1).wrapping_neg());
            }
        }
    }

    pub fn finish(self) -> u32 {
        !self.0
    }
}

#[repr(i32)]
pub enum Buttons {
    InAttack = 1 << 0,
    InJump = 1 << 1,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_check_value() {
        let mut crc = Crc32::new();
        crc.add(b"1234");
        crc.add(b"56789");
        assert_eq!(crc.finish(), 0xCBF4_3926);
    }
}
