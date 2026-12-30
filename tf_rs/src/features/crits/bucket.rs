//! The crit bucket each weapon keeps, CBaseCombatWeapon::AddToCritBucket and
//! IsAllowedToWithdrawFromCritBucket. Every check adds the shot's damage, and a crit takes out
//! more the more often the seed has asked for one.

const CRIT_MULTIPLIER: f32 = 3.0;
/// Seconds of crits a rapid fire weapon gets, paid for up front
pub const RAPID_DURATION: f32 = 2.0;
/// Seconds between a rapid fire weapon's rolls
pub const RAPID_INTERVAL: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Single,
    Rapid {
        /// Seconds between shots
        fire_delay: f32,
        /// Seconds between checks, which add to the bucket whether or not they roll
        check_delay: f32,
    },
    Melee,
}

/// One attack as the bucket sees it
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shot {
    pub damage: f32,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bucket {
    pub tokens: f32,
    pub checks: i32,
    pub requests: i32,
    pub cap: f32,
    pub bottom: f32,
}

impl Bucket {
    fn add(&mut self, damage: f32) {
        if self.tokens < self.cap {
            self.tokens = (self.tokens + damage).min(self.cap);
        }
    }

    /// An attack whose seed asks for a crit, whether it's one
    pub fn crit(&mut self, shot: &Shot) -> bool {
        self.add(shot.damage);
        self.checks += 1;
        self.requests += 1;
        let cost = self.cost(shot);
        if cost > self.tokens {
            return false;
        }
        self.tokens = (self.tokens - cost).max(self.bottom);
        true
    }

    /// An attack whose seed doesn't ask for a crit
    pub fn miss(&mut self, shot: &Shot) {
        self.add(shot.damage);
        self.checks += 1;
    }

    /// What a crit costs, with this attack already counted
    fn cost(&self, shot: &Shot) -> f32 {
        let damage = match shot.kind {
            Kind::Rapid { fire_delay, .. } => {
                (shot.damage * (RAPID_DURATION / fire_delay)).min(self.cap / CRIT_MULTIPLIER)
            }
            _ => shot.damage,
        };
        let mult = match shot.kind {
            Kind::Melee => 0.5,
            _ => {
                let ratio = self.requests as f32 / self.checks as f32;
                1.0 + ((ratio - 0.1) / 0.9).clamp(0.0, 1.0) * 2.0
            }
        };
        damage * CRIT_MULTIPLIER * mult
    }

    /// Whether an attack made now could be a crit
    pub fn affords(mut self, shot: &Shot) -> bool {
        self.crit(shot)
    }

    /// How many crits in a row could be had from now, up to `max`
    pub fn available(mut self, shot: &Shot, max: u32) -> u32 {
        (0..max).take_while(|_| self.crit(shot)).count() as u32
    }

    /// How many shots without a crit it takes before one can be had, none when it takes more
    /// than `max`
    pub fn shots_until(mut self, shot: &Shot, max: u32) -> Option<u32> {
        let (rolls_after, shots_per_check) = match shot.kind {
            Kind::Rapid {
                fire_delay,
                check_delay,
            } => (
                (RAPID_INTERVAL / check_delay).ceil().max(1.0) as u32,
                check_delay / fire_delay,
            ),
            _ => (1, 1.0),
        };
        let mut check = 0;
        loop {
            if check % rolls_after == 0 && self.affords(shot) {
                return Some((check as f32 * shots_per_check).ceil() as u32);
            }
            if check as f32 * shots_per_check >= max as f32 {
                return None;
            }
            if check % rolls_after == 0 {
                self.miss(shot);
            } else {
                self.add(shot.damage);
            }
            check += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROCKET: Shot = Shot {
        damage: 90.0,
        kind: Kind::Single,
    };
    const BAT: Shot = Shot {
        damage: 35.0,
        kind: Kind::Melee,
    };
    const MINIGUN: Shot = Shot {
        damage: 36.0,
        kind: Kind::Rapid {
            fire_delay: 0.1,
            check_delay: 0.015,
        },
    };

    fn fresh() -> Bucket {
        Bucket {
            tokens: 300.0,
            checks: 1,
            requests: 0,
            cap: 1000.0,
            bottom: -250.0,
        }
    }

    #[test]
    fn misses_fill_up_to_the_cap() {
        let mut bucket = fresh();
        bucket.miss(&ROCKET);
        assert_eq!(
            (bucket.tokens, bucket.checks, bucket.requests),
            (390.0, 2, 0)
        );
        for _ in 0..20 {
            bucket.miss(&ROCKET);
        }
        assert_eq!(bucket.tokens, 1000.0);
    }

    #[test]
    fn denied_crits_still_count_as_asked_for() {
        // Asked for 1 in 2: 1 + (0.5 - 0.1) / 0.9 * 2 times 270, more than the 390 it holds
        let mut bucket = fresh();
        assert!(!bucket.crit(&ROCKET));
        assert_eq!(
            (bucket.tokens, bucket.checks, bucket.requests),
            (390.0, 2, 1)
        );
    }

    #[test]
    fn rarely_asking_costs_the_least() {
        let mut bucket = Bucket {
            tokens: 1000.0,
            checks: 99,
            ..fresh()
        };
        assert!(bucket.crit(&ROCKET));
        assert_eq!(bucket.tokens, 730.0);
    }

    #[test]
    fn melee_costs_half_however_often() {
        let mut bucket = Bucket {
            requests: 50,
            checks: 50,
            ..fresh()
        };
        assert!(bucket.crit(&BAT));
        assert_eq!(bucket.tokens, 300.0 + 35.0 - 35.0 * 1.5);
    }

    #[test]
    fn rapid_fire_never_costs_more_than_the_cap_before_the_multiplier() {
        let full = Bucket {
            tokens: 1000.0,
            checks: 99,
            ..fresh()
        };
        // 36 * 20 * 3 is over the cap
        let mut bucket = full;
        assert!(bucket.crit(&MINIGUN));
        assert!(bucket.tokens.abs() < 0.01);
        assert!(!bucket.crit(&MINIGUN));
    }

    #[test]
    fn available_and_until_agree_with_playing_it_out() {
        let mut bucket = Bucket {
            tokens: 1000.0,
            checks: 30,
            requests: 1,
            ..fresh()
        };
        let available = bucket.available(&ROCKET, 100);
        for _ in 0..available {
            assert!(bucket.crit(&ROCKET));
        }
        assert!(!bucket.affords(&ROCKET));

        let shots = bucket.shots_until(&ROCKET, 1000).unwrap();
        assert!(shots > 0);
        for _ in 0..shots {
            assert!(!bucket.affords(&ROCKET));
            bucket.miss(&ROCKET);
        }
        assert!(bucket.affords(&ROCKET));
    }

    #[test]
    fn rapid_fire_waits_for_the_next_roll() {
        let empty = Bucket {
            tokens: 0.0,
            checks: 99,
            ..fresh()
        };
        // Refilled well within a second, but the next roll is 67 checks of 0.15 shots away
        assert_eq!(empty.shots_until(&MINIGUN, 1000), Some(11));
    }
}
