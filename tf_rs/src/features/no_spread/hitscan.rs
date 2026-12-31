//! Spread of bullets, FX_FireBullets

use super::steady;
use crate::{
    helpers::rng::RandomStream,
    types::{Player, Vec3, Weapon, WeaponClass},
};

/// Seconds since the last shot after which the first bullet goes right down the middle
const REST_PELLETS: f32 = 0.25;
const REST_SINGLE: f32 = 1.25;
/// How far off each of the two rolls added up for a bullet can be
const ROLL: f32 = 0.5;

/// override_projectile_type of weapons that fire what they always do, and of bullets
const DEFAULT_PROJECTILE: i32 = 0;
const BULLET: i32 = 1;

/// Shots of a weapon whose spread can be worked out
pub struct Bullets {
    spread: f32,
    count: i32,
    /// How far the first bullet's rolls can be off
    first_roll: f32,
}

/// Whether the weapon fires bullets. `Weapon::is_hitscan` is what the aimbot treats as hitscan.
pub fn fires_bullets(weapon: &Weapon) -> bool {
    let class = matches!(
        weapon.weapon_class(),
        WeaponClass::ShotgunPrimary
            | WeaponClass::ShotgunSoldier
            | WeaponClass::ShotgunHwg
            | WeaponClass::ShotgunPyro
            | WeaponClass::Scattergun
            | WeaponClass::Sniperrifle
            | WeaponClass::SniperrifleDecap
            | WeaponClass::SniperrifleClassic
            | WeaponClass::Minigun
            | WeaponClass::Smg
            | WeaponClass::ChargedSmg
            | WeaponClass::Pistol
            | WeaponClass::PistolScout
            | WeaponClass::Revolver
            | WeaponClass::HandgunScoutPrimary
            | WeaponClass::HandgunScoutSecondary
            | WeaponClass::SodaPopper
            | WeaponClass::PepBrawlerBlaster
    );
    let projectile = || weapon.attrib_float(0.0, c"override_projectile_type") as i32;
    class && matches!(projectile(), DEFAULT_PROJECTILE | BULLET)
}

impl Bullets {
    /// None if there's nothing to correct, or how it spreads can't be told
    pub fn of(localplayer: &Player, weapon: &Weapon) -> Option<Bullets> {
        let spread = weapon.spread();
        let data = weapon.mode_data()?;
        let count = weapon.bullets_per_shot(&data);
        if spread <= 0.0 || count < 1 {
            return None;
        }
        // The minigun's aren't pellets as far as fixed spread goes
        let pellets = data.bullets > 1 && !matches!(weapon.weapon_class(), WeaponClass::Minigun);
        if pellets && weapon.fixed_pattern()? {
            return None;
        }
        let rest = if count > 1 { REST_PELLETS } else { REST_SINGLE };
        let first_roll = if localplayer.curtime() - weapon.last_fire_time()? > rest {
            weapon.first_shot_spread()
        } else {
            ROLL
        };
        // Already hits what it's aimed at
        (first_roll != 0.0).then_some(Bullets {
            spread,
            count,
            first_roll,
        })
    }

    /// Angles that put a bullet where `view` points when fired with `seed`. Of several it's the
    /// one nearest their middle, so the rest land around it.
    pub fn correct(&self, view: Vec3, seed: i32) -> Option<Vec3> {
        let (x, y) = self.middle(seed & 255);
        let (x, y) = (x * self.spread, y * self.spread);
        steady(view, view, |angles| {
            let (forward, right, up) = angles.angle_vectors();
            (forward + right * x + up * y).to_angles()
        })
    }

    /// Rolls of the bullet nearest the average of them all
    fn middle(&self, seed: i32) -> (f32, f32) {
        let rolls: Vec<(f32, f32)> = (0..self.count)
            .map(|i| {
                let range = if i == 0 { self.first_roll } else { ROLL };
                bullet(seed + i, range)
            })
            .collect();
        let count = rolls.len() as f32;
        let (x, y) = rolls
            .iter()
            .fold((0.0, 0.0), |sum, roll| (sum.0 + roll.0, sum.1 + roll.1));
        let (x, y) = (x / count, y / count);
        let off = |roll: &(f32, f32)| (roll.0 - x).hypot(roll.1 - y);
        rolls
            .into_iter()
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or_default()
    }
}

/// How far right and up a bullet goes, before the weapon's spread
fn bullet(seed: i32, range: f32) -> (f32, f32) {
    let mut stream = RandomStream::new(seed);
    let mut roll = || stream.float(-range, range) + stream.float(-range, range);
    let x = roll();
    (x, roll())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direction(angles: Vec3, (x, y): (f32, f32), spread: f32) -> Vec3 {
        let (forward, right, up) = angles.angle_vectors();
        (forward + right * (x * spread) + up * (y * spread)).normalized()
    }

    #[test]
    fn a_single_bullet_goes_where_we_look() {
        let bullets = Bullets {
            spread: 0.08,
            count: 1,
            first_roll: ROLL,
        };
        for seed in 0..256 {
            for view in [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(-35.0, 179.9, 0.0),
                Vec3::new(70.0, -90.0, 0.0),
            ] {
                let fixed = bullets.correct(view, seed).unwrap();
                let fired = direction(fixed, bullet(seed, ROLL), 0.08).to_angles();
                assert!(fired.fov_to(&view) < 0.01, "{seed}");
            }
        }
    }

    #[test]
    fn pellets_are_recentered() {
        let bullets = Bullets {
            spread: 0.0675,
            count: 10,
            first_roll: ROLL,
        };
        let view = Vec3::new(5.0, 40.0, 0.0);
        let miss = |angles: Vec3, seed: i32| {
            let sum = (0..10).fold(Vec3::default(), |sum, i| {
                sum + direction(angles, bullet(seed + i, ROLL), 0.0675)
            });
            sum.to_angles().fov_to(&view)
        };
        let (mut before, mut after) = (0.0, 0.0);
        for seed in 0..256 {
            before += miss(view, seed);
            after += miss(bullets.correct(view, seed).unwrap(), seed);
            // One of them is dead on
            let fixed = bullets.correct(view, seed).unwrap();
            assert!((0..10).any(|i| {
                let fired = direction(fixed, bullet(seed + i, ROLL), 0.0675);
                fired.to_angles().fov_to(&view) < 0.01
            }));
        }
        assert!(after < before, "{after} {before}");
    }

    #[test]
    fn only_the_low_byte_of_the_seed_counts() {
        let bullets = Bullets {
            spread: 0.05,
            count: 4,
            first_roll: ROLL,
        };
        let fix = |seed| bullets.correct(Vec3::default(), seed).unwrap();
        assert!(fix(0x4B18_9680) == fix(0x80));
        assert!(fix(0x80) != fix(0x90));
    }
}
