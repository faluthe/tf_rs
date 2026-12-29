use core::f32;

use crate::{
    config::{AimbotConfig, CategorySet, Config},
    features::{
        backtrack::{self, Choice},
        binds::Bind,
        medigun, melee, projectile,
    },
    globals::{Globals, Target},
    helpers,
    interfaces::{Interfaces, mask},
    player_db,
    types::{Entity, Player, Ray, TraceFilter, UserCmd, Vec3, Weapon, user_cmd::Buttons},
};

/// Where a hitscan shot at the selected target goes
struct Shot {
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

/// The aimbot is on and not disabled by its key
pub fn enabled(config: &Config) -> bool {
    config.aimbot.master && !Bind::AimDisable.on(config)
}

/// Whether the aimbot holds off for a spectator, unless the key to aim anyway is on
pub fn held_off(config: &Config) -> bool {
    Globals::read().is_spectated && !Bind::AimSpectated.on(config)
}

/// Aim with the active weapon, returns which backtrack tick the command should use
pub fn run(localplayer: &Player, cmd: *mut UserCmd, config: &Config) -> Choice {
    let cmd = unsafe { &mut *cmd };
    if !enabled(config) || held_off(config) {
        publish(None);
        return Choice::Auto;
    }

    let Some(weapon) = localplayer.active_weapon() else {
        publish(None);
        return Choice::Auto;
    };

    if weapon.is_melee() && config.aimbot.melee {
        return melee::run(localplayer, &weapon, cmd, config);
    }

    if weapon.is_medigun() {
        if config.aimbot.medigun {
            medigun::run(localplayer, &weapon, cmd, config);
        } else {
            publish(None);
        }
        return Choice::Auto;
    }

    if projectile::is_projectile_weapon(&weapon) {
        if config.aimbot.projectile {
            projectile::run(localplayer, &weapon, cmd, config);
        } else {
            publish(None);
        }
        // Projectiles aren't lag compensated
        return Choice::Keep;
    }

    if !weapon.is_hitscan() {
        publish(None);
        return Choice::Auto;
    }

    // The best target with a point that can be seen, whether or not we're shooting this tick
    let crosshair = Crosshair::new(&config.aimbot, localplayer.eye_pos(), cmd.view_angles);
    let found = rank_hitscan(localplayer, &weapon, &crosshair, config)
        .into_iter()
        .find_map(|s| Some((hitscan_shot(localplayer, &crosshair, &s)?, s)));
    publish(found.as_ref().map(|(_, s)| Target {
        target_index: s.index,
        should_headshot: s.data.headshot,
    }));
    let Some((shot, selected)) = found else {
        return Choice::Auto;
    };
    aim_hitscan(localplayer, &weapon, cmd, config, &selected, shot)
}

/// Shoot at the selected target's visible point
fn aim_hitscan(
    localplayer: &Player,
    weapon: &Weapon,
    cmd: &mut UserCmd,
    config: &Config,
    selected: &Selected<HitscanPoints>,
    shot: Shot,
) -> Choice {
    // Shoot at the record we aimed at, buildings and the present don't need a tick
    let choice = match shot.sim_time {
        Some(sim_time) => Choice::Record(selected.index, sim_time),
        None => Choice::Keep,
    };

    if selected.data.headshot && weapon.spread() > 0.0 {
        return choice;
    }

    let key_down = Bind::Aim.on(config);
    let attacking = (cmd.buttons & Buttons::InAttack as i32) != 0;

    if wants_aim(&config.aimbot, key_down, attacking) && localplayer.can_attack() {
        cmd.view_angles = shot.angle;
        if key_down {
            cmd.buttons |= Buttons::InAttack as i32;
        }
    }

    choice
}

/// Set the target the ESP marks, whether or not there's a shot at it this tick
pub fn publish(target: Option<Target>) {
    Globals::write().target = target;
}

/// An enemy the aimbot can go for
#[derive(Clone, Copy)]
pub enum Pick {
    Player(Player),
    Building(Entity),
}

/// The enemy the aimbot goes for this tick, chosen before working out whether there's a shot
pub struct Selected<T> {
    pub index: i32,
    pub pick: Pick,
    /// How far away the point it was ranked by is
    pub distance: f32,
    /// What the weapon worked out about it while ranking it
    pub data: T,
}

/// Where the crosshair is, to rank targets by how far off it they are for their range
pub struct Crosshair<'a> {
    pub eye: Vec3,
    pub view: Vec3,
    aim: &'a AimbotConfig,
}

