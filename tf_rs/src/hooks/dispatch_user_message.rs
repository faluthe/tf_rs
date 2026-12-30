use std::ffi::c_void;

use crate::{features::no_spread, hooks::Hooks, types::BfRead};

/// Where TextMsg is in the client's list of user messages
const TEXT_MSG: i32 = 5;

pub extern "C" fn hk_dispatch_user_message(
    this: *mut c_void,
    msg_type: i32,
    message: *mut BfRead,
) -> bool {
    // Read without moving its position, everyone else still gets all of it
    if msg_type == TEXT_MSG
        && let Some(message) = unsafe { message.as_ref() }
        && let Some(bytes) = message.peek()
        && no_spread::on_text(&bytes)
    {
        return true;
    }
    Hooks::dispatch_user_message()
        .call_dispatch_user_message(this, msg_type, message)
        .expect("Invalid DispatchUserMessage function signature")
}
