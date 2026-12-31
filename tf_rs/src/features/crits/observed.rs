//! The share of our ranged damage this round that came from random crits. The server turns down
//! ranged crits while it's well over the weapon's chance, and we only get told its number after
//! it has, so it's worked out from the damage we're told of.

use std::sync::Mutex;

use crate::{
    helpers,
    interfaces::{
        Interfaces,
        game_events::{GameEvent, Listener},
    },
    types::weapon,
};

const CRIT_MULTIPLIER: f32 = 3.0;
/// How far over the chance the share may go
const SLACK: f32 = 0.1;
/// The server's stats leave out more damage at once than this, or in Mann vs. Machine 5000
const MAX_DAMAGE: i32 = 1500;

/// Damage that isn't from the weapon being held, ranged whatever that is
const CUSTOM_BURNING: i32 = 3;
const CUSTOM_BLEEDING: i32 = 34;

const EVENTS: [&str; 3] = [
    "player_hurt",
    // Sent as a round starts, right before the server resets its stats
    "scorestats_accumulated_update",
    "mvm_reset_stats",
];

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Damage {
    /// All ranged damage, crits included
    pub ranged: i32,
    /// Ranged damage from crits, other than while boosted
    pub crit: i32,
}

impl Damage {
    fn share(&self) -> f32 {
        let normal = self.crit as f32 / CRIT_MULTIPLIER;
        normal / (normal + (self.ranged - self.crit) as f32)
    }

    /// CTFWeaponBase::CanFireRandomCriticalShot
    pub fn allows(&self, chance: f32) -> bool {
        self.ranged == 0 || self.share() <= chance + SLACK
    }

    /// Ranged damage without crits to do before crits are allowed again, 0 while they are
    pub fn needed(&self, chance: f32) -> i32 {
        if self.allows(chance) {
            return 0;
        }
        let normal = self.crit as f32 / CRIT_MULTIPLIER;
        let total = normal / (chance + SLACK);
        ((total - normal).ceil() as i32 - (self.ranged - self.crit)).max(1)
    }
}

static DAMAGE: Mutex<Damage> = Mutex::new(Damage { ranged: 0, crit: 0 });

static LISTENER: Listener = Listener::new(on_event);

pub fn listen() {
    for name in EVENTS {
        if !Interfaces::game_events().add_listener(&LISTENER, name) {
            log::warn!("Could not listen for {name}, the limit on crit damage may be off");
        }
    }
}

pub fn stop_listening() {
    Interfaces::game_events().remove_listener(&LISTENER);
}

/// This round's damage so far
pub fn damage() -> Damage {
    *DAMAGE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn reset() {
    *DAMAGE.lock().unwrap_or_else(|e| e.into_inner()) = Damage::default();
}

fn on_event(event: &GameEvent) {
    if event.name() != "player_hurt" {
        reset();
        return;
    }
    let engine = Interfaces::engine_client();
    let local = engine.get_localplayer_index();
    let attacker = engine.get_player_for_user_id(event.int(c"attacker"));
    let victim = engine.get_player_for_user_id(event.int(c"userid"));
    if attacker != local || victim == local {
        return;
    }
    // The weapon in hand as it lands, which is as close as the event gets
    let custom = event.int(c"custom");
    let melee = weapon::is_melee_class(event.int(c"weaponid"))
        && custom != CUSTOM_BURNING
        && custom != CUSTOM_BLEEDING;
    let amount = event.int(c"damageamount");
    if melee || !(0..=MAX_DAMAGE).contains(&amount) {
        return;
    }
    let boosted = helpers::get_localplayer().is_some_and(|p| p.is_crit_boosted());
    let mut damage = DAMAGE.lock().unwrap_or_else(|e| e.into_inner());
    damage.ranged += amount;
    if event.bool(c"crit") && !boosted {
        damage.crit += amount;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_done_yet_is_allowed() {
        assert!(Damage::default().allows(0.02));
        assert_eq!(Damage::default().needed(0.02), 0);
    }

    #[test]
    fn a_crit_counts_for_a_third() {
        // 90 of 90 + 660, exactly the limit of 0.12
        let damage = Damage {
            ranged: 270 + 660,
            crit: 270,
        };
        assert!((damage.share() - 0.12).abs() < 1e-6);
        assert!(
            !Damage {
                ranged: 929,
                crit: 270
            }
            .allows(0.02)
        );
        assert!(
            Damage {
                ranged: 931,
                crit: 270
            }
            .allows(0.02)
        );
    }

    #[test]
    fn needed_damage_is_just_enough() {
        for (ranged, crit, chance) in [(270, 270, 0.02), (1000, 810, 0.05), (600, 300, 0.08)] {
            let mut damage = Damage { ranged, crit };
            let needed = damage.needed(chance);
            assert!(needed > 0);
            damage.ranged += needed - 1;
            assert!(!damage.allows(chance));
            // Within a point of it, the limit itself is a matter of rounding
            damage.ranged += 2;
            assert!(damage.allows(chance));
        }
    }
}
