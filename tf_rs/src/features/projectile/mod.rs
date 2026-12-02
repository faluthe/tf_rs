//! Projectile aimbot.
//!
//! Targets are simulated forward tick by tick, and the first tick a projectile can reach them in
//! time is aimed at. Explosives that can't reach a target directly aim at a nearby surface the
//! blast would reach them from.

mod arcs;
mod hitchance;
mod points;
mod reach;
mod solver;
mod track;
mod tracking;
mod weapon;

use std::{cmp::Ordering, sync::atomic};

use crate::{
    config::Config,
    features::{
        aimbot,
        movesim::{MoveSim, Strafe},
        shot_feed, shot_log,
    },
    globals::{Globals, PredictionPaths, Target},
    helpers,
    interfaces::Interfaces,
    types::{Entity, Hull, Player, UserCmd, Vec3, Weapon, user_cmd::Buttons},
};
use hitchance::Spread;
use points::{SplashSpots, aim_points, floor_spot};
use reach::{Futures, Reach};
use solver::{Solution, Solve, Solver};
use tracking::{landings, track_in_flight};
use weapon::{ProjectileInfo, charge_time, weapon_info};

pub use reach::FUTURES;
pub use tracking::{forget_projectiles, our_projectiles};
pub use weapon::is_projectile_weapon;

const MAX_TARGETS: usize = 3;
/// Seconds of flight drawn along the view, enough to cross any map
const VIEW_PATH_TIME: f32 = 3.0;
/// Ticks per target splash is looked for, from the first one the projectile could make it by
const SPLASH_TICKS: i32 = 12;
/// Seconds of ticks in a row with every shot blocked before a target is given up on. Something
/// stays between us, and a shot that only clears it later would be a long one.
const BLOCKED_GIVE_UP: f32 = 0.3;
/// How much faster than they're going or could run a target is allowed to come at us, when
/// working out whether they could still come into reach
const CLOSING_SCALE: f32 = 1.25;
const CLOSING_EXTRA: f32 = 100.0;
/// Furthest an aim point can be from the middle of a target sideways, the box corner plus some
const AIM_REACH: f32 = 48.0;
/// How old a prediction a target's track record compares against, in seconds
const RECENT_HORIZON: f32 = 0.25;
/// Share of the blast radius that still throws a target hard enough to spoil the next prediction
const KNOCKBACK_REACH: f32 = 0.75;
/// Share of the blast radius that still does enough damage to count as a hit
const HIT_REACH: f32 = 0.6;
/// Half the width of a player's box, how far off a direct hit can land
const BODY_RADIUS: f32 = 24.0;
/// Ticks the target is simulated past the first shot that lands, and how many before it shots
/// at spots near them are looked for at, for ones landing a little later or sooner
const LATER_TICKS: i32 = 4;
const EARLIER_TICKS: i32 = 3;
/// How much likelier than the first shot one at a spot near the target has to be to take it
const BETTER_BY: f32 = 0.03;
/// Spots near the target tried at most
const COVER_TRIES: usize = 3;
/// How far the futures can be off where the target really gets to, and that more per second
const REACH_SLACK: f32 = 8.0;
const REACH_SLACK_RATE: f32 = 80.0;

/// Traces run by the current search, for the perf log
static TRACES: atomic::AtomicU32 = atomic::AtomicU32::new(0);

fn count_trace() {
    TRACES.fetch_add(1, atomic::Ordering::Relaxed);
}

struct Found {
    index: i32,
    building: bool,
    angles: Vec3,
    time: f32,
    fov: f32,
    /// Chance an explosive lands near enough to throw its target
    knockback: f32,
    paths: PredictionPaths,
    /// What the shot was worked out from, for the shot log
    shot: shot_log::Prediction,
}

/// A shot that lands where it was aimed
struct Shot {
    solution: Solution,
    path: Vec<Vec3>,
    /// From the view
    fov: f32,
    /// Where the projectile starts and how fast it's going
    launch: (Vec3, Vec3),
}

/// The shot that lands first at a target, before its chance is worked out
struct Hit {
    shot: Shot,
    point: Vec3,
    /// Ticks after it leaves that it lands
    ticks: i32,
    /// Aimed at a spot near the target rather than at them
    splash: bool,
    /// Explodes, so it blasts them from where it lands even if they aren't where predicted.
    /// Explosives aimed at the body that miss land on whatever is right behind, logged shots
    /// catch the target about as often as ones at the feet.
    surface: bool,
}

