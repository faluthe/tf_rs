//! Game events the server sends, like `player_hurt`. A listener is an object whose vtable the
//! engine calls into, ours is a static with a hand built one.

use std::ffi::{CStr, CString, c_char, c_void};

use crate::vfunc;

#[derive(Default, Clone)]
pub struct GameEvents {
    this: *mut c_void,
    vtable: *mut *mut c_void,
}

impl GameEvents {
    pub fn new(this: *mut c_void) -> Self {
        let vtable = unsafe { *(this as *mut *mut *mut c_void) };
        GameEvents { this, vtable }
    }

    /// Have `listener` hear the `name` events sent to us
    pub fn add_listener(&self, listener: &'static Listener, name: &str) -> bool {
        if self.this.is_null() {
            return false;
        }
        let Ok(name) = CString::new(name) else {
            return false;
        };
        let f = vfunc!(
            self.vtable,
            4,
            (*mut c_void, *const Listener, *const c_char, bool) -> bool
        );
        f(self.this, listener, name.as_ptr(), false)
    }

    /// Stop `listener` hearing anything
    pub fn remove_listener(&self, listener: &'static Listener) {
        if self.this.is_null() {
            return;
        }
        let f = vfunc!(self.vtable, 6, (*mut c_void, *const Listener) -> ());
        f(self.this, listener);
    }
}

/// One event, only valid during the call that hands it over
pub struct GameEvent {
    this: *mut c_void,
    vtable: *mut *mut c_void,
}

impl GameEvent {
    pub fn name(&self) -> &str {
        let f = vfunc!(self.vtable, 2, (*mut c_void) -> *const c_char);
        let name = f(self.this);
        if name.is_null() {
            return "";
        }
        unsafe { CStr::from_ptr(name) }.to_str().unwrap_or("")
    }

    pub fn int(&self, key: &CStr) -> i32 {
        let f = vfunc!(self.vtable, 7, (*mut c_void, *const c_char, i32) -> i32);
        f(self.this, key.as_ptr(), 0)
    }

    pub fn bool(&self, key: &CStr) -> bool {
        let f = vfunc!(self.vtable, 6, (*mut c_void, *const c_char, bool) -> bool);
        f(self.this, key.as_ptr(), false)
    }
}

/// An `IGameEventListener2`, handing each event to `on_event`
#[repr(C)]
pub struct Listener {
    vtable: &'static ListenerVtable,
    on_event: fn(&GameEvent),
}

#[repr(C)]
pub struct ListenerVtable {
    /// Complete and deleting destructors, never called on a static
    destructors: [extern "C" fn(*const Listener); 2],
    fire_game_event: extern "C" fn(*const Listener, *mut c_void),
    get_event_debug_id: extern "C" fn(*const Listener) -> i32,
}

/// What the engine expects a live listener to answer
const EVENT_DEBUG_ID_INIT: i32 = 42;

extern "C" fn destructor(_: *const Listener) {}

extern "C" fn fire_game_event(this: *const Listener, event: *mut c_void) {
    if event.is_null() {
        return;
    }
    let event = GameEvent {
        this: event,
        vtable: unsafe { *(event as *mut *mut *mut c_void) },
    };
    unsafe { ((*this).on_event)(&event) };
}

extern "C" fn get_event_debug_id(_: *const Listener) -> i32 {
    EVENT_DEBUG_ID_INIT
}

pub static LISTENER_VTABLE: ListenerVtable = ListenerVtable {
    destructors: [destructor, destructor],
    fire_game_event,
    get_event_debug_id,
};

impl Listener {
    pub const fn new(on_event: fn(&GameEvent)) -> Self {
        Listener {
            vtable: &LISTENER_VTABLE,
            on_event,
        }
    }
}
