//! TF2 cheat for Linux, built as a shared library and injected into the running game.
//! An educational reference for library injection, vtable hooking and Source engine
//! internals, a Rust port of [tf_c](https://github.com/faluthe/tf_c).
//!
//! Only use it where you're allowed to modify the game client: private servers, single
//! player and the like.
//!
//! Injection is done by the `inject` crate. Once loaded, the Delete key toggles the menu
//! and its Unload button restores every hook and unloads the library.
//!
//! Files:
//! - `tf_rs.log` next to the injected `.so`, truncated on each injection
//! - `~/.<name>.tf_rs.cfg` for each configuration, `default` is loaded at startup
//! - `~/.tf_rs_players.cfg` for player categories, see `player_db`

use std::{
    ffi::c_void,
    mem,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{hooks::Hooks, interfaces::Interfaces};

mod config;
mod features;
mod globals;
mod helpers;
mod hooks;
mod interfaces;
mod logger;
mod player_db;
mod traits;
mod types;

/// Run by the dynamic linker once `dlopen` has mapped and relocated us. `#[used]` keeps
/// it from being stripped since nothing references it.
#[used]
#[unsafe(link_section = ".init_array")]
static INIT: extern "C" fn() = {
    extern "C" fn init() {
        logger::init();
        match helpers::lib_path() {
            Some(path) => log::info!("Loaded from {}", path.to_string_lossy()),
            None => log::info!("Loaded"),
        }
        if let Err(e) = Interfaces::init() {
            log::error!("Interface init failed: {e:#}");
        }
        player_db::load();
        match Hooks::init() {
            Ok(()) => log::info!("Hooks installed"),
            Err(e) => log::error!("Hook init failed: {e:#}"),
        }
        features::shot_feed::listen();
        features::crits::listen();
    }
    init
};

/// Run by `dlclose` before we're unmapped, the game must not be left calling into our hooks.
#[used]
#[unsafe(link_section = ".fini_array")]
static FINI: extern "C" fn() = {
    extern "C" fn fini() {
        restore_hooks();
        logger::shutdown();
    }
    fini
};

static HOOKS_RESTORED: AtomicBool = AtomicBool::new(false);

fn restore_hooks() {
    if HOOKS_RESTORED.swap(true, Ordering::SeqCst) {
        return;
    }
    log::info!("Restoring hooks");
    features::shot_feed::stop_listening();
    features::crits::stop_listening();
    Hooks::restore();
}

/// Restore all hooks, then dlclose ourselves. The logger is closed by FINI
/// when the dlclose runs.
pub(crate) fn unload() {
    if HOOKS_RESTORED.load(Ordering::SeqCst) {
        return;
    }
    // The open menu made the cursor visible, hand it back to the game
    Interfaces::surface().set_cursor_visible(false);
    hooks::reset_thirdperson();
    restore_hooks();
    // Nothing may run after a successful dlclose_self, the logger is closing
    if let Err(e) = unsafe { dlclose_self() } {
        log::error!("Unload failed: {e:#}");
    }
}

unsafe fn dlclose_self() -> anyhow::Result<()> {
    unsafe {
        let Some(path) = helpers::lib_path() else {
            anyhow::bail!("dladdr failed");
        };

        // NOLOAD returns the existing handle but still takes a reference
        let handle = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD);
        if handle.is_null() {
            anyhow::bail!("dlopen failed: {}", dlerror_string());
        }
        // Drop that reference; the injector's dlopen reference keeps us mapped
        libc::dlclose(handle);

        /* The final dlclose unmaps this code, so it must not return into it.
         * Use dlclose itself as a thread start routine so it returns into libc.
         * The caller still has to get out of our code before the unmap, which
         * is a few instructions against thread creation plus dlclose. */
        let start: extern "C" fn(*mut c_void) -> *mut c_void =
            mem::transmute(libc::dlclose as unsafe extern "C" fn(*mut c_void) -> libc::c_int);

        log::info!("Unloading");

        let mut attr: libc::pthread_attr_t = mem::zeroed();
        libc::pthread_attr_init(&mut attr);
        libc::pthread_attr_setdetachstate(&mut attr, libc::PTHREAD_CREATE_DETACHED);
        let mut tid: libc::pthread_t = 0;
        let rc = libc::pthread_create(&mut tid, &attr, start, handle);
        libc::pthread_attr_destroy(&mut attr);
        if rc != 0 {
            anyhow::bail!("pthread_create failed: {rc}");
        }
    }

    Ok(())
}

/// Last dlopen/dlsym error, for error messages.
pub(crate) fn dlerror_string() -> String {
    unsafe {
        let err = libc::dlerror();
        if err.is_null() {
            return "unknown error".to_string();
        }
        std::ffi::CStr::from_ptr(err).to_string_lossy().into_owned()
    }
}
