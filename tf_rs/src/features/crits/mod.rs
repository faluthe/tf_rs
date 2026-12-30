//! Random crits, picked instead of left to chance.
//!
//! Whether an attack is a random crit comes from a roll seeded by the command's number, the
//! weapon and the player. The number is ours to choose, so the roll is too: numbers after the
//! command's own are tried until one rolls what's wanted.
//!
//! The server keeps crits rare in two ways, both followed here so none are wasted:
//!
//! - Each weapon has a bucket that its shots fill and its crits drain, see `bucket`.
//! - Ranged crits stop while too much of the round's damage came from them, see `observed`.
//!
//! The bucket itself is the game's own, worked out by the client's prediction the same way as on
//! the server. Prediction runs commands again though, and the bucket isn't one of the fields it
//! puts back first, so `Predicted` does that.

mod bucket;
mod observed;

use std::sync::Mutex;

use nuklear::Nuklear;
use once_cell::sync::OnceCell;

use crate::{
    config::Config,
    features::{
        binds::Bind,
        overlay::{self, Grab, Row},
    },
    helpers::rng::{self, RandomStream},
    hooks,
    interfaces::Interfaces,
    types::{ConVar, CritState, Player, UserCmd, Weapon, WeaponClass, user_cmd::Buttons},
};
use bucket::{Bucket, Kind, RAPID_DURATION, RAPID_INTERVAL, Shot};
pub use observed::{listen, stop_listening};

/// Chance of a crit per attack, or for rapid fire the share of shots that should be, before the
/// player's multiplier
const CHANCE: f32 = 0.02;
const CHANCE_MELEE: f32 = 0.15;
/// Rolls are from 0 up to this
const ROLL_RANGE: i32 = 10000;

/// How many command numbers to try
const MAX_TRIES: i32 = 4096;

/// Most crits and shots counted for the indicator
const MAX_COUNTED_CRITS: u32 = 99;
const MAX_COUNTED_SHOTS: u32 = 999;

struct Cvars {
    cap: Option<ConVar>,
    bottom: Option<ConVar>,
    melee: Option<ConVar>,
    /// Whether rapid fire's last roll is kept apart from the predicted one
    nopred: Option<ConVar>,
}

fn cvars() -> &'static Cvars {
    static CVARS: OnceCell<Cvars> = OnceCell::new();
    CVARS.get_or_init(|| {
        let cvar = Interfaces::cvar();
        Cvars {
            cap: cvar.find_var("tf_weapon_criticals_bucket_cap"),
            bottom: cvar.find_var("tf_weapon_criticals_bucket_bottom"),
            melee: cvar.find_var("tf_weapon_criticals_melee"),
            nopred: cvar.find_var("tf_weapon_criticals_nopred"),
        }
    })
}

/// What decides whether the held weapon's next attack is a random crit
struct Roll {
    chance: f32,
    shot: Shot,
    bucket: Bucket,
    /// Mixed into the command's seed
    mask: i32,
    /// The seed last rolled with, which the game carries on from instead of starting over
    last_seed: i32,
    /// When rapid fire can roll again, and when its crits run out
    next_roll: f32,
    crits_until: f32,
}

impl Roll {
    /// None if the weapon can't randomly crit, or here can't be told
    fn of(localplayer: &Player, weapon: &Weapon) -> Option<Roll> {
        // Neither rolls, they override the check
        if matches!(
            weapon.weapon_class(),
            WeaponClass::Knife | WeaponClass::CompoundBow
        ) {
            return None;
        }
        let state = weapon.crit_state()?;
        let data = weapon.mode_data()?;
        let melee = weapon.is_melee();
        // Melee can be off or on whatever the rest is
        let enabled = match cvars().melee.map_or(1, |c| c.int()) {
            0 if melee => false,
            2.. if melee => true,
            _ => weapon.random_crits_enabled(),
        };
        if !enabled || !weapon.can_fire_critical_shot() {
            return None;
        }

        let mut damage = weapon.attrib_float(data.damage as f32, c"mult_dmg");
        if !melee && data.bullets >= 1 {
            damage *= weapon
                .attrib_float(data.bullets as f32, c"mult_bullets_per_shot")
                .trunc();
        }
        let mult = localplayer.crit_mult();
        let (base, kind) = if melee {
            (CHANCE_MELEE * mult, Kind::Melee)
        } else if data.rapid_fire_crits && data.fire_delay > 0.0 {
            let share = (CHANCE * mult).clamp(0.01, 0.99);
            let kind = Kind::Rapid {
                fire_delay: data.fire_delay,
                // The minigun checks on every command it's firing through
                check_delay: if matches!(weapon.weapon_class(), WeaponClass::Minigun) {
                    Interfaces::global_vars().interval_per_tick
                } else {
                    data.fire_delay
                },
            };
            (1.0 / (RAPID_DURATION / share - RAPID_DURATION), kind)
        } else {
            (CHANCE * mult, Kind::Single)
        };
        let chance = weapon.attrib_float(base, c"mult_crit_chance");
        if chance <= 0.0 || damage <= 0.0 {
            return None;
        }

        let (weapon_index, player_index) = (localplayer.active_weapon_index(), localplayer.index());
        let last_roll = if cvars().nopred.is_none_or(|c| c.int() != 0) {
            state.last_rapid_check
        } else {
            weapon.last_crit_check()
        };
        Some(Roll {
            chance,
            shot: Shot { damage, kind },
            bucket: Bucket {
                tokens: state.bucket,
                checks: state.checks,
                requests: state.requests,
                cap: cvars().cap.map_or(1000.0, |c| c.float()),
                bottom: cvars().bottom.map_or(-250.0, |c| c.float()),
            },
            mask: if melee {
                weapon_index << 16 | player_index << 8
            } else {
                weapon_index << 8 | player_index
            },
            last_seed: weapon.crit_seed(),
            next_roll: last_roll + RAPID_INTERVAL,
            crits_until: state.crit_time,
        })
    }