/// How looking for a spot near a target that covers more of where they could get went, for the
/// shot log. Later ones got further.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SpotResult {
    NotLooked,
    /// None was likelier enough than the first shot
    NoneLikelier,
    /// Likelier ones were, but the projectile couldn't land on them as the target got there
    NoneInTime,
    /// No floor to aim at under them, or the world was between it and the target
    NoFloor,
    /// The projectile couldn't get to the floor there
    NoShot,
    Taken,
}

/// Why a shot at a point was turned down
#[derive(Clone, Copy)]
pub enum Reject {
    Late,
    Bad,
    Blocked,
    /// The projectile flies past the target, or gets to it before the target does
    Miss,
}

/// The launcher put away to drop its charge, taken back out on the next command
static PUT_AWAY: atomic::AtomicI32 = atomic::AtomicI32::new(0);

/// Take back out the launcher put away last command, from CreateMove whatever's held
pub fn take_back_out(cmd: &mut UserCmd) {
    let index = PUT_AWAY.swap(0, atomic::Ordering::Relaxed);
    if index != 0 {
        cmd.weapon_select = index;
    }
}

/// Drop a charge without firing it by switching to another weapon for a command, putting the
/// launcher away clears its charge
fn drop_charge(localplayer: &Player, cmd: &mut UserCmd) {
    let held = localplayer.active_weapon_index();
    let Some(other) = localplayer
        .weapon_indexes()
        .into_iter()
        .find(|&i| i != held)
    else {
        return;
    };
    cmd.weapon_select = other;
    cmd.buttons &= !(Buttons::InAttack as i32);
    PUT_AWAY.store(held, atomic::Ordering::Relaxed);
}

pub fn run(localplayer: &Player, weapon: &Weapon, cmd: &mut UserCmd, config: &Config) {
    track_in_flight(localplayer);
    let aim = &config.aimbot;
    let Some(info) = weapon_info(localplayer, weapon) else {
        Globals::write().target = None;
        return;
    };

    const ATTACK: i32 = Buttons::InAttack as i32;
    let attacking = (cmd.buttons & ATTACK) != 0;
    let key = aim.key.use_key;
    let key_down = Globals::read().aimbot_key_down;
    let charging = info.charge && charge_time(weapon, localplayer.curtime()) > 0.0;
    let can_attack = localplayer.can_attack();
    // Shots fired by hand are taken whatever their chance, only the key holds out for a likely one
    let low = aim.hit_chance_key.use_key && Globals::read().hit_chance_low;
    let hit_chance = if low {
        aim.hit_chance_low
    } else {
        aim.hit_chance
    } as f32
        / 100.0;
    let min_chance = if key && key_down { hit_chance } else { 0.0 };

    // Charged weapons fire on release: with the key they charge while it's held and release on a
    // shot, otherwise the shot is aimed as the user releases. Others aim even while the weapon
    // isn't ready, since attack cuts a reload short and fires as soon as it can.
    let looking = if info.charge {
        if key && key_down {
            cmd.buttons |= ATTACK;
        }
        charging && aimbot::wants_aim(aim, key && key_down, !attacking)
    } else {
        aimbot::wants_aim(aim, key_down, attacking)
    };
    if !looking {
        Globals::write().target = None;
        // Still look for a shot to draw, without aiming or firing it. Only every few commands,
        // it's as costly as aiming and the drawn spot lasts until the next look.
        let last = LAST_PREVIEW.load(atomic::Ordering::Relaxed);
        let due = !(0..PREVIEW_EVERY).contains(&cmd.command_number.wrapping_sub(last));
        if aim.draw_prediction && aim.draw_aim_point && due {
            LAST_PREVIEW.store(cmd.command_number, atomic::Ordering::Relaxed);
            // Drawn as the key would take it
            let min_chance = if key { hit_chance } else { 0.0 };
            let (found, _) = timed_search(localplayer, cmd, config, info, min_chance);
            if let Some(found) = found {
                preview(&found.paths);
            }
        }
        return;
    }

    let logging = aim.log_prediction;
    let (found, diagnostics) = timed_search(localplayer, cmd, config, info, min_chance);
    Globals::write().target = found.as_ref().map(|f| Target {
        target_index: f.index,
        should_headshot: info.headshot && !f.building,
    });
    let Some(found) = found else {
        if logging {
            shot_log::no_shot(&diagnostics, can_attack);
        }
        // Hold fire until our last shot lands rather than waste one
        if !info.charge && diagnostics.iter().any(|d| d.waiting) {
            cmd.buttons &= !ATTACK;
        }
        // The key holds out for a shot, so rather than let a full charge fire by itself start
        // over. A couple of ticks early, it fires on the command that gets there.
        let tick = Interfaces::global_vars().interval_per_tick;
        if key
            && key_down
            && let Some(fires_at) = info.fires_at
            && charge_time(weapon, localplayer.curtime()) + 2.0 * tick >= fires_at
        {
            drop_charge(localplayer, cmd);
        }
        return;
    };

    if info.charge {
        cmd.buttons &= !ATTACK;
    } else if key {
        cmd.buttons |= ATTACK;
    }
    cmd.view_angles = found.angles;

    // Charged weapons fire on the command that lets go, others on any with attack held
    let fires = if info.charge {
        charging && (cmd.buttons & ATTACK) == 0
    } else {
        can_attack && (cmd.buttons & ATTACK) != 0
    };
    // Out of ammo the attack does nothing, and mid reload the first press only cuts it short
    let fires = fires && weapon.clip() != 0;
    let tick = Interfaces::global_vars().interval_per_tick;
    let s = &found.shot;
    if fires && info.splash && !info.charge {
        let land_time = s.start_time + (s.choke + s.latency_ticks + s.ticks) as f32 * tick;
        tracking::record(found.index, land_time, found.time, found.knockback);
    }
    // Only shots at players are followed
    if fires && !found.building {
        shot_feed::shot(localplayer, &found.shot, &found.paths.projectile);
    }
    if logging && fires && !found.building {
        shot_log::shot(
            localplayer,
            &found.shot,
            &found.paths.projectile,
            found.time,
            found.fov,
        );
    }

    if aim.draw_prediction && aim.draw_aim_point {
        preview(&found.paths);
    }
    // Only what's fired gets its paths drawn, a line for a shot that never left looks like a miss
    if aim.draw_prediction && fires {
        let now = Interfaces::global_vars().realtime;
        let mut paths = found.paths;
        paths.until = now + found.time + helpers::round_trip();
        Globals::write().prediction = Some(paths);
    }
}

