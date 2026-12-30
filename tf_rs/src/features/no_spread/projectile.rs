//! Spread of projectiles, rolled from the command's own seed

use super::steady;
use crate::{
    features::projectile,
    helpers::rng::{self, RandomStream},
    types::{
        Player, UserCmd, Vec3, Weapon, WeaponClass,
        user_cmd::{Buttons, Crc32},
    },
};

/// Rolls made between the stream being seeded and the projectile's own: firing looks up its sound
/// twice, and each time rolls its volume, pitch and level
const SOUND_ROLLS: usize = 6;

/// The game's rand() goes up to this
const RAND_MAX: i32 = 0x7FFF;

/// Seconds the Huntsman can be held drawn before it shakes, and how far in degrees
const STEADY_DRAW: f32 = 5.0;
const SHAKE: f32 = 6.0;
/// Degrees syringes are off by at most
const SYRINGE_SPREAD: f32 = 1.5;
/// Speed pipes and stickies are off by at most, up and right
const PIPE_SPREAD: f32 = 10.0;

/// How a shot strays from the view
#[derive(Default)]
struct Stray {
    /// Added to the angles it's fired along
    angles: Vec3,
    pipe: Option<Pipe>,
}

struct Pipe {
    speed: f32,
    up_speed: f32,
    /// Speed added to the right and up
    right: f32,
    up: f32,
}

/// Angles that send the weapon's projectile where `cmd`'s would without spread
pub fn correct(localplayer: &Player, weapon: &Weapon, cmd: &UserCmd) -> Option<Vec3> {
    stray(localplayer, weapon, cmd)?.correct(cmd.view_angles)
}

/// None if the shot has no spread
fn stray(localplayer: &Player, weapon: &Weapon, cmd: &UserCmd) -> Option<Stray> {
    let class = weapon.weapon_class();
    let syringe = matches!(class, WeaponClass::SyringegunMedic);
    if !syringe && !projectile::is_projectile_weapon(weapon) {
        return None;
    }
    let has = |name| weapon.attrib_float(0.0, name) != 0.0;
    // Seeds each one apart
    if has(c"auto_fires_full_clip_all_at_once") {
        return None;
    }
    // Still loading
    if has(c"auto_fires_full_clip") && cmd.buttons & Buttons::InAttack as i32 != 0 {
        return None;
    }

    let mut stream = shot_stream(rng::command_seed(cmd.command_number));
    let mut stray = Stray::default();
    let spread = weapon.attrib_float(0.0, c"projectile_spread_angle");
    if spread != 0.0 {
        stray.angles = angle_spread(&mut stream, spread);
    }
    match class {
        WeaponClass::CompoundBow => {
            if localplayer.curtime() - weapon.charge_begin_time() >= STEADY_DRAW {
                stray.angles += shake(&mut stream);
            }
        }
        WeaponClass::SyringegunMedic => {
            let x = stream.float(-SYRINGE_SPREAD, SYRINGE_SPREAD);
            let y = stream.float(-SYRINGE_SPREAD, SYRINGE_SPREAD);
            stray.angles += Vec3::new(x, y, 0.0);
        }
        WeaponClass::Grenadelauncher | WeaponClass::Cannon | WeaponClass::Pipebomblauncher => {
            let (speed, up_speed) = projectile::launch_speeds(localplayer, weapon)?;
            stray.pipe = Some(Pipe::roll(&mut stream, speed, up_speed));
        }
        _ if spread == 0.0 => return None,
        _ => {}
    }
    Some(stray)
}

/// The stream as it is when a shot's spread is rolled. Playing the firing animation seeded it.
fn shot_stream(command_seed: i32) -> RandomStream {
    let mut stream = RandomStream::new(shared_seed(command_seed, "SelectWeightedSequence", 0));
    for _ in 0..SOUND_ROLLS {
        stream.float(0.0, 1.0);
    }
    stream
}

/// SeedFileLineHash, the seed of the rolls shared by client and server under `name`
fn shared_seed(command_seed: i32, name: &str, extra: i32) -> i32 {
    let mut crc = Crc32::new();
    crc.add(&command_seed.to_le_bytes());
    crc.add(&extra.to_le_bytes());
    crc.add(name.as_bytes());
    crc.finish() as i32
}

/// A roll of the game's rand(), up to `range` either way
fn rand(stream: &mut RandomStream, range: f32) -> f32 {
    stream.int(0, RAND_MAX) as f32 / RAND_MAX as f32 * (2.0 * range) - range
}

