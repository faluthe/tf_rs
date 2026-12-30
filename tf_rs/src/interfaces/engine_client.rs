use std::ffi::{CStr, c_char, c_void};

use crate::{
    types::{NetChannelInfo, PlayerInfo},
    vfunc,
};

#[derive(Default, Clone)]
pub struct EngineClient {
    this: *mut c_void,
    vtable: *mut *mut c_void,
}

impl EngineClient {
    pub fn new(this: *mut c_void) -> Self {
        let vtable = unsafe { *(this as *mut *mut *mut c_void) };
        EngineClient { this, vtable }
    }

    pub fn get_screen_size(&self) -> (i32, i32) {
        let mut width = 0;
        let mut height = 0;
        let f = vfunc!(
            self.vtable,
            5,
            extern "C" fn(*mut c_void, &mut i32, &mut i32) -> ()
        );
        f(self.this, &mut width, &mut height);
        (width, height)
    }

    /// Run `command` on the server as if typed into our console
    pub fn server_cmd(&self, command: &CStr) {
        let f = vfunc!(
            self.vtable,
            6,
            extern "C" fn(*mut c_void, *const c_char, bool) -> ()
        );
        f(self.this, command.as_ptr(), true);
    }

    pub fn get_player_info(&self, index: i32) -> PlayerInfo {
        let mut i = PlayerInfo::default();
        let f = vfunc!(
            self.vtable,
            8,
            extern "C" fn(*mut c_void, i32, &mut PlayerInfo) -> ()
        );
        f(self.this, index, &mut i);
        i
    }
    /// Entity index of the player with user id `user_id`, 0 for none
    pub fn get_player_for_user_id(&self, user_id: i32) -> i32 {
        let f = vfunc!(self.vtable, 9, extern "C" fn(*mut c_void, i32) -> i32);
        f(self.this, user_id)
    }

    pub fn get_localplayer_index(&self) -> i32 {
        let f = vfunc!(self.vtable, 12, extern "C" fn(*mut c_void) -> i32);
        f(self.this)
    }

    pub fn is_in_game(&self) -> bool {
        let f = vfunc!(self.vtable, 26, extern "C" fn(*mut c_void) -> bool);
        f(self.this)
    }

    pub fn get_max_clients(&self) -> i32 {
        let f = vfunc!(self.vtable, 21, extern "C" fn(*mut c_void) -> i32);
        f(self.this)
    }

    pub fn get_net_channel_info(&self) -> Option<NetChannelInfo> {
        let f = vfunc!(self.vtable, 72, extern "C" fn(*mut c_void) -> *mut c_void);
        NetChannelInfo::new(f(self.this))
    }
}
