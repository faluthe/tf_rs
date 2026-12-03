use core::f32;

use crate::{
    config::{AimbotConfig, Config},
    features::{
        backtrack::{self, Choice},
        melee, projectile,
    },
    globals::{Globals, Target},
    helpers,
    interfaces::{Interfaces, mask},
    player_db,
    types::{Entity, Player, Ray, TraceFilter, UserCmd, Vec3, Weapon, user_cmd::Buttons},
};

struct Candidate {
    target: Target,
    angle: Vec3,
    /// Simulation time of the backtrack record aimed at, none for where the target is now
    sim_time: Option<f32>,
}

fn world_visible(from: &Vec3, to: &Vec3) -> bool {
    let filter = TraceFilter::world_only();
    Interfaces::engine_trace()
        .trace(&Ray::init(from, to), mask::BULLET, &filter)
        .fraction
        >= 1.0
}

/// Aim with the active weapon, returns which backtrack tick the command should use
pub fn run(localplayer: &Player, cmd: *mut UserCmd, config: &Config) -> Choice {
    let cmd = unsafe { &mut *cmd };
    if !config.aimbot.master || Globals::read().is_spectated {
        Globals::write().target = None;
        return Choice::Auto;
    }

    let Some(weapon) = localplayer.active_weapon() else {
        Globals::write().target = None;
        return Choice::Auto;
    };

    if weapon.is_melee() && config.aimbot.melee {
        return melee::run(localplayer, &weapon, cmd, config);
    }

    if projectile::is_projectile_weapon(&weapon) {
        if config.aimbot.projectile {
            projectile::run(localplayer, &weapon, cmd, config);
        } else {
            Globals::write().target = None;
        }
        // Projectiles aren't lag compensated
        return Choice::Keep;
    }

    if !weapon.is_hitscan() {
        Globals::write().target = None;
        return Choice::Auto;
    }

    let best = get_target(localplayer, &weapon, &cmd.view_angles, config);
    Globals::write().target = best.as_ref().map(|c| c.target.clone());

    let Some(best) = best else {
        return Choice::Auto;
    };
    // Shoot at the record we aimed at, buildings and the present don't need a tick
    let choice = match best.sim_time {
        Some(sim_time) => Choice::Record(best.target.target_index, sim_time),
        None => Choice::Keep,
    };

    if best.target.should_headshot && weapon.spread() > 0.0 {
        return choice;
    }

    let key_down = config.aimbot.key.use_key && Globals::read().aimbot_key_down;
    let attacking = (cmd.buttons & Buttons::InAttack as i32) != 0;

    if wants_aim(&config.aimbot, key_down, attacking) && localplayer.can_attack() {
        cmd.view_angles = best.angle;
        if key_down {
            cmd.buttons |= Buttons::InAttack as i32;
        }
    }

    choice
}

/// How far `distance` is from the close range towards the far range, 0 to 1, always 0 with range
/// scaling off
fn range_share(aim: &AimbotConfig, distance: f32) -> f32 {
    if !aim.range_scale {
        return 0.0;
    }
    let (close, far) = (aim.close_range as f32, aim.far_range as f32);
    if far <= close {
        return if distance > close { 1.0 } else { 0.0 };
    }
    ((distance - close) / (far - close)).clamp(0.0, 1.0)
}

/// Furthest from the crosshair a target `distance` away can be, in degrees
pub fn fov_at(aim: &AimbotConfig, distance: f32) -> f32 {
    let (close, far) = (aim.fov as f32, aim.far_fov.min(aim.fov) as f32);
    close + (far - close) * range_share(aim, distance)
}

/// Share of the hit chance set that a projectile shot at a target `distance` away needs
pub fn hit_chance_scale(aim: &AimbotConfig, distance: f32) -> f32 {
    if !aim.range_scale {
        return 1.0;
    }
    let close = (aim.close_hit_chance as f32 / 100.0).clamp(0.0, 1.0);
    close + (1.0 - close) * range_share(aim, distance)
}

/// How far from the crosshair a target `fov` degrees off and `distance` away is, as a share of how
/// far it may be. Targets are ranked by it and only taken at 1 or under.
pub fn fov_score(aim: &AimbotConfig, fov: f32, distance: f32) -> f32 {
    fov / fov_at(aim, distance).max(0.01)
}

/// Whether the aimbot should take the shot, from the aim key or from firing normally
pub fn wants_aim(aim: &AimbotConfig, key_down: bool, attacking: bool) -> bool {
    if aim.key.use_key {
        key_down || (aim.aim_when_firing && attacking)
    } else {
        attacking
    }
}

/// Where a target can be shot at, as the hitscan aimbot ranks them
struct Pick {
    target: Target,
    /// Entity checked for visibility, buildings are traced to with the entity
    entity: Entity,
    /// Each point with its backtrack record, none for where the target is now
    points: Vec<(Vec3, Option<f32>)>,
    /// Ranked first whatever their field of view
    priority: bool,
    score: f32,
}

