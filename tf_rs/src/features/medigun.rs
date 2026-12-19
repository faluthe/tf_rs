//! Medigun aimbot, keeps the beam on whichever teammate in range needs it most.
//!
//! The server only picks a new patient when attack is pressed: it traces from the eye along the
//! view for the medigun's range and takes the teammate it hits. Held, the beam then stays on them
//! until they move out of a longer reach, and moving it to someone else takes letting go first.

use crate::{
    config::Config,
    features::aimbot,
    globals::Target,
    helpers,
    interfaces::Interfaces,
    types::{Player, UserCmd, Vec3, Weapon, user_cmd::Buttons},
};

/// How far a newly picked patient can be, a little short of the medigun's 450 so the trace along
/// the view reaches their box
const RANGE: f32 = 440.0;

const ATTACK: i32 = Buttons::InAttack as i32;

/// A teammate the medigun could go to
struct Patient {
    index: i32,
    player: Player,
    priority: bool,
    /// Health over max health, above 1 when overhealed
    health: f32,
}

impl Patient {
    /// Whether `self` should be healed before `other`
    fn before(&self, other: &Patient) -> bool {
        (self.priority, other.health) > (other.priority, self.health)
    }

    fn hurt(&self) -> bool {
        self.health < 1.0
    }
}

pub fn run(localplayer: &Player, weapon: &Weapon, cmd: &mut UserCmd, config: &Config) {
    let aim = &config.aimbot;
    let prioritize = &aim.medigun_prioritize;
    let eye = localplayer.eye_pos();
    let team = localplayer.team();
    let categories = prioritize.any();
    let patient = |index: i32, player: Player| Patient {
        index,
        priority: categories && prioritize.contains(aimbot::player_category(index)),
        health: player.health() as f32 / player.max_health().max(1) as f32,
        player,
    };

    let current = weapon.healing_target().and_then(|i| {
        let player = Interfaces::entity_list().get_client_entity::<Player>(i)?;
        (!player.is_dead()).then(|| patient(i, player))
    });
    let best = helpers::players(localplayer, &aim.ignore, true)
        .filter(|(_, p)| p.team() == team)
        .filter_map(|(i, p)| {
            let center = middle(&p);
            (eye.distance_to(&center) <= RANGE
                && helpers::is_ent_visible(&eye, &center, &p.ent, localplayer))
            .then(|| patient(i, p))
        })
        .reduce(|a, b| if b.before(&a) { b } else { a });

    let Some(best) = best else {
        // Nobody else to go to, stay on whoever has the beam
        if let Some(current) = &current {
            mark(current);
            cmd.buttons |= ATTACK;
        } else {
            aimbot::publish(None);
        }
        return;
    };

    match current {
        // Only worth dropping the beam for someone prioritized over them, or someone hurt once
        // they're at full health
        Some(current)
            if current.index == best.index
                || !(best.priority && !current.priority
                    || best.hurt() && !current.hurt() && best.priority == current.priority) =>
        {
            mark(&current);
            cmd.buttons |= ATTACK;
        }
        // Let go so the next press can pick someone else
        Some(_) => {
            mark(&best);
            cmd.buttons &= !ATTACK;
        }
        None => {
            mark(&best);
            cmd.view_angles = helpers::calculate_angle(&eye, &middle(&best.player));
            cmd.buttons |= ATTACK;
        }
    }
}

fn mark(patient: &Patient) {
    aimbot::publish(Some(Target {
        target_index: patient.index,
        should_headshot: false,
    }));
}

/// The middle of a player's box, where the medigun's trace is aimed
fn middle(player: &Player) -> Vec3 {
    player.origin() + Vec3::new(0.0, 0.0, player.maxs().z / 2.0)
}