/// What projectile_spread_angle adds, CTFWeaponBase::GetSpreadAngles
fn angle_spread(stream: &mut RandomStream, spread: f32) -> Vec3 {
    let x = rand(stream, spread);
    let y = rand(stream, spread);
    // Rolled too, then dropped
    rand(stream, spread);
    Vec3::new(x, y, 0.0)
}

fn shake(stream: &mut RandomStream) -> Vec3 {
    let x = rand(stream, SHAKE);
    let y = rand(stream, SHAKE);
    Vec3::new(x, y, 0.0)
}

impl Pipe {
    /// Both rolls are in one expression, so which comes first is up to the compiler. In the
    /// Linux server's binary it's the one going up.
    fn roll(stream: &mut RandomStream, speed: f32, up_speed: f32) -> Pipe {
        let up = stream.float(-PIPE_SPREAD, PIPE_SPREAD);
        let right = stream.float(-PIPE_SPREAD, PIPE_SPREAD);
        Pipe {
            speed,
            up_speed,
            right,
            up,
        }
    }

    /// Which way it leaves when fired along `angles`, `spread` being whether it strays
    fn heading(&self, angles: Vec3, spread: bool) -> Vec3 {
        let (forward, right, up) = angles.angle_vectors();
        let (add_right, add_up) = if spread {
            (self.right, self.up)
        } else {
            (0.0, 0.0)
        };
        (forward * self.speed + right * add_right + up * (self.up_speed + add_up)).to_angles()
    }
}

impl Stray {
    fn correct(&self, view: Vec3) -> Option<Vec3> {
        match &self.pipe {
            Some(pipe) => steady(view, pipe.heading(view, false), |angles| {
                pipe.heading(angles + self.angles, true)
            }),
            None => steady(view, view, |angles| angles + self.angles),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CRC-32 of the same bytes worked out with Python's zlib
    #[test]
    fn shared_seeds_match_crc32() {
        for (seed, name, extra, expected) in [
            (0x0, "SelectWeightedSequence", 0, 0x8A2E1A98),
            (0x770B7539, "SelectWeightedSequence", 3, 0x6231A5A0),
        ] {
            assert_eq!(shared_seed(seed, name, extra) as u32, expected);
        }
    }

    #[test]
    fn rand_covers_the_range() {
        let mut stream = shot_stream(1234);
        let rolls: Vec<f32> = (0..2000).map(|_| rand(&mut stream, 6.0)).collect();
        assert!(rolls.iter().all(|r| (-6.0..=6.0).contains(r)));
        assert!(rolls.iter().any(|&r| r > 5.5) && rolls.iter().any(|&r| r < -5.5));
    }

    #[test]
    fn angle_spread_uses_three_rolls() {
        let mut stream = shot_stream(99);
        let mut plain = shot_stream(99);
        angle_spread(&mut stream, 3.0);
        for _ in 0..3 {
            plain.int(0, RAND_MAX);
        }
        assert_eq!(stream.int(0, 9999), plain.int(0, 9999));
    }

    #[test]
    fn pipes_leave_the_way_they_would_without_spread() {
        for seed in 0..200 {
            for (pitch, spread) in [(0.0, 0.0), (-40.0, 0.0), (60.0, 0.0), (-10.0, 3.0)] {
                let mut stream = shot_stream(seed);
                let stray = Stray {
                    angles: angle_spread(&mut stream, spread),
                    pipe: Some(Pipe::roll(&mut stream, 1200.0, 200.0)),
                };
                let pipe = stray.pipe.as_ref().unwrap();
                let view = Vec3::new(pitch, 179.0, 0.0);
                let fixed = stray.correct(view).unwrap();
                let left = pipe.heading(fixed + stray.angles, true);
                assert!(left.fov_to(&pipe.heading(view, false)) < 0.05, "{seed}");
            }
        }
    }

    #[test]
    fn syringes_are_aimed_off_by_the_roll() {
        let stray = Stray {
            angles: Vec3::new(1.0, -0.5, 0.0),
            pipe: None,
        };
        let fixed = stray.correct(Vec3::new(10.0, 20.0, 0.0)).unwrap();
        assert!(fixed.fov_to(&Vec3::new(9.0, 20.5, 0.0)) < 0.01);
    }
}
