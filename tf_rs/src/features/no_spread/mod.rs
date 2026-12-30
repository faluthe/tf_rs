//! Aims shots off by as much as their spread will bring them back.
//!
//! Spread comes from a seeded roll, so knowing the seed is knowing where a shot goes:
//!
//! - Bullets are seeded with the server's clock, see `clock`, or with the command's own seed when
//!   `sv_usercmd_custom_random_seed` is off.
//! - Projectiles always use the command's own seed.

mod clock;
mod hitscan;
mod projectile;

use std::{
    ffi::CString,
    sync::{Mutex, MutexGuard},
};

use nuklear::Nuklear;
use once_cell::sync::OnceCell;

use crate::{
    config::Config,
    features::overlay::{self, Grab, Row},
    helpers::{plat_time, rng},
    interfaces::Interfaces,
    types::{ConVar, Player, UserCmd, Vec3, Weapon, bf_read, vec3::normalize_angle},
};
use clock::Clock;
use hitscan::Bullets;

/// HUD_PRINTCONSOLE, where TextMsg says playerperf's output goes
const PRINT_CONSOLE: u8 = 2;

/// Furthest off a corrected shot may still be, in degrees
const MAX_ERROR: f32 = 0.05;
/// Steepest pitch the game lets a view have
const MAX_PITCH: f32 = 89.0;

/// What bullets are seeded with
#[derive(Clone, Copy, Default, PartialEq)]
enum Source {
    /// The clock of a server elsewhere that hasn't told us its time yet
    #[default]
    Unknown,
    /// The command's own seed
    Command,
    /// Clock of the server we host, which is our own
    Local(f64),
    /// Clock of a server elsewhere
    Remote(f64),
}

struct State {
    clock: Clock,
    source: Source,
}

