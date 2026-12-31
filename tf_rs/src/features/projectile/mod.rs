//! Projectile aimbot.
//!
//! Targets are simulated forward tick by tick, and the first tick a projectile can reach them in
//! time is aimed at. Explosives that can't reach a target directly aim at a nearby surface the
//! blast would reach them from.

mod arcs;
mod calibrate;
mod physics;
mod points;
mod solver;
mod tracking;
mod weapon;

use std::sync::{Mutex, atomic};

use crate::{
    config::Config,
    features::{
        aimbot::{self, Pick, Selected},
        binds::Bind,
        movesim::{MoveSim, Strafe},
        shot_feed,
    },
    globals::{Globals, PredictionPaths, Target},
    helpers,
    interfaces::Interfaces,
    types::{Entity, Hull, Player, UserCmd, Vec3, Weapon, user_cmd::Buttons},
};
use points::{SplashSpots, aim_points};
use solver::{EARLY_TICKS, Solution, Solve, Solver};
use tracking::{landings, track_in_flight};
use weapon::{ProjectileInfo, charge_time, weapon_info};

pub use calibrate::observe as observe_targets;
pub use tracking::{forget_projectiles, our_projectiles};
pub use weapon::{ProjectileWeapon, is_projectile_weapon};

/// Speeds the held weapon's projectile leaves with, along the view and up from it
pub fn launch_speeds(localplayer: &Player, weapon: &Weapon) -> Option<(f32, f32)> {
    weapon_info(localplayer, weapon).map(|info| (info.speed, info.up_speed))
}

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
/// Share of the blast radius that still does enough damage to count as a hit
const HIT_REACH: f32 = 0.6;
/// Half the width of a player's box, how far off a direct hit can land
const BODY_RADIUS: f32 = 24.0;
/// Seconds from a target's last update to a shot landing past which predictions stop landing,
/// the shot's chance scaled down to `LONG_FLIGHT_SCALE` by `LONG_FLIGHT_END`
const LONG_FLIGHT: f32 = 0.85;
const LONG_FLIGHT_END: f32 = 1.1;
const LONG_FLIGHT_SCALE: f32 = 0.2;

/// How much of its chance a shot landing `flight` seconds after the target's last update keeps
fn flight_scale(flight: f32) -> f32 {
    let t = ((flight - LONG_FLIGHT) / (LONG_FLIGHT_END - LONG_FLIGHT)).clamp(0.0, 1.0);
    1.0 - (1.0 - LONG_FLIGHT_SCALE) * t
}

struct Found {
    index: i32,
    angles: Vec3,
    /// Seconds after it leaves that it lands, or goes off when waiting for it to arm
    time: f32,
    /// Chance an explosive lands near enough to throw its target
    knockback: f32,
    paths: PredictionPaths,
    /// Server time the shot lands at, on the target's clock
    land_time: f32,
    /// What a shot at a player was worked out from, to follow it once fired
    shot: Option<shot_feed::Prediction>,
}

/// A shot that lands where it was aimed
struct Shot {
    solution: Solution,
    path: Vec<Vec3>,
}

/// The shot that lands first at a target, before its chance is worked out
struct Hit {
    shot: Shot,
    point: Vec3,
    /// Ticks after it leaves that it lands, or goes off when waiting for it to arm
    ticks: i32,
    /// Explodes, so it blasts them from where it lands even if they aren't where predicted.
    /// Explosives aimed at the body that miss land on whatever is right behind, logged shots
    /// catch the target about as often as ones at the feet.
    surface: bool,
}

/// The shot found at a target, and whether it was passed over to wait for one of our shots
/// already on its way
type Searched = (Option<Found>, bool);