/// The target nearest the crosshair for its range, priority category first, and the point on it
/// nearest the crosshair that can be seen. Only that target is shot at: when none of its points
/// can be seen there is no shot.
// TODO: Add sentry + other entity checks
fn get_target(
    localplayer: &Player,
    weapon: &Weapon,
    view_angle: &Vec3,
    config: &Config,
) -> Option<Candidate> {
    let aim = &config.aimbot;
    let shoot_pos = localplayer.eye_pos();
    let score = |pos: &Vec3| {
        let fov = view_angle.fov_to(&helpers::calculate_angle(&shoot_pos, pos));
        fov_score(aim, fov, shoot_pos.distance_to(pos))
    };
    let mut best: Option<Pick> = None;
    let mut offer = |pick: Pick| {
        let ahead = best
            .as_ref()
            .is_none_or(|b| (pick.priority, -pick.score) > (b.priority, -b.score));
        if pick.score <= 1.0 && ahead {
            best = Some(pick);
        }
    };

    for (i, player) in helpers::enemies(localplayer, aim.ignore_invis) {
        let player_cat = if aim.ignore_category > 0 || aim.priority_category > 0 {
            let info = Interfaces::engine_client().get_player_info(i);
            let guid = str::from_utf8(&info.guid)
                .unwrap_or("")
                .trim_end_matches('\0');
            player_db::get(guid).index()
        } else {
            0
        };

        let is_priority = aim.priority_category > 0 && player_cat == aim.priority_category;

        if !is_priority && aim.ignore_category > 0 && player_cat == aim.ignore_category {
            continue;
        }

        let headshot = player.health() > 50 && weapon.can_headshot();

        // With backtrack the server rewinds to whichever record we pick, so aim at those
        let points: Vec<(Vec3, Option<f32>)> = if config.backtrack.enabled {
            backtrack::aim_points(i, config)
                .into_iter()
                .map(|(sim_time, head, body)| (if headshot { head } else { body }, Some(sim_time)))
                .collect()
        } else {
            let bone_id = if headshot {
                player.head_bone_id()
            } else {
                1 // Torso
            };
            player
                .get_bone_position(bone_id)
                .map(|pos| (pos, None))
                .into_iter()
                .collect()
        };
        let Some(nearest) = points
            .iter()
            .map(|(pos, _)| score(pos))
            .min_by(f32::total_cmp)
        else {
            continue;
        };
        offer(Pick {
            target: Target {
                target_index: i,
                should_headshot: headshot,
            },
            entity: *player,
            points,
            priority: is_priority,
            score: nearest,
        });
    }

    if aim.building_aim {
        for (i, entity) in helpers::enemy_buildings(localplayer) {
            let center = entity.origin() + (entity.mins() + entity.maxs()) * 0.5;
            offer(Pick {
                target: Target {
                    target_index: i,
                    should_headshot: false,
                },
                entity,
                points: vec![(center, None)],
                priority: false,
                score: score(&center),
            });
        }
    }

    let pick = best?;
    let mut points: Vec<(f32, Vec3, Option<f32>)> = pick
        .points
        .into_iter()
        .map(|(pos, sim_time)| (score(&pos), pos, sim_time))
        .filter(|(score, _, _)| *score <= 1.0)
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.into_iter().find_map(|(_, pos, sim_time)| {
        let visible = match sim_time {
            Some(_) => world_visible(&shoot_pos, &pos),
            None => helpers::is_ent_visible(&shoot_pos, &pos, &pick.entity, localplayer),
        };
        visible.then(|| Candidate {
            target: pick.target.clone(),
            angle: helpers::calculate_angle(&shoot_pos, &pos),
            sim_time,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aim() -> AimbotConfig {
        AimbotConfig {
            fov: 30,
            range_scale: true,
            close_range: 400,
            far_range: 2000,
            far_fov: 5,
            close_hit_chance: 25,
            ..Default::default()
        }
    }

    #[test]
    fn fov_narrows_with_range() {
        let aim = aim();
        assert_eq!(fov_at(&aim, 100.0), 30.0);
        assert_eq!(fov_at(&aim, 1200.0), 17.5);
        assert_eq!(fov_at(&aim, 5000.0), 5.0);
    }

    #[test]
    fn hit_chance_rises_with_range() {
        let aim = aim();
        assert_eq!(hit_chance_scale(&aim, 0.0), 0.25);
        assert_eq!(hit_chance_scale(&aim, 1200.0), 0.625);
        assert_eq!(hit_chance_scale(&aim, 2000.0), 1.0);
    }

    #[test]
    fn off_keeps_the_set_values() {
        let aim = AimbotConfig {
            range_scale: false,
            ..aim()
        };
        assert_eq!(fov_at(&aim, 5000.0), 30.0);
        assert_eq!(hit_chance_scale(&aim, 0.0), 1.0);
    }

    #[test]
    fn far_target_ranks_behind_a_wider_close_one() {
        let aim = aim();
        // 10 degrees off up close is a third of the way out, 4 far away most of it
        assert!(fov_score(&aim, 10.0, 300.0) < fov_score(&aim, 4.0, 3000.0));
        assert!(fov_score(&aim, 6.0, 3000.0) > 1.0);
    }
}