impl<'a> Crosshair<'a> {
    pub fn new(aim: &'a AimbotConfig, eye: Vec3, view: Vec3) -> Self {
        Crosshair { eye, view, aim }
    }

    /// How far off the crosshair `pos` is, as a share of how far it may be
    pub fn score(&self, pos: &Vec3) -> f32 {
        let fov = self.view.fov_to(&helpers::calculate_angle(&self.eye, pos));
        fov_score(self.aim, fov, self.eye.distance_to(pos))
    }

    /// Whether `pos` is inside the field of view for its range. By the real angle to it, `fov_to`
    /// squares the pitch and would leave out the feet of anyone close.
    pub fn contains(&self, pos: &Vec3) -> bool {
        let (forward, _, _) = self.view.angle_vectors();
        let direction = (*pos - self.eye).normalized();
        let angle = forward.dot(&direction).clamp(-1.0, 1.0).acos().to_degrees();
        angle <= fov_at(self.aim, self.eye.distance_to(pos))
    }
}

/// The middle of an entity's box
pub fn middle(entity: &Entity) -> Vec3 {
    entity.origin() + (entity.mins() + entity.maxs()) * 0.5
}

/// Category of player `index` in the player list
pub fn player_category(index: i32) -> usize {
    let info = Interfaces::engine_client().get_player_info(index);
    let guid = str::from_utf8(&info.guid)
        .unwrap_or("")
        .trim_end_matches('\0');
    player_db::get(guid).index() as usize
}

