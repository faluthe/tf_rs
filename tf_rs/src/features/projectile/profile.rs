//! Where the projectile search spends its time, for perf.csv.
//!
//! Sections are timed exclusively: entering one pauses the one it's nested in, so the totals add
//! up to the whole search. Time outside any section counts as other. Only runs between `start`
//! and `finish`, otherwise entering a section does nothing.

use std::{cell::RefCell, time::Instant};

#[derive(Clone, Copy)]
pub enum Section {
    /// Picking targets and building the solver
    Setup = 1,
    /// Running the target's movement
    Sim,
    /// Working out aim angles
    Solve,
    /// Building projectile paths
    Path,
    /// Checking paths against the target, outside the traces themselves
    Check,
    /// Traces along paths and from the eye
    Trace,
    /// Finding splash spots, traces included
    Splash,
}

/// Other, then each section
pub const COUNT: usize = 8;
pub const NAMES: [&str; COUNT] = [
    "other", "setup", "sim", "solve", "path", "check", "trace", "splash",
];

#[derive(Default, Clone, Copy)]
pub struct Totals {
    pub ns: [u64; COUNT],
    pub calls: [u32; COUNT],
}

struct State {
    current: usize,
    since: Instant,
    totals: Totals,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

impl State {
    fn charge(&mut self, now: Instant) {
        self.totals.ns[self.current] += (now - self.since).as_nanos() as u64;
        self.since = now;
    }
}

pub fn start() {
    STATE.with_borrow_mut(|s| {
        *s = Some(State {
            current: 0,
            since: Instant::now(),
            totals: Totals::default(),
        })
    });
}

pub fn finish() -> Totals {
    STATE.with_borrow_mut(|s| {
        let Some(mut state) = s.take() else {
            return Totals::default();
        };
        state.charge(Instant::now());
        state.totals
    })
}

/// Time until dropped goes to `section`
#[must_use]
pub fn scope(section: Section) -> Scope {
    let prev = STATE.with_borrow_mut(|s| {
        let state = s.as_mut()?;
        state.charge(Instant::now());
        let prev = std::mem::replace(&mut state.current, section as usize);
        state.totals.calls[section as usize] += 1;
        Some(prev)
    });
    Scope { prev }
}

pub struct Scope {
    prev: Option<usize>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        let Some(prev) = self.prev else {
            return;
        };
        STATE.with_borrow_mut(|s| {
            if let Some(state) = s.as_mut() {
                state.charge(Instant::now());
                state.current = prev;
            }
        });
    }
}