    fn is_rapid(&self) -> bool {
        matches!(self.shot.kind, Kind::Rapid { .. })
    }

    fn is_melee(&self) -> bool {
        self.shot.kind == Kind::Melee
    }

    /// Whether an attack at `curtime` rolls at all
    fn rolls_at(&self, curtime: f32) -> bool {
        !self.is_rapid() || (self.crits_until <= curtime && curtime >= self.next_roll)
    }

    /// Whether the server would let a winning roll be a crit
    fn allowed(&self) -> bool {
        self.bucket.affords(&self.shot) && self.damage_needed() == 0
    }

    fn damage_needed(&self) -> i32 {
        if self.is_melee() {
            0
        } else {
            observed::damage().needed(self.chance)
        }
    }

    /// The first command number from `from` on that rolls a crit, or one that doesn't
    fn find_number(&self, from: i32, crit: bool) -> Option<i32> {
        (0..MAX_TRIES)
            .map(|i| from.wrapping_add(i))
            .find(|&number| {
                let seed = rng::command_seed(number) ^ self.mask;
                seed != self.last_seed && wins(seed, self.chance) == crit
            })
    }
}

fn wins(seed: i32, chance: f32) -> bool {
    let roll = RandomStream::new(seed).int(0, ROLL_RANGE - 1);
    (roll as f32) < chance * ROLL_RANGE as f32
}

/// Whether the command makes the held weapon attack, and so check for a crit
fn attacks(localplayer: &Player, weapon: &Weapon, cmd: &UserCmd, was_attacking: bool) -> bool {
    let attacking = cmd.buttons & Buttons::InAttack as i32 != 0;
    let released = was_attacking && !attacking;
    match weapon.weapon_class() {
        WeaponClass::Minigun => attacking && weapon.minigun_firing(),
        WeaponClass::Pipebomblauncher | WeaponClass::StickyBallLauncher => {
            let begin = weapon.charge_begin_time();
            let full = weapon.attrib_float(MAX_STICKY_CHARGE, c"stickybomb_charge_rate");
            begin > 0.0 && (released || localplayer.curtime() - begin >= full)
        }
        // Either lit and let go of, or an ordinary shot
        WeaponClass::Cannon => released || (attacking && localplayer.can_attack()),
        _ if weapon.clip() == 0 => false,
        // Loads while attack is held and fires on letting go
        _ if weapon.attrib_float(0.0, c"auto_fires_full_clip") != 0.0 => localplayer.can_attack(),
        _ => attacking && localplayer.can_attack(),
    }
}

/// Seconds a sticky charges for, before attributes
const MAX_STICKY_CHARGE: f32 = 4.0;

/// What the indicator shows
#[derive(Clone, Copy)]
struct Status {
    available: u32,
    shots_until: Option<u32>,
    damage_needed: i32,
}

#[derive(Default)]
struct State {
    /// Attack was held on the last command
    was_attacking: bool,
    /// None without a weapon that can randomly crit
    status: Option<Status>,
}

