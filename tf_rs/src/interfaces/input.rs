use std::ffi::c_void;

use crate::{
    helpers::module,
    types::{UserCmd, VerifiedUserCmd},
};

/// How many commands CInput keeps, MULTIPLAYER_BACKUP
pub const COMMAND_COUNT: usize = 90;

const COMMANDS: usize = 0x108;
const VERIFIED_COMMANDS: usize = 0x110;

/// The client's CInput singleton, which builds and keeps the commands we send
#[derive(Default, Clone)]
pub struct Input {
    this: *mut c_void,
}

impl Input {
    /// Find the static CTFInput instance through its vtable
    pub fn find() -> Option<Self> {
        let segments = module::segments("client.so");
        let vtable = module::vtable_of(&segments, c"8CTFInput")?;
        let this = module::find_object(&segments, vtable)?;
        Some(Input {
            this: this as *mut c_void,
        })
    }

    pub fn this(&self) -> *mut c_void {
        self.this
    }

    /// The command built for `sequence_number`, whatever number it has now
    pub fn command(&self, sequence_number: i32) -> *mut UserCmd {
        self.slot(COMMANDS, sequence_number)
    }

    /// The copy the command built for `sequence_number` is checked against
    pub fn verified_command(&self, sequence_number: i32) -> *mut VerifiedUserCmd {
        self.slot(VERIFIED_COMMANDS, sequence_number)
    }

    fn slot<T>(&self, offset: usize, sequence_number: i32) -> *mut T {
        if self.this.is_null() {
            return std::ptr::null_mut();
        }
        let slots = unsafe { *(self.this.byte_add(offset) as *const *mut T) };
        if slots.is_null() {
            return slots;
        }
        unsafe { slots.add(sequence_number as u32 as usize % COMMAND_COUNT) }
    }
}