/// `find_target`, timed for the perf log while logging
fn timed_search(
    localplayer: &Player,
    cmd: &UserCmd,
    config: &Config,
    info: ProjectileInfo,
    min_chance: f32,
) -> (Option<Found>, Vec<shot_log::TargetDiagnostics>) {
    if !config.aimbot.log_prediction {
        return find_target(localplayer, cmd, config, info, min_chance);
    }
    TRACES.store(0, atomic::Ordering::Relaxed);
    let started = std::time::Instant::now();
    let result = find_target(localplayer, cmd, config, info, min_chance);
    shot_log::search_time(
        started.elapsed().as_secs_f32() * 1000.0,
        TRACES.load(atomic::Ordering::Relaxed),
    );
    result
}

/// Seconds a shot that isn't fired stays drawn, long enough to bridge the ticks between searches
const PREVIEW_TIME: f32 = 0.1;
/// Commands between searches for a shot that's only drawn, well within `PREVIEW_TIME`
const PREVIEW_EVERY: i32 = 3;
/// Command number of the last search for a drawn shot
static LAST_PREVIEW: atomic::AtomicI32 = atomic::AtomicI32::new(i32::MIN);

/// Mark where the shot in `paths` would land, without firing it
fn preview(paths: &PredictionPaths) {
    if let Some(end) = paths.projectile.last() {
        let until = Interfaces::global_vars().realtime + PREVIEW_TIME;
        Globals::write().aim_preview = Some((*end, until));
    }
}

/// Where a projectile fired from the held weapon along the view would go, until it hits something.
/// Taken from the frame's camera rather than the last command, so it follows the view smoothly.
pub fn view_path(localplayer: &Player) -> Option<Vec<Vec3>> {
    let weapon = localplayer.active_weapon()?;
    if !is_projectile_weapon(&weapon) {
        return None;
    }
    let info = weapon_info(localplayer, &weapon)?;
    let (camera, angles) = helpers::view::camera()?;
    // The camera is the eye in firstperson and moves with it between ticks, unlike our origin
    let eye = localplayer.eye_pos();
    let eye = if camera.distance_to(&eye) < 16.0 {
        camera
    } else {
        eye
    };
    let solver = Solver::for_path(localplayer, eye, info);
    let mut path = solver.path(&angles, info.lifetime.min(VIEW_PATH_TIME))?;
    solver.cut(&mut path);
    Some(path)
}

