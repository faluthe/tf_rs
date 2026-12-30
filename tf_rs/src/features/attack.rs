//! Whether the command being built makes the held weapon attack

use std::sync::atomic::{AtomicBool, Ordering};

use crate::types::{Player, UserCmd, Weapon, WeaponClass, user_cmd::Buttons};

/// Seconds a sticky charges for, before attributes
const MAX_STICKY_CHARGE: f32 = 4.0;

/// Attack was held on the last command
static WAS_ATTACKING: AtomicBool = AtomicBool::new(false);

/// Whether the command makes the held weapon attack. Call once per command, when nothing changes
/// its buttons any more.
pub fn attacks(localplayer: &Player, cmd: &UserCmd) -> bool {
    let attacking = cmd.buttons & Buttons::InAttack as i32 != 0;
    let released = WAS_ATTACKING.swap(attacking, Ordering::Relaxed) && !attacking;
    cmd.weapon_select == 0
        && localplayer
            .active_weapon()
            .is_some_and(|weapon| fires(localplayer, &weapon, attacking, released))
}

/// Forget the last command, while we're dead
pub fn reset() {
    WAS_ATTACKING.store(false, Ordering::Relaxed);
}

fn fires(localplayer: &Player, weapon: &Weapon, attacking: bool, released: bool) -> bool {
    match weapon.weapon_class() {
        WeaponClass::Minigun => attacking && weapon.minigun_firing(),
        WeaponClass::Pipebomblauncher | WeaponClass::StickyBallLauncher => {
            let begin = weapon.charge_begin_time();
            let full = weapon.attrib_float(MAX_STICKY_CHARGE, c"stickybomb_charge_rate");
            begin > 0.0 && (released || localplayer.curtime() - begin >= full)
        }
        // Held for as long as it's drawn
        WeaponClass::CompoundBow => released && weapon.charge_begin_time() > 0.0,
        // Either lit and let go of, or an ordinary shot
        WeaponClass::Cannon => released || (attacking && localplayer.can_attack()),
        _ if weapon.clip() == 0 => false,
        // Loads while attack is held and fires on letting go
        _ if weapon.attrib_float(0.0, c"auto_fires_full_clip") != 0.0 => localplayer.can_attack(),
        _ => attacking && localplayer.can_attack(),
    }
}