static STATE: Mutex<State> = Mutex::new(State {
    was_attacking: false,
    status: None,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Give the command being built a number that rolls the crit we want, once everything that can
/// make it attack is done
pub fn run(localplayer: &Player, cmd: &mut UserCmd, config: &Config) {
    let config_crits = &config.crits;
    let was_attacking = {
        let attacking = cmd.buttons & Buttons::InAttack as i32 != 0;
        std::mem::replace(&mut state().was_attacking, attacking)
    };
    let force = Bind::Crit.on(config);
    if !force && !config_crits.melee && !config_crits.avoid && !config_crits.indicator {
        state().status = None;
        return;
    }

    let weapon = localplayer.active_weapon();
    let roll = weapon
        .as_ref()
        .and_then(|weapon| Some((weapon, Roll::of(localplayer, weapon)?)));
    state().status = roll
        .as_ref()
        .filter(|_| config_crits.indicator)
        .map(|(_, roll)| Status {
            available: roll.bucket.available(&roll.shot, MAX_COUNTED_CRITS),
            shots_until: roll.bucket.shots_until(&roll.shot, MAX_COUNTED_SHOTS),
            damage_needed: roll.damage_needed(),
        });
    let Some((weapon, roll)) = roll else {
        return;
    };

    if cmd.weapon_select != 0
        || !hooks::can_renumber()
        || localplayer.is_crit_boosted()
        || (roll.is_melee() && localplayer.next_melee_crits())
        || !roll.rolls_at(localplayer.curtime())
        || !attacks(localplayer, weapon, cmd, was_attacking)
    {
        return;
    }
    let wanted = force || (config_crits.melee && roll.is_melee());
    let crit = if wanted && roll.allowed() {
        true
    } else if config_crits.avoid {
        false
    } else {
        return;
    };
    if let Some(number) = roll.find_number(cmd.command_number, crit) {
        cmd.command_number = number;
    }
}

/// Forget the round and the last command when there's no game or we're dead, every frame
pub fn frame(alive: bool, in_game: bool) {
    if !in_game {
        observed::reset();
    }
    if !alive {
        *state() = State::default();
    }
}

static GRAB: Grab = Grab::new();

/// Draw the crits the held weapon has left, from SwapWindow. Returns where it was dragged to.
pub fn draw(nk: &Nuklear, config: &Config) -> Option<(f32, f32)> {
    if !config.crits.indicator {
        return None;
    }
    let row = |left: &str, right: String| Row {
        left: left.to_string(),
        right,
        right_color: None,
    };
    let mut rows = Vec::new();
    if let Some(status) = state().status {
        rows.push(row("Available", status.available.to_string()));
        if status.available == 0 {
            let shots = status
                .shots_until
                .map_or("-".to_string(), |shots| shots.to_string());
            rows.push(row("Shots until next", shots));
        }
        if status.damage_needed > 0 {
            rows.push(row("Damage needed", status.damage_needed.to_string()));
        }
    }
    let pos = (config.layout.crits_x, config.layout.crits_y);
    overlay::list(nk, &GRAB, "Crits", "", pos, &rows)
}

/// The held weapon's crit fields from before prediction ran a command
pub struct Predicted {
    weapon: Weapon,
    state: CritState,
}

impl Predicted {
    /// Before a command is run, only for one that was run before
    pub fn before_rerun(player: &Player) -> Option<Self> {
        let weapon = player.active_weapon()?;
        let state = weapon.crit_state()?;
        Some(Predicted { weapon, state })
    }

    /// Put them back, the command already counted the first time
    pub fn restore(self) {
        self.weapon.set_crit_state(&self.state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roll(chance: f32) -> Roll {
        Roll {
            chance,
            shot: Shot {
                damage: 90.0,
                kind: Kind::Single,
            },
            bucket: Bucket {
                tokens: 300.0,
                checks: 1,
                requests: 0,
                cap: 1000.0,
                bottom: -250.0,
            },
            mask: 345 << 8 | 1,
            last_seed: 0,
            next_roll: 0.0,
            crits_until: 0.0,
        }
    }

    #[test]
    fn seeds_win_as_often_as_the_chance() {
        let won = (0..20000)
            .filter(|&n| wins(rng::command_seed(n) ^ 0x15901, 0.05))
            .count();
        assert!((800..1200).contains(&won), "{won}");
    }

    #[test]
    fn found_numbers_roll_what_was_asked() {
        let roll = roll(0.02);
        for from in [1, 5000, 123456] {
            for crit in [true, false] {
                let number = roll.find_number(from, crit).unwrap();
                assert!((from..from + MAX_TRIES).contains(&number));
                assert_eq!(wins(rng::command_seed(number) ^ roll.mask, 0.02), crit);
            }
        }
    }

    #[test]
    fn the_last_seed_is_never_picked() {
        let mut roll = roll(0.02);
        let first = roll.find_number(1000, true).unwrap();
        roll.last_seed = rng::command_seed(first) ^ roll.mask;
        assert!(roll.find_number(1000, true).unwrap() > first);
    }

    #[test]
    fn rapid_fire_rolls_once_a_second_outside_its_crits() {
        let mut roll = roll(0.02);
        roll.shot.kind = Kind::Rapid {
            fire_delay: 0.1,
            check_delay: 0.1,
        };
        roll.next_roll = 11.0;
        assert!(!roll.rolls_at(10.9));
        assert!(roll.rolls_at(11.0));
        roll.crits_until = 12.0;
        assert!(!roll.rolls_at(11.5));
        assert!(roll.rolls_at(12.0));
    }
}