static STATE: Mutex<State> = Mutex::new(State {
    clock: Clock::new(),
    source: Source::Unknown,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Correct the angles of the command being built if it fires, once its number is final. Returns
/// whether they were changed.
pub fn run(localplayer: &Player, cmd: &mut UserCmd, config: &Config, attacks: bool) -> bool {
    let source = if config.no_spread.hitscan {
        find_source()
    } else {
        Source::Unknown
    };
    state().source = source;
    if !attacks {
        return false;
    }
    let Some(weapon) = localplayer.active_weapon() else {
        return false;
    };
    let corrected = if hitscan::fires_bullets(&weapon) {
        correct_bullets(localplayer, &weapon, cmd, source)
    } else if config.no_spread.projectile {
        projectile::correct(localplayer, &weapon, cmd)
    } else {
        None
    };
    match corrected {
        Some(angles) => {
            cmd.view_angles = angles;
            true
        }
        None => false,
    }
}

fn correct_bullets(
    localplayer: &Player,
    weapon: &Weapon,
    cmd: &UserCmd,
    source: Source,
) -> Option<Vec3> {
    // The minigun fires between its shots as far as crits go
    if !localplayer.can_attack() {
        return None;
    }
    let seed = match source {
        Source::Command => rng::command_seed(cmd.command_number),
        Source::Local(time) => clock::seed(time),
        Source::Remote(time) if clock::guessable(time) => clock::seed(time),
        Source::Remote(_) | Source::Unknown => return None,
    };
    Bullets::of(localplayer, weapon)?.correct(cmd.view_angles, seed)
}

/// Work out what bullets of the command being built will be seeded with, asking the server for its
/// time when needed
fn find_source() -> Source {
    static CUSTOM_SEED: OnceCell<ConVar> = OnceCell::new();
    // Not sent to clients, so for a server elsewhere this is what it's set to in our own game. It
    // may only turn up once we've hosted one.
    let custom_seed = CUSTOM_SEED
        .get_or_try_init(|| {
            Interfaces::cvar()
                .find_var("sv_usercmd_custom_random_seed")
                .ok_or(())
        })
        .map_or(true, |c| c.int() != 0);
    if !custom_seed {
        return Source::Command;
    }
    let engine = Interfaces::engine_client();
    let (Some(now), Some(net_channel)) = (plat_time::float_time(), engine.get_net_channel_info())
    else {
        return Source::Unknown;
    };
    if net_channel.is_loopback() {
        return Source::Local(now);
    }

    let (ask, server_time) = {
        let clock = &mut state().clock;
        (clock.ask(now), clock.server_time(now))
    };
    if ask {
        // Only the newest record of our own
        let command = format!("playerperf {} 1", engine.get_localplayer_index());
        engine.server_cmd(&CString::new(command).unwrap());
    }
    server_time.map_or(Source::Unknown, Source::Remote)
}

/// Take in a TextMsg, returns whether it was only meant for us
pub fn on_text(message: &[u8]) -> bool {
    let Some((&PRINT_CONSOLE, text)) = message.split_first() else {
        return false;
    };
    let tick = Interfaces::global_vars().interval_per_tick as f64;
    bf_read::string(text).is_some_and(|text| state().clock.reply(text, tick))
}

/// Forget the server's clock between games, every frame
pub fn frame(in_game: bool) {
    if !in_game {
        let mut state = state();
        state.clock = Clock::new();
        state.source = Source::Unknown;
    }
}

/// Angles near `view` whose shot, which goes along `fired` of them, heads for `target`
fn steady(view: Vec3, target: Vec3, fired: impl Fn(Vec3) -> Vec3) -> Option<Vec3> {
    let mut angles = view;
    for _ in 0..8 {
        let off = target - fired(angles);
        angles.x = (angles.x + off.x).clamp(-MAX_PITCH, MAX_PITCH);
        angles.y = normalize_angle(angles.y + normalize_angle(off.y));
    }
    // Looking nearly straight up or down it may not settle
    (fired(angles).fov_to(&target) < MAX_ERROR).then_some(angles)
}

static GRAB: Grab = Grab::new();

/// Draw whether bullets can be corrected, from SwapWindow. Returns where it was dragged to.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    if !config.no_spread.hitscan || !config.no_spread.indicator {
        return None;
    }
    let (side, time) = match state().source {
        Source::Unknown => ("Syncing", None),
        Source::Command => ("Synced", None),
        Source::Local(time) => ("Synced", Some(time)),
        Source::Remote(time) if clock::guessable(time) => ("Synced", Some(time)),
        Source::Remote(time) => ("Step too low", Some(time)),
    };
    let row = |left: &str, right: String| Row {
        left: left.to_string(),
        right,
        right_color: None,
    };
    let rows = match time {
        Some(time) => vec![
            row("Uptime", uptime(time)),
            row("Step", format!("{:.3} ms", clock::step(time))),
        ],
        None => vec![],
    };
    let pos = (config.layout.no_spread_x, config.layout.no_spread_y);
    overlay::list(nk, &GRAB, "No spread", side, pos, &rows)
}

fn uptime(seconds: f64) -> String {
    let minutes = seconds as u64 / 60;
    let (days, hours) = (minutes / 1440, minutes / 60 % 24);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {}m", minutes % 60),
        _ => format!("{days}d {hours}h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime_is_short() {
        assert_eq!(uptime(59.0), "0m");
        assert_eq!(uptime(8400.0), "2h 20m");
        assert_eq!(uptime(90000.0), "1d 1h");
    }

    #[test]
    fn steady_gives_up_when_it_cant_settle() {
        let view = Vec3::new(10.0, 20.0, 0.0);
        assert!(steady(view, view, |a| a + Vec3::new(3.0, -2.0, 0.0)).is_some());
        assert!(steady(view, view, |_| Vec3::default()).is_none());
        // Would have to aim past straight up
        let up = Vec3::new(-88.0, 0.0, 0.0);
        assert!(steady(up, up, |a| a + Vec3::new(3.0, 0.0, 0.0)).is_none());
    }
}