fn find_target(
    localplayer: &Player,
    cmd: &UserCmd,
    config: &Config,
    info: ProjectileInfo,
    min_chance: f32,
) -> (Option<Found>, Vec<shot_log::TargetDiagnostics>) {
    let aim = &config.aimbot;
    let tick = Interfaces::global_vars().interval_per_tick;
    let eye = localplayer.eye_pos();
    let max_ticks = ((aim.max_sim_time as f32 / 1000.0).min(info.lifetime) / tick) as i32;
    let solver = Solver::new(localplayer, eye, info, max_ticks as f32 * tick);

    // Closest to the crosshair first, simulating everyone would be too slow
    let mut targets: Vec<(f32, Player)> = helpers::enemies(localplayer, aim.ignore_invis)
        .map(|(_, p)| {
            let center = p.origin() + Vec3::new(0.0, 0.0, p.maxs().z / 2.0);
            (
                cmd.view_angles
                    .fov_to(&helpers::calculate_angle(&eye, &center)),
                p,
            )
        })
        .filter(|(fov, _)| *fov <= aim.fov as f32)
        .collect();
    targets.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    targets.truncate(MAX_TARGETS);

    let landings = if aim.wait_for_shot {
        landings()
    } else {
        Vec::new()
    };
    let search = Search {
        cmd,
        strafe: Strafe::from(aim),
        tick,
        // The server fires on this command at our tick base, this far past the newest tick we've
        // been sent. Targets' simulation times can't be used, each runs ahead by its own amount.
        latency_ticks: (localplayer.tick_base() - Interfaces::global_vars().tickcount).max(0),
        max_ticks,
        use_splash: aim.splash && info.splash_radius > 0.0,
        splash_slack: info.splash_radius / solver.speed,
        min_chance,
        weigh: aim.log_prediction || aim.shot_notifications,
        solver,
    };

    let mut best: Option<Found> = None;
    let mut diagnostics = Vec::new();
    for (center_fov, target) in targets {
        let mut diag = shot_log::TargetDiagnostics {
            index: target.index(),
            fov: center_fov,
            distance: target.origin().distance_to(&eye),
            on_ground: target.is_on_ground(),
            block_kind: -1,
            ..Default::default()
        };
        let wait_for = landings
            .iter()
            .filter(|(t, _)| *t == target.index())
            .map(|(_, land_time)| *land_time)
            .min_by(f32::total_cmp);
        if let Some(found) = search.target(&target, wait_for, &mut diag) {
            diagnostics.push(diag);
            // Nearest the crosshair goes first, the rest aren't worth simulating
            best = Some(found);
            break;
        }
        diagnostics.push(diag);
    }

    // The scan walks every entity, skip it unless buildings are wanted
    let buildings = aim
        .building_aim
        .then(|| helpers::enemy_buildings(localplayer))
        .into_iter()
        .flatten();
    for (index, building) in buildings {
        let center = building.origin() + (building.mins() + building.maxs()) * 0.5;
        let center_fov = cmd
            .view_angles
            .fov_to(&helpers::calculate_angle(&eye, &center));
        // Further out than the player shot, it can't be nearer the crosshair
        if center_fov > aim.fov as f32 || best.as_ref().is_some_and(|b| center_fov > b.fov) {
            continue;
        }
        let mut diag = shot_log::TargetDiagnostics {
            index,
            fov: center_fov,
            distance: center.distance_to(&eye),
            on_ground: true,
            block_kind: -1,
            ..Default::default()
        };
        let wait_for = landings
            .iter()
            .filter(|(t, _)| *t == index)
            .map(|(_, land_time)| *land_time)
            .min_by(f32::total_cmp);
        if let Some(found) = search.building(&building, index, wait_for, &mut diag)
            && best.as_ref().is_none_or(|b| found.fov < b.fov)
        {
            best = Some(found);
        }
        diagnostics.push(diag);
    }
    (best, diagnostics)
}

/// What the search of each target shares
struct Search<'a> {
    solver: Solver<'a>,
    cmd: &'a UserCmd,
    strafe: Strafe,
    tick: f32,
    /// Ticks targets move before the server fires the projectile
    latency_ticks: i32,
    max_ticks: i32,
    use_splash: bool,
    /// How much sooner than the target a shot at a spot near them can land
    splash_slack: f32,
    /// Least chance a shot must have to land near enough to the target
    min_chance: f32,
    /// Shots' chances get logged or shown, so work them out even when nothing needs them
    weigh: bool,
}

