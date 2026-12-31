//! Lets commands be sent with another number than the one they were built for.
//!
//! The server and client each seed a command's rolls (crits, spread) from its number, so picking
//! the number picks the rolls. ClientMode's CreateMove hook writes it, but CInput isn't written
//! with that in mind:
//!
//! - It seeds the command from the number it was built for, so we'd predict other rolls than the
//!   server. `hk_input_create_move` seeds it again from the number it has.
//! - It keeps a copy with a checksum, and puts that back over a command which doesn't match. The
//!   copy also says the command wasn't predicted yet, so a command put back is predicted as new
//!   every time it's resent, repeating its sounds. The copy and checksum are updated too.
//! - GetUserCmd returns nothing for a command whose number isn't the one asked for, and an empty
//!   command is sent in its place. `hk_get_user_cmd` returns the ones we changed.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicI32, AtomicU8, Ordering},
};

use crate::{
    helpers::rng,
    hooks::Hooks,
    interfaces::{COMMAND_COUNT, Interfaces},
    types::UserCmd,
};

/// The number each command we changed was built for, 0 for the ones we didn't
static RENUMBERED: [AtomicI32; COMMAND_COUNT] = [const { AtomicI32::new(0) }; COMMAND_COUNT];

const UNCHECKED: u8 = 0;
const USABLE: u8 = 1;
const UNUSABLE: u8 = 2;

/// Whether CInput's commands are laid out like we expect, checked on the first command built
static LAYOUT: AtomicU8 = AtomicU8::new(UNCHECKED);

/// Whether a command being built may be given another number
pub fn can_renumber() -> bool {
    LAYOUT.load(Ordering::Relaxed) == USABLE
}

pub extern "C" fn hk_input_create_move(
    this: *mut c_void,
    sequence_number: i32,
    sample_time: f32,
    active: bool,
) {
    Hooks::input_create_move()
        .call_input_create_move(this, sequence_number, sample_time, active)
        .expect("Invalid CInput::CreateMove function signature");

    let input = Interfaces::input();
    let cmd = input.command(sequence_number);
    let verified = input.verified_command(sequence_number);
    if cmd.is_null() || verified.is_null() {
        return;
    }
    let (cmd, verified) = unsafe { (&mut *cmd, &mut *verified) };

    if LAYOUT.load(Ordering::Relaxed) == UNCHECKED {
        let matches = cmd.command_number == sequence_number
            && cmd.random_seed == rng::command_seed(sequence_number)
            && verified.crc == cmd.checksum();
        if !matches {
            log::warn!("CInput's commands aren't as expected, their numbers can't be changed");
        }
        LAYOUT.store(if matches { USABLE } else { UNUSABLE }, Ordering::Relaxed);
    }
    if !can_renumber() {
        return;
    }

    let renumbered = cmd.command_number != sequence_number;
    if renumbered {
        cmd.random_seed = rng::command_seed(cmd.command_number);
        verified.cmd.random_seed = cmd.random_seed;
        verified.crc = cmd.checksum();
    }
    slot(sequence_number).store(
        if renumbered { sequence_number } else { 0 },
        Ordering::Relaxed,
    );
}

pub extern "C" fn hk_get_user_cmd(this: *mut c_void, sequence_number: i32) -> *mut UserCmd {
    if sequence_number != 0 && slot(sequence_number).load(Ordering::Relaxed) == sequence_number {
        return Interfaces::input().command(sequence_number);
    }
    Hooks::get_user_cmd()
        .call_get_user_cmd(this, sequence_number)
        .expect("Invalid GetUserCmd function signature")
}

fn slot(sequence_number: i32) -> &'static AtomicI32 {
    &RENUMBERED[sequence_number as u32 as usize % COMMAND_COUNT]
}
