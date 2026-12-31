use std::{ffi::CString, mem};

use libc::{RTLD_NOLOAD, RTLD_NOW, dlopen, dlsym};
use once_cell::sync::OnceCell;

/// Seconds since the game started, from the clock a server hosted by it uses too. None if it
/// can't be found.
pub fn float_time() -> Option<f64> {
    type FloatTime = extern "C" fn() -> f64;
    static FLOAT_TIME: OnceCell<Option<FloatTime>> = OnceCell::new();
    let f = FLOAT_TIME.get_or_init(|| unsafe {
        let path = CString::new("./bin/linux64/libtier0.so").unwrap();
        let handle = dlopen(path.as_ptr(), RTLD_NOLOAD | RTLD_NOW);
        let f = if handle.is_null() {
            handle
        } else {
            dlsym(handle, c"Plat_FloatTime".as_ptr())
        };
        if f.is_null() {
            log::warn!(
                "Plat_FloatTime not found, bullet spread is left alone: {}",
                crate::dlerror_string()
            );
            return None;
        }
        Some(mem::transmute::<*mut libc::c_void, FloatTime>(f))
    });
    f.map(|f| f())
}