/// Why a shot at a point was turned down
#[derive(Clone, Copy)]
pub enum Reject {
    Late,
    Bad,
    Blocked,
    /// The projectile flies past the target, or gets to it before the target does
    Miss,
    /// The point is outside the field of view
    Outside,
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

const ATTACK: i32 = Buttons::InAttack as i32;

pub fn run(localplayer: &Player, weapon: &Weapon, cmd: &mut UserCmd, config: &Config) {
    track_in_flight(localplayer);
    let Some(info) = weapon_info(localplayer, weapon) else {
        aimbot::publish(None);
        return;
    };
    let charging = info.charge && charge_time(weapon, localplayer.curtime()) > 0.0;
    let can_attack = localplayer.can_attack();
    let drawn = aim_and_fire(localplayer, weapon, cmd, config, info, charging, can_attack);
    // Any other shot, one fired by hand included, takes the last one's paths away
    if !drawn && fires(&info, weapon, charging, can_attack, cmd.buttons) {
        Globals::write().prediction = None;
    }
}

/// Whether the command fires the held weapon with `buttons` held
fn fires(
    info: &ProjectileInfo,
    weapon: &Weapon,
    charging: bool,
    can_attack: bool,
    buttons: i32,
) -> bool {
    // Charged weapons fire on the command that lets go, others on any with attack held
    let fires = if info.charge {
        charging && (buttons & ATTACK) == 0
    } else {
        can_attack && (buttons & ATTACK) != 0
    };
    // Out of ammo the attack does nothing, and mid reload the first press only cuts it short
    fires && weapon.clip() != 0
}

/// Aim and fire at the best target, true when the shot fired had its paths stored for drawing
fn aim_and_fire(
    localplayer: &Player,
    weapon: &Weapon,
    cmd: &mut UserCmd,
    config: &Config,
    info: ProjectileInfo,
    charging: bool,
    can_attack: bool,
) -> bool {
    let aim = &config.aimbot;
    let settings = info.weapon.settings(&aim.weapons);
    let attacking = (cmd.buttons & ATTACK) != 0;
    let key = aim.key.use_key;
    let key_down = Bind::Aim.active();
    // Shots fired by hand are taken whatever their chance, only the key holds out for a likely one
    let hit_chance = settings.hit_chance as f32 / 100.0;
    let min_chance = if key && key_down { hit_chance } else { 0.0 };

    // Charged weapons fire on release: with the key they charge while it's held and release on a
    // shot, otherwise the shot is aimed as the user releases. Told not to charge, the key looks
    // for a shot first and only then starts one. Others aim even while the weapon isn't ready,
    // since attack cuts a reload short and fires as soon as it can.
    let looking = if info.charge {
        let held = key && key_down;
        let charge = settings.charge && Bind::Charge.allows(config);
        if held && (charge || charging) {
            cmd.buttons |= ATTACK;
        }
        (charging || (held && !charge)) && aimbot::wants_aim(aim, held, !attacking)
    } else {
        aimbot::wants_aim(aim, key_down, attacking)
    };
    // Searches only for drawing, without aiming or firing, run every few commands: they're as
    // costly as aiming and what they draw lasts until the next one
    let last = LAST_PREVIEW.load(atomic::Ordering::Relaxed);
    let due = !(0..PREVIEW_EVERY).contains(&cmd.command_number.wrapping_sub(last));
    if !looking && due {
        LAST_PREVIEW.store(cmd.command_number, atomic::Ordering::Relaxed);
    }
    // Drawn as the key would take it
    let min_chance = if looking {
        min_chance
    } else if key {
        hit_chance
    } else {
        0.0
    };

    // The best target that can be seen or that a shot was found at, marked whether or not we're
    // shooting this tick. Only it is shot at.
    // Healing weapons go for hurt teammates too, with their own priorities
    let crosshair = aimbot::Crosshair::new(aim, localplayer.eye_pos(), cmd.view_angles);
    let heals = info.weapon.heals();
    let prioritize = if heals {
        &settings.prioritize
    } else {
        &aim.prioritize
    };
    let team = localplayer.team();
    let ranked = aimbot::rank(
        localplayer,
        &crosshair,
        true,
        heals,
        prioritize,
        |_, p| {
            let hurt = p.team() != team || p.health() < p.max_health();
            hurt.then(|| (body_center(p), ()))
        },
        |_, _| (),
    );
    let wait = settings.wait_for_shot;
    let search = |selected: &Selected<()>| {
        find_shot(
            localplayer,
            config,
            info,
            &crosshair,
            selected,
            min_chance,
            wait,
        )
    };
    let mut hidden_searches = HIDDEN_SEARCHES;
    let mut chosen: Option<(Selected<()>, Option<Searched>)> = None;
    for selected in ranked {
        if seen(localplayer, &crosshair, &selected, info.headshot) {
            chosen = Some((selected, None));
            break;
        }
        // Behind something, only taken with a shot around it or one of ours already on its way
        if looking || due {
            if hidden_searches == 0 {
                continue;
            }
            hidden_searches -= 1;
            let result = search(&selected);
            if result.0.is_some() || result.1 {
                remember_hidden(selected.index);
                chosen = Some((selected, Some(result)));
                break;
            }
        } else if remembered_hidden(selected.index) {
            chosen = Some((selected, Some((None, false))));
            break;
        }
    }
    aimbot::publish(chosen.as_ref().map(|(s, _)| Target {
        target_index: s.index,
        should_headshot: info.headshot && matches!(s.pick, Pick::Player(_)),
    }));
    // The key holds out for a shot, so rather than let a full charge fire by itself start over,
    // target or not. A couple of ticks early, it fires on the command that gets there.
    let drop_if_full = |cmd: &mut UserCmd| {
        let tick = Interfaces::global_vars().interval_per_tick;
        if key
            && key_down
            && let Some(fires_at) = info.fires_at
            && charge_time(weapon, localplayer.curtime()) + 2.0 * tick >= fires_at
        {
            drop_charge(localplayer, cmd);
        }
    };
    let Some((selected, searched)) = chosen else {
        drop_if_full(cmd);
        return false;
    };

    if !looking {
        if aim.draw_prediction && aim.draw_aim_point && due {
            let (found, _) = searched.unwrap_or_else(|| search(&selected));
            if let Some(found) = found {
                preview(&found.paths);
            }
        }
        return false;
    }

    let (found, waiting) = searched.unwrap_or_else(|| search(&selected));
    let Some(found) = found else {
        // Hold fire until our last shot lands rather than waste one
        if !charging && waiting {
            cmd.buttons &= !ATTACK;
        }
        drop_if_full(cmd);
        return false;
    };

    if info.charge && !charging {
        // Start the charge, the shot leaves as it's let go on the next command
        cmd.buttons |= ATTACK;
        if aim.draw_prediction && aim.draw_aim_point {
            preview(&found.paths);
        }
        return false;
    }
    if info.charge {
        cmd.buttons &= !ATTACK;
    } else if key {
        cmd.buttons |= ATTACK;
    }
    cmd.view_angles = found.angles;

    let fires = fires(&info, weapon, charging, can_attack, cmd.buttons);
    if fires && info.weapon.throws() {
        // Stickies only throw them once they've armed and gone off, if that wasn't waited for
        let armed = (info.arm_time - found.time).max(0.0);
        tracking::record(
            found.index,
            found.land_time + armed,
            found.time + armed,
            found.knockback,
        );
    }
    if fires && let Some(prediction) = &found.shot {
        shot_feed::shot(localplayer, prediction, &found.paths.projectile);
    }

    if aim.draw_prediction && aim.draw_aim_point {
        preview(&found.paths);
    }
    // Only what's fired gets its paths drawn, a line for a shot that never left looks like a miss
    if aim.draw_prediction && fires {
        let mut paths = found.paths;
        paths.fired_at = Interfaces::global_vars().realtime;
        Globals::write().prediction = Some(paths);
        return true;
    }
    false
}

/// Seconds a shot that isn't fired stays drawn, long enough to bridge the ticks between searches
const PREVIEW_TIME: f32 = 0.1;
/// Commands between searches for a shot that's only drawn, well within `PREVIEW_TIME`
const PREVIEW_EVERY: i32 = 3;
/// Command number of the last search for a drawn shot
static LAST_PREVIEW: atomic::AtomicI32 = atomic::AtomicI32::new(i32::MIN);

/// Most targets that can't be seen searched for a shot around whatever is in the way each command
const HIDDEN_SEARCHES: u32 = 2;
/// Target that can't be seen that a shot was last found at, and the realtime to stop marking it at
/// when there's no search to find it again
static LAST_HIDDEN: Mutex<Option<(i32, f32)>> = Mutex::new(None);

fn remember_hidden(index: i32) {
    let until = Interfaces::global_vars().realtime + PREVIEW_TIME;
    *LAST_HIDDEN.lock().unwrap() = Some((index, until));
}

fn remembered_hidden(index: i32) -> bool {
    let now = Interfaces::global_vars().realtime;
    LAST_HIDDEN
        .lock()
        .unwrap()
        .is_some_and(|(i, until)| i == index && now < until)
}

/// The middle of a player's box, where projectile targets are ranked from
fn body_center(player: &Player) -> Vec3 {
    player.origin() + Vec3::new(0.0, 0.0, player.maxs().z / 2.0)
}

/// Whether any of the middle, the head and the feet of `selected` can be seen
fn seen(
    localplayer: &Player,
    crosshair: &aimbot::Crosshair,
    selected: &Selected<()>,
    head: bool,
) -> bool {
    let points = match selected.pick {
        Pick::Player(p) => {
            let top = head
                .then(|| p.head_center())
                .flatten()
                .unwrap_or_else(|| p.origin() + Vec3::new(0.0, 0.0, p.maxs().z - 8.0));
            vec![body_center(&p), top, p.origin() + Vec3::new(0.0, 0.0, 8.0)]
        }
        Pick::Building(b) => vec![aimbot::middle(&b)],
    };
    points
        .iter()
        .any(|point| aimbot::visible(localplayer, crosshair, selected, point))
}

/// Mark where the shot in `paths` would land, without firing it
fn preview(paths: &PredictionPaths) {
    if let Some(end) = paths.projectile.last() {
        let until = Interfaces::global_vars().realtime + PREVIEW_TIME;
        Globals::write().aim_preview = Some((*end, until));
    }
}

/// The point on a surface a projectile runs into, and the surface's normal
#[derive(Clone, Copy)]
pub struct SurfaceHit {
    pub point: Vec3,
    pub normal: Vec3,
}

/// Where a projectile fired from the held weapon along the view would go, until it hits something,
/// and the point on the surface it hits with the surface's normal.
/// Taken from the frame's camera rather than the last command, so it follows the view smoothly.
pub fn view_path(localplayer: &Player) -> Option<(Vec<Vec3>, Option<SurfaceHit>)> {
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
    let hit = solver.cut(&mut path);
    Some((path, hit))
}

/// The shot to take at the selected target, and whether it was passed over to wait for one of
/// our shots already on its way, which only happens with `wait`
fn find_shot(
    localplayer: &Player,
    config: &Config,
    info: ProjectileInfo,
    crosshair: &aimbot::Crosshair,
    selected: &Selected<()>,
    min_chance: f32,
    wait: bool,
) -> Searched {
    let aim = &config.aimbot;
    let tick = Interfaces::global_vars().interval_per_tick;
    let eye = localplayer.eye_pos();
    let max_ticks = ((aim.max_sim_time as f32 / 1000.0).min(info.lifetime) / tick) as i32;
    let solver = Solver::new(localplayer, eye, info, max_ticks as f32 * tick);

    // The server fires on this command at our tick base, this far past the newest tick we've
    // been sent. Targets' simulation times can't be used, each runs ahead by its own amount.
    let latency_ticks = (localplayer.tick_base() - Interfaces::global_vars().tickcount).max(0);
    let wait_for_arm = info.weapon.arms() && info.weapon.settings(&aim.weapons).wait_for_arm;
    // Its arming is counted from when we first see it, the latency after it's fired
    let arm_ticks = if wait_for_arm {
        (info.arm_time / tick).ceil() as i32 + latency_ticks
    } else {
        0
    };

    let index = selected.index;
    let wait_for = wait
        .then(landings)
        .into_iter()
        .flatten()
        .filter(|(t, _)| *t == index)
        .map(|(_, land_time)| land_time)
        .min_by(f32::total_cmp);
    let search = Search {
        strafe: Strafe::from(aim),
        tick,
        latency_ticks,
        arm_ticks,
        // However short the simulation is set to, nothing could be shot at before it arms
        max_ticks: max_ticks.max(arm_ticks),
        use_splash: aim.splash && info.splash_radius > 0.0,
        splash_slack: info.splash_radius / solver.speed,
        min_chance: min_chance * aimbot::hit_chance_scale(aim, selected.distance),
        inside: aim.aim_inside_fov.then_some(crosshair),
        solver,
    };

    let mut diag = Tally::default();
    let found = match selected.pick {
        Pick::Player(target) => search.target(&target, wait_for, &mut diag),
        Pick::Building(building) => search.building(&building, index, wait_for, &mut diag),
    };
    (found, diag.waiting)
}

/// Why shots at a target were turned down, for telling when to stop looking
#[derive(Clone, Copy, Default)]
struct Tally {
    /// Every shot would land after one of ours already on its way
    waiting: bool,
    late: u32,
    bad: u32,
    blocked: u32,
    miss: u32,
    outside: u32,
}

impl Tally {
    fn count(&mut self, reject: Reject) {
        match reject {
            Reject::Late => self.late += 1,
            Reject::Bad => self.bad += 1,
            Reject::Blocked => self.blocked += 1,
            Reject::Miss => self.miss += 1,
            Reject::Outside => self.outside += 1,
        }
    }
}

/// What the search of each target shares
struct Search<'a> {
    solver: Solver<'a>,
    strafe: Strafe,
    tick: f32,
    /// Ticks targets move before the server fires the projectile
    latency_ticks: i32,
    /// Ticks after it leaves that the projectile can first go off, 0 to not wait for it
    arm_ticks: i32,
    max_ticks: i32,
    use_splash: bool,
    /// How much sooner than the target a shot at a spot near them can land
    splash_slack: f32,
    /// Least chance a shot must have to land near enough to the target
    min_chance: f32,
    /// Crosshair whose field of view points have to be inside, none to aim anywhere
    inside: Option<&'a aimbot::Crosshair<'a>>,
}