impl Search<'_> {
    /// A shot at the first tick `target` can be hit on, with why other shots were turned down
    /// in `diag`. Shots landing at or after `wait_for` aren't taken.
    fn target(
        &self,
        target: &Player,
        wait_for: Option<f32>,
        diag: &mut shot_log::TargetDiagnostics,
    ) -> Option<Found> {
        let (info, eye, tick) = (&self.solver.info, self.solver.eye, self.tick);
        // Where the head is from their origin, read before the sim moves them
        let head = info
            .headshot
            .then(|| target.head_center())
            .flatten()
            .map(|head| head - target.origin());
        let start_time = target.simulation_time();
        let speed = target.velocity().length_2d();
        let recent = track::recent_error(
            target.index(),
            start_time,
            &target.network_origin(),
            RECENT_HORIZON,
        );
        let Some(mut sim) = MoveSim::new(target, None, self.strafe) else {
            diag.no_sim = true;
            return None;
        };
        let choke = sim.choke();
        // Targets keep moving until the projectile leaves, the sim has already caught up to now
        let latency_ticks = self.latency_ticks;
        for _ in 0..latency_ticks {
            sim.run_tick();
        }

        let direct_tolerance = info.hull.max(4.0) + 8.0;
        let splash_tolerance = info.hull.max(4.0) + 12.0;
        let mut splash_ticks = 0;
        let mut spots = SplashSpots::default();
        let give_up_ticks = (BLOCKED_GIVE_UP / tick).ceil() as i32;
        let mut blocked_ticks = 0;
        // Where the server will have them and whether they're on the ground, each tick from the
        // shot leaving
        let mut mains: Vec<(Vec3, bool)> = Vec::new();
        let mut search = || {
            for ticks in 1..=self.max_ticks {
                let land_time = start_time + (choke + latency_ticks + ticks) as f32 * tick;
                if wait_for.is_some_and(|w| land_time >= w) {
                    diag.waiting = true;
                    return None;
                }
                sim.run_tick();
                let origin = sim.predicted_origin();
                let on_ground = sim.on_ground();
                mains.push((origin, on_ground));
                let target_box = Hull {
                    origin,
                    mins: target.mins(),
                    maxs: target.maxs(),
                };
                let before = *diag;
                let mut hit = aim_points(target, info, on_ground, head)
                    .enumerate()
                    .find_map(|(n, offset)| {
                        let extra = if n == 0 && info.splash { 8.0 } else { 0.0 };
                        let point = origin + offset;
                        self.attempt(
                            target,
                            &point,
                            ticks,
                            direct_tolerance + extra,
                            Some(&target_box),
                            diag,
                        )
                        .map(|shot| Hit {
                            shot,
                            point,
                            ticks,
                            splash: false,
                            surface: info.splash,
                        })
                    });

                // Splash spots are at most the blast radius closer, so only look once the projectile
                // could nearly reach the target
                if hit.is_none() && self.use_splash && splash_ticks < SPLASH_TICKS {
                    let center = origin + Vec3::new(0.0, 0.0, target.maxs().z / 2.0);
                    let in_window = self
                        .solver
                        .trajectory(&eye, &center)
                        .is_some_and(|(_, time)| time - self.splash_slack <= ticks as f32 * tick);
                    if in_window {
                        splash_ticks += 1;
                        hit = spots
                            .near(
                                self.solver.localplayer,
                                origin,
                                sim.velocity().length() * tick,
                                target,
                                info,
                                &eye,
                            )
                            .iter()
                            .find_map(|point| {
                                self.attempt(target, point, ticks, splash_tolerance, None, diag)
                                    .map(|shot| Hit {
                                        shot,
                                        point: *point,
                                        ticks,
                                        splash: true,
                                        surface: true,
                                    })
                            });
                    }
                }

                if hit.is_some() {
                    return hit;
                }
                // Every shot this tick ran into something, and nothing was late or wide
                let blocked = diag.blocked > before.blocked
                    && diag.late == before.late
                    && diag.bad == before.bad
                    && diag.miss == before.miss;
                blocked_ticks = if blocked { blocked_ticks + 1 } else { 0 };
                if blocked_ticks >= give_up_ticks {
                    diag.gave_up = 1;
                    return None;
                }
                if self.out_of_reach(&origin, &sim.velocity(), target.max_speed(), ticks) {
                    diag.gave_up = 2;
                    return None;
                }
            }
            None
        };
        let hit = search();
        // A little further, for shots at spots near them that land later
        if let Some(hit) = &hit {
            for _ in 0..LATER_TICKS.min(self.max_ticks - hit.ticks) {
                sim.run_tick();
                mains.push((sim.predicted_origin(), sim.on_ground()));
            }
        }
        let mut positions = sim.path.clone();
        positions.push(sim.origin());
        track::remember(target.index(), start_time, positions.clone());
        let average_yaw = sim.average_yaw();
        let records = sim.records();
        // Only one sim at a time, the futures need their own
        drop(sim);
        let mut hit = hit?;

        // Ticks the sim ran before the shot leaves
        let lead = choke + latency_ticks;
        let weigh = info.splash || self.min_chance > 0.0 || self.weigh;
        let futures = weigh
            .then(|| Futures::simulate(target, latency_ticks, mains.len()))
            .filter(|f| !f.is_empty());
        let reach_at = |ticks: i32| {
            let (predicted, _) = mains[(ticks - 1) as usize];
            let ahead = (lead + ticks) as f32 * tick;
            futures.as_ref().map_or_else(Reach::unbounded, |f| {
                Reach::new(
                    &predicted,
                    f.at(ticks),
                    REACH_SLACK + REACH_SLACK_RATE * ahead,
                )
            })
        };
        let spread_at = |ticks: i32| {
            let ahead = (lead + ticks) as f32 * tick;
            let reach = reach_at(ticks);
            let inputs = hitchance::Inputs {
                ahead,
                track: recent,
                turning: average_yaw != 0.0,
                speed,
            };
            Spread::new(&inputs, &reach)
        };
        // Where around their origin a shot at `point` lands near enough to, and how near
        let height = target.maxs().z - target.mins().z;
        let cover = |point: &Vec3, ticks: i32, surface: bool, reach: f32| {
            let (predicted, _) = mains[(ticks - 1) as usize];
            let center = (*point - predicted).to_2d();
            if !surface {
                return (center, BODY_RADIUS + info.hull);
            }
            // Blasts reach from the nearer of the origin and the middle
            let dz = (point.z - predicted.z)
                .abs()
                .min((point.z - predicted.z - height / 2.0).abs());
            (center, (reach * reach - dz * dz).max(0.0).sqrt())
        };
        let hit_reach = info.splash_radius * HIT_REACH;
        let chance_of = |spread: &Spread, hit: &Hit, reach: f32| {
            let (center, radius) = cover(&hit.point, hit.ticks, hit.surface, reach);
            spread.within(&center, radius)
        };
        let mut chance = if weigh {
            chance_of(&spread_at(hit.ticks), &hit, hit_reach)
        } else {
            1.0
        };
        let first_chance = chance;

        // Explosives can land beside where they're predicted, nearer the middle of where they
        // could get to, and still catch them whichever way they go
        let mut spot_result = SpotResult::NotLooked;
        if weigh && self.use_splash && info.splash && !info.charge {
            spot_result = SpotResult::NoneLikelier;
            // Landing about when they get there, not long before
            let arrives = |time: f32| (time / tick) as i32 + 1;
            let in_time = |point: &Vec3, ticks: i32| {
                self.solver
                    .trajectory(&eye, point)
                    .is_some_and(|(_, time)| {
                        let at = arrives(time - self.solver.offset_time);
                        at <= ticks && at >= ticks - 1
                    })
            };
            let first = (hit.ticks - EARLIER_TICKS).max(1);
            let mut tries: Vec<(f32, i32, Vec3)> = Vec::new();
            for ticks in first..=mains.len() as i32 {
                let (predicted, on_ground) = mains[(ticks - 1) as usize];
                if !on_ground {
                    continue;
                }
                let spread = spread_at(ticks);
                let mean = spread.mean();
                for share in [0.25, 0.5, 0.75, 1.0] {
                    let spot = mean * share;
                    let likely = spread.within(&spot, hit_reach);
                    if likely <= chance + BETTER_BY {
                        continue;
                    }
                    // Earlier ticks always look likelier, they're only worth trying if the
                    // projectile gets there by then. Checked here, before the best are picked.
                    spot_result = SpotResult::NoneInTime;
                    if in_time(&(predicted + spot), ticks) {
                        tries.push((likely, ticks, predicted + spot));
                    }
                }
            }
            tries.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut scratch = shot_log::TargetDiagnostics::default();
            for (_, ticks, spot) in tries.into_iter().take(COVER_TRIES) {
                let (predicted, _) = mains[(ticks - 1) as usize];
                let localplayer = self.solver.localplayer;
                let Some(point) = floor_spot(localplayer, spot, &predicted, target, info, &eye)
                else {
                    spot_result = spot_result.max(SpotResult::NoFloor);
                    continue;
                };
                if !in_time(&point, ticks) {
                    continue;
                }
                let Some(shot) =
                    self.attempt(target, &point, ticks, splash_tolerance, None, &mut scratch)
                else {
                    spot_result = spot_result.max(SpotResult::NoShot);
                    continue;
                };
                if arrives(shot.solution.time) < ticks - 1 {
                    spot_result = spot_result.max(SpotResult::NoShot);
                    continue;
                }
                let candidate = Hit {
                    shot,
                    point,
                    ticks,
                    splash: true,
                    surface: true,
                };
                let likely = chance_of(&spread_at(ticks), &candidate, hit_reach);
                if likely > chance + BETTER_BY {
                    (hit, chance) = (candidate, likely);
                    spot_result = SpotResult::Taken;
                    break;
                }
            }
        }
        if chance < self.min_chance {
            diag.gave_up = 3;
            return None;
        }
        let knockback = if weigh && info.splash {
            chance_of(
                &spread_at(hit.ticks),
                &hit,
                info.splash_radius * KNOCKBACK_REACH,
            )
        } else {
            chance
        };

        let ticks = hit.ticks;
        let (origin, on_ground) = mains[(ticks - 1) as usize];
        let at = (lead + ticks) as usize;
        let land = start_time + (lead + ticks) as f32 * tick;
        let jump = track::jump(target.index(), start_time, land, &positions[at]);
        let reach = reach_at(ticks)
            .outline
            .iter()
            .map(|p| origin + *p)
            .collect();
        let blast = hit.surface.then_some((hit.point, hit_reach));
        let mut ends = [Vec3::default(); FUTURES];
        let mut futures_len = 0;
        for (end, at) in ends
            .iter_mut()
            .zip(futures.iter().flat_map(|f| f.at(ticks)))
        {
            *end = (at - origin).to_2d();
            futures_len += 1;
        }
        Some(Found {
            index: target.index(),
            building: false,
            angles: hit.shot.solution.angles,
            time: hit.shot.solution.time,
            fov: hit.shot.fov,
            knockback,
            paths: PredictionPaths {
                player: positions[..=at].to_vec(),
                projectile: hit.shot.path,
                reach,
                blast,
                until: 0.0,
            },
            shot: shot_log::Prediction {
                target: target.index(),
                start_time,
                choke,
                latency_ticks,
                ticks,
                origin,
                point: hit.point,
                splash: hit.splash,
                target_on_ground: on_ground,
                launch: hit.shot.launch,
                gravity: info.gravity,
                drag: info.drag,
                records,
                average_yaw,
                target_speed: speed,
                recent_err: recent.map_or(-1.0, |r| r.0),
                recent_age: recent.map_or(-1.0, |r| r.1),
                jump: jump.unwrap_or(-1.0),
                chance,
                first_chance,
                futures: ends,
                futures_len,
                spot_result: spot_result as u8,
            },
        })
    }

    /// Whether a target at `origin` after `ticks`, going at `velocity`, couldn't come into reach
    /// by the last tick even running straight at us. Only for projectiles that fly straight at a
    /// steady speed, where the flight time can't be shorter than the distance over the speed.
    fn out_of_reach(&self, origin: &Vec3, velocity: &Vec3, max_speed: f32, ticks: i32) -> bool {
        let solver = &self.solver;
        if solver.info.gravity != 0.0 || solver.info.drag != 0.0 {
            return false;
        }
        let remaining = (self.max_ticks - ticks) as f32 * self.tick;
        let closing = velocity.length_2d().max(max_speed) * CLOSING_SCALE + CLOSING_EXTRA;
        // Height is left out, only ever making the distance shorter
        let distance = (*origin - solver.eye).length_2d() - closing * remaining - AIM_REACH;
        let slack = if self.use_splash {
            self.splash_slack
        } else {
            0.0
        };
        let soonest = distance / solver.speed - solver.offset_time - slack;
        soonest > self.max_ticks as f32 * self.tick
    }

    /// A shot at `building`, which stays where it is. Shots landing at or after `wait_for`
    /// aren't taken.
    fn building(
        &self,
        building: &Entity,
        index: i32,
        wait_for: Option<f32>,
        diag: &mut shot_log::TargetDiagnostics,
    ) -> Option<Found> {
        let (info, tick) = (&self.solver.info, self.tick);
        let (origin, mins, maxs) = (building.origin(), building.mins(), building.maxs());
        let target_box = Hull { origin, mins, maxs };
        let middle = origin + (mins + maxs) * 0.5;
        let base = Vec3::new(middle.x, middle.y, origin.z + mins.z + 5.0);
        // Explosives at its base blast it as well, and the floor is harder to miss
        let points = if info.splash {
            [base, middle]
        } else {
            [middle, base]
        };
        // Nothing to simulate, the newest tick is where it is
        let start_time = Interfaces::global_vars().tickcount as f32 * tick;
        let latency_ticks = self.latency_ticks;
        let tolerance = info.hull.max(4.0) + 8.0;

        let direct = points.iter().find_map(|point| {
            // It doesn't move, so the shot lands whenever the projectile gets there
            let ticks = match self.solver.solve(point, self.max_ticks) {
                Solve::Good(solution) => (solution.time / tick) as i32 + 1,
                Solve::Late => {
                    diag.count(Reject::Late);
                    return None;
                }
                Solve::Bad | Solve::Blocked => {
                    diag.count(Reject::Bad);
                    return None;
                }
            };
            self.attempt(building, point, ticks, tolerance, Some(&target_box), diag)
                .map(|hit| (hit, *point, ticks, false))
        });
        let hit = direct.or_else(|| {
            if !self.use_splash {
                return None;
            }
            let eye = self.solver.eye;
            let localplayer = self.solver.localplayer;
            SplashSpots::default()
                .near(localplayer, origin, 0.0, building, info, &eye)
                .iter()
                .find_map(|point| {
                    let Solve::Good(solution) = self.solver.solve(point, self.max_ticks) else {
                        return None;
                    };
                    let ticks = (solution.time / tick) as i32 + 1;
                    self.attempt(building, point, ticks, tolerance + 4.0, None, diag)
                        .map(|hit| (hit, *point, ticks, true))
                })
        });
        let (shot, point, ticks, splash) = hit?;

        let land_time = start_time + (latency_ticks + ticks) as f32 * tick;
        if wait_for.is_some_and(|w| land_time >= w) {
            diag.waiting = true;
            return None;
        }
        Some(Found {
            index,
            building: true,
            angles: shot.solution.angles,
            time: shot.solution.time,
            fov: shot.fov,
            knockback: 1.0,
            paths: PredictionPaths {
                player: Vec::new(),
                projectile: shot.path,
                reach: Vec::new(),
                blast: None,
                until: 0.0,
            },
            shot: shot_log::Prediction {
                target: index,
                start_time,
                choke: 0,
                latency_ticks,
                ticks,
                origin,
                point,
                splash,
                target_on_ground: true,
                launch: shot.launch,
                gravity: info.gravity,
                drag: info.drag,
                // Buildings don't move
                records: 0,
                average_yaw: 0.0,
                target_speed: 0.0,
                recent_err: -1.0,
                recent_age: -1.0,
                jump: -1.0,
                chance: 1.0,
                ..Default::default()
            },
        })
    }

    /// An unobstructed shot landing on `point` within `ticks`, counting why not in `diag`. With
    /// `predicted` it has to hit that box, otherwise only reach the surface at `point`.
    fn attempt(
        &self,
        target: &Entity,
        point: &Vec3,
        ticks: i32,
        tolerance: f32,
        predicted: Option<&Hull>,
        diag: &mut shot_log::TargetDiagnostics,
    ) -> Option<Shot> {
        let solver = &self.solver;
        // Straight flights the world surely blocks are turned down before working out which way
        // the projectile heads, the costliest part
        let clear = |from: &Vec3| !solver.line_blocked(from, point, target, predicted, tolerance);
        let mut solved = solver.solve_from(point, ticks, clear);
        let mut launch = None;
        if let Solve::Good(solution) = &solved {
            launch = solver.launch(&solution.angles);
            // Solved for a crosshair distance the launch's own trace says is wrong, again with it
            if solver.stale(solution) {
                solved = solver.solve_from(point, ticks, clear);
                launch = match &solved {
                    Solve::Good(solution) => solver.launch(&solution.angles),
                    _ => None,
                };
            }
        }
        let reject = match solved {
            Solve::Good(solution) => {
                let fov = self.cmd.view_angles.fov_to(&solution.angles);
                let tick = Interfaces::global_vars().interval_per_tick;
                let shot = launch.ok_or(Reject::Bad).and_then(|launch| {
                    let path = match predicted {
                        Some(predicted) => {
                            let mut path = solver.path_from(launch, ticks as f32 * tick);
                            solver
                                .hits(&mut path, target, predicted, point, tolerance, ticks)
                                .map(|()| path)
                        }
                        None => {
                            let path = solver.path_from(launch, solution.time);
                            if solver.clear(&path, target, point, tolerance) {
                                Ok(path)
                            } else {
                                Err(Reject::Blocked)
                            }
                        }
                    }?;
                    Ok(Shot {
                        solution,
                        path,
                        fov,
                        launch,
                    })
                });
                match shot {
                    Ok(shot) => return Some(shot),
                    Err(reject) => reject,
                }
            }
            Solve::Late => Reject::Late,
            Solve::Bad => Reject::Bad,
            Solve::Blocked => Reject::Blocked,
        };
        if let (Reject::Blocked, Some(b)) = (reject, solver.last_block.take()) {
            diag.block_kind = b.kind as i8;
            diag.block_along = b.along;
            diag.block_gap = b.gap;
        }
        diag.count(reject);
        None
    }
}