/// The enemies inside the field of view, ranked nearest the crosshair for their range with the
/// `prioritize` categories first and the ignored ones left out. `player` gives the point a player
/// is ranked by along with what to keep about them, none to pass them over. With `teammates` they
/// are ranked along with enemies, and with `buildings` enemy buildings are ranked by their middle.
pub fn rank<T>(
    localplayer: &Player,
    crosshair: &Crosshair,
    buildings: bool,
    teammates: bool,
    prioritize: &CategorySet,
    mut player: impl FnMut(i32, &Player) -> Option<(Vec3, T)>,
    mut building: impl FnMut(i32, &Entity) -> T,
) -> Vec<Selected<T>> {
    let aim = crosshair.aim;
    let mut ranked: Vec<(bool, f32, Selected<T>)> = Vec::new();

    let categories = aim.ignore.categories.any() || prioritize.any();
    for (i, p) in helpers::players(localplayer, &aim.ignore, teammates) {
        let category = if categories { player_category(i) } else { 0 };
        let priority = prioritize.contains(category);
        if !priority && aim.ignore.categories.contains(category) {
            continue;
        }
        let Some((point, data)) = player(i, &p) else {
            continue;
        };
        let score = crosshair.score(&point);
        if score <= 1.0 {
            let distance = crosshair.eye.distance_to(&point);
            let pick = Pick::Player(p);
            ranked.push((
                priority,
                score,
                Selected {
                    index: i,
                    pick,
                    distance,
                    data,
                },
            ));
        }
    }

    // The scan walks every entity, skip it unless buildings are wanted
    if buildings && aim.building_aim {
        for (i, entity) in helpers::enemy_buildings(localplayer) {
            let point = middle(&entity);
            let score = crosshair.score(&point);
            if score <= 1.0 {
                let distance = crosshair.eye.distance_to(&point);
                let data = building(i, &entity);
                let pick = Pick::Building(entity);
                ranked.push((
                    false,
                    score,
                    Selected {
                        index: i,
                        pick,
                        distance,
                        data,
                    },
                ));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    ranked.into_iter().map(|r| r.2).collect()
}

/// Whether `point` on the selected target can be seen from the eye
pub fn visible(
    localplayer: &Player,
    crosshair: &Crosshair,
    selected: &Selected<impl Sized>,
    point: &Vec3,
) -> bool {
    helpers::is_ent_visible(&crosshair.eye, point, selected.entity(), localplayer)
}

impl<T> Selected<T> {
    pub fn entity(&self) -> &Entity {
        match &self.pick {
            Pick::Player(player) => &player.ent,
            Pick::Building(entity) => entity,
        }
    }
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

/// Share of the weapon's hit chance that a projectile shot at a target `distance` away needs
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

/// Where the selected hitscan target can be shot at
struct HitscanPoints {
    headshot: bool,
    /// Each point with its backtrack record, none for where the target is now
    points: Vec<(Vec3, Option<f32>)>,
}

/// Hitscan targets, each ranked by its point nearest the crosshair
// TODO: Add sentry + other entity checks
fn rank_hitscan(
    localplayer: &Player,
    weapon: &Weapon,
    crosshair: &Crosshair,
    config: &Config,
) -> Vec<Selected<HitscanPoints>> {
    rank(
        localplayer,
        crosshair,
        true,
        false,
        &config.aimbot.prioritize,
        |i, player| {
            let headshot = player.health() > 50 && weapon.can_headshot();
            // With backtrack the server rewinds to whichever record we pick, so aim at those
            let points: Vec<(Vec3, Option<f32>)> = if config.backtrack.enabled {
                backtrack::aim_points(i, config)
                    .into_iter()
                    .map(|(sim_time, head, body)| {
                        (if headshot { head } else { body }, Some(sim_time))
                    })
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
            let nearest = points
                .iter()
                .map(|(pos, _)| (crosshair.score(pos), *pos))
                .min_by(|a, b| a.0.total_cmp(&b.0))?
                .1;
            Some((nearest, HitscanPoints { headshot, points }))
        },
        |_, entity| HitscanPoints {
            headshot: false,
            points: vec![(middle(entity), None)],
        },
    )
}

/// The point on `selected` nearest the crosshair that can be seen, none when none of its points
/// inside the field of view can be
fn hitscan_shot(
    localplayer: &Player,
    crosshair: &Crosshair,
    selected: &Selected<HitscanPoints>,
) -> Option<Shot> {
    let shoot_pos = crosshair.eye;
    let mut points: Vec<(f32, Vec3, Option<f32>)> = selected
        .data
        .points
        .iter()
        .map(|&(pos, sim_time)| (crosshair.score(&pos), pos, sim_time))
        .filter(|(score, _, _)| *score <= 1.0)
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.into_iter().find_map(|(_, pos, sim_time)| {
        let visible = match sim_time {
            Some(_) => world_visible(&shoot_pos, &pos),
            None => visible(localplayer, crosshair, selected, &pos),
        };
        visible.then(|| Shot {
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

    #[test]
    fn contains_points_inside_the_fov() {
        let aim = AimbotConfig {
            range_scale: false,
            ..aim()
        };
        let crosshair = Crosshair::new(&aim, Vec3::default(), Vec3::default());
        let at = |pitch: f32, yaw: f32| Vec3::new(pitch, yaw, 0.0).angle_vectors().0 * 500.0;
        assert!(crosshair.contains(&at(0.0, 29.0)));
        assert!(!crosshair.contains(&at(0.0, 31.0)));
        assert!(crosshair.contains(&at(29.0, 0.0)));
        assert!(!crosshair.contains(&at(31.0, 0.0)));
        assert!(!crosshair.contains(&at(0.0, 180.0)));
    }
}