impl Search<'_> {
    /// A shot at the first tick `target` can be hit on, with why other shots were turned down
    /// in `diag`. Shots landing at or after `wait_for` aren't taken.
    fn target(&self, target: &Player, wait_for: Option<f32>, diag: &mut Tally) -> Option<Found> {
        let (info, eye, tick) = (&self.solver.info, self.solver.eye, self.tick);
        // Where the head is from their origin, read before the sim moves them
        let head = info
            .headshot
            .then(|| target.head_center())
            .flatten()
            .map(|head| head - target.origin());
        let start_time = target.simulation_time();
        let mut sim = MoveSim::new(target, None, self.strafe)?;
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
        // Where the server will have them each tick from the shot leaving
        let mut mains: Vec<Vec3> = Vec::new();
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
                mains.push(origin);
                if ticks < self.arm_ticks {
                    continue;
                }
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
                    && diag.miss == before.miss
                    && diag.outside == before.outside;
                blocked_ticks = if blocked { blocked_ticks + 1 } else { 0 };
                if blocked_ticks >= give_up_ticks
                    || self.out_of_reach(&origin, &sim.velocity(), target.max_speed(), ticks)
                {
                    return None;
                }
            }
            None
        };
        let hit = search();
        let mut positions = sim.path.clone();
        positions.push(sim.origin());
        let steady = sim.hit_chance();
        drop(sim);
        let hit = hit?;

        // Ticks the sim ran before the shot leaves
        let lead = choke + latency_ticks;
        let ticks = hit.ticks;
        let flight = (lead + ticks) as f32 * tick;
        let chance = steady * flight_scale(flight);
        if chance < self.min_chance {
            return None;
        }
        let origin = mains[(ticks - 1) as usize];
        let at = (lead + ticks) as usize;
        let land = start_time + (lead + ticks) as f32 * tick;
        let hit_reach = info.splash_radius * HIT_REACH;
        // Where around their origin the shot lands near enough to, and how near, to tell once
        // where they really were comes in whether it would have caught them
        let center = (hit.point - origin).to_2d();
        let radius = if hit.surface {
            // Blasts reach from the nearer of the origin and the middle
            let height = target.maxs().z - target.mins().z;
            let dz = (hit.point.z - origin.z)
                .abs()
                .min((hit.point.z - origin.z - height / 2.0).abs());
            (hit_reach * hit_reach - dz * dz).max(0.0).sqrt()
        } else {
            BODY_RADIUS + info.hull
        };
        calibrate::predicted(target.index(), land, origin, (center, radius, chance));
        let blast = hit.surface.then_some((hit.point, hit_reach));
        Some(Found {
            index: target.index(),
            angles: hit.shot.solution.angles,
            time: ticks as f32 * tick,
            knockback: chance,
            paths: PredictionPaths {
                player: positions[..=at].to_vec(),
                projectile: hit.shot.path,
                blast,
                fired_at: 0.0,
            },
            land_time: land,
            shot: Some(shot_feed::Prediction {
                target: target.index(),
                land_time: land,
                ticks,
                origin,
                splash: hit.surface,
                chance,
            }),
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
        diag: &mut Tally,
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
                .map(|hit| (hit, ticks))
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
                        .map(|hit| (hit, ticks))
                })
        });
        let (shot, ticks) = hit?;

        let land_time = start_time + (latency_ticks + ticks) as f32 * tick;
        if wait_for.is_some_and(|w| land_time >= w) {
            diag.waiting = true;
            return None;
        }
        Some(Found {
            index,
            angles: shot.solution.angles,
            time: shot.solution.time,
            knockback: 1.0,
            paths: PredictionPaths {
                player: Vec::new(),
                projectile: shot.path,
                blast: None,
                fired_at: 0.0,
            },
            land_time,
            shot: None,
        })
    }

    /// An unobstructed shot landing on `point` within `ticks`, counting why not in `diag`. With
    /// `predicted` it has to hit that box, otherwise only reach the surface at `point`. Waiting for
    /// it to arm, it can also get there sooner and stick to the ground until they do.
    fn attempt(
        &self,
        target: &Entity,
        point: &Vec3,
        ticks: i32,
        tolerance: f32,
        predicted: Option<&Hull>,
        diag: &mut Tally,
    ) -> Option<Shot> {
        if self.inside.is_some_and(|c| !c.contains(point)) {
            diag.count(Reject::Outside);
            return None;
        }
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
                let tick = Interfaces::global_vars().interval_per_tick;
                let arms = self.arm_ticks > 0;
                // There long before the target, so it has to stick to something
                let early = arms && ticks - ((solution.time / tick) as i32 + 1) >= EARLY_TICKS;
                let shot = launch.ok_or(Reject::Bad).and_then(|launch| {
                    let path = match predicted {
                        Some(predicted) => {
                            if early && !solver.floor_under(point, target, tolerance) {
                                return Err(Reject::Miss);
                            }
                            let mut path = solver.path_from(launch, ticks as f32 * tick);
                            let hit = if early {
                                Err(Reject::Miss)
                            } else {
                                solver.hits(&mut path, target, predicted, point, tolerance, ticks)
                            };
                            match hit {
                                Err(Reject::Miss) if arms => {
                                    solver.sticks(&mut path, target, point, tolerance)
                                }
                                hit => hit,
                            }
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
                    Ok(Shot { solution, path })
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
        diag.count(reject);
        None
    }
}
