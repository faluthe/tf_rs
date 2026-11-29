//! Whether the projectile aimbot's shots land. Each shot fired at a player is followed until
//! its projectile is gone, a hit when the server says it hurt them. Kept as counts for this
//! game and this life, and told as a notification and a log line with why a miss missed.

use std::sync::Mutex;

use crate::{
    config::Config,
    features::{
        notifications::{self, Kind},
        projectile,
        shot_log::Prediction,
    },
    helpers,
    interfaces::{
        Interfaces,
        game_events::{GameEvent, Listener},
    },
    types::{Hull, Player, Vec3},
};

/// Seconds a shot waits for its projectile to show up
const SPAWN_WINDOW: f32 = 1.0;
/// How far off its shot's path a new projectile can be and still be matched to it
const MATCH_DISTANCE: f32 = 150.0;
/// Seconds after the projectile is gone that a hit can still come in
const GRACE: f32 = 0.4;
/// Seconds a projectile can stay around before its shot counts as missed, stickies wait
const GIVE_UP: f32 = 10.0;
/// Ticks before it was meant to land a projectile ending counts as stopped short
const SHORT_TICKS: i32 = 3;
/// How far off the prediction the target can end up before it's what made the shot miss
const OFF_DIRECT: f32 = 32.0;
const OFF_SPLASH: f32 = 64.0;
/// How far up or down the target can end up before it's what made the shot miss
const OFF_HEIGHT: f32 = 48.0;
/// How near the projectile came to the target box for a miss to be no damage rather than a miss
const TOUCHED: f32 = 8.0;
/// What the target did in each future, in `reach::TURNS` order
const FUTURE_NAMES: [&str; projectile::FUTURES] = [
    "target turned left",
    "target turned right",
    "target doubled back left",
    "target doubled back right",
    "target reversed",
    "target stopped",
];

/// Counts over some stretch of play
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub shots: u32,
    pub hits: u32,
    /// Hit chances added up, the hits expected
    pub chance: f32,
    pub damage: u32,
}

impl Stats {
    fn add(&mut self, hit: bool, chance: f32, damage: i32) {
        self.shots += 1;
        self.hits += hit as u32;
        self.chance += chance;
        self.damage += damage.max(0) as u32;
    }
}

struct Shot {
    prediction: Prediction,
    /// Our tick base when it leaves, the clock the projectile flies on
    time: f32,
    /// When it was meant to land, on the target's clock
    land_time: f32,
    path: Vec<Vec3>,
    created: f32,
    life: u32,
    game: u32,
    projectile: Option<u32>,
    /// Ticks into its flight the projectile was last seen at
    last_k: i32,
    /// Real time it was last seen
    last_seen: f32,
    /// Closest it came to the target's box
    closest: f32,
    /// Where the target really was when it was meant to land
    actual: Option<Vec3>,
    /// The target was dead or gone before it landed
    target_died: bool,
    target_lost: bool,
    damage: i32,
    crit: bool,
}

#[derive(Default)]
struct State {
    shots: Vec<Shot>,
    known: Vec<u32>,
    life: u32,
    game: u32,
    life_stats: Stats,
    game_stats: Stats,
    in_game: bool,
    dead: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    shots: Vec::new(),
    known: Vec::new(),
    life: 0,
    game: 0,
    life_stats: Stats {
        shots: 0,
        hits: 0,
        chance: 0.0,
        damage: 0,
    },
    game_stats: Stats {
        shots: 0,
        hits: 0,
        chance: 0.0,
        damage: 0,
    },
    in_game: false,
    dead: true,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// This life's counts and this game's
pub fn stats() -> (Stats, Stats) {
    let s = state();
    (s.life_stats, s.game_stats)
}

static LISTENER: Listener = Listener::new(on_event);

/// Start hearing who gets hurt
pub fn listen() {
    if Interfaces::game_events().add_listener(&LISTENER, "player_hurt") {
        log::debug!("Listening for player_hurt");
    } else {
        log::warn!("Could not listen for player_hurt, shots won't show as hits");
    }
}

pub fn stop_listening() {
    Interfaces::game_events().remove_listener(&LISTENER);
}

fn on_event(event: &GameEvent) {
    if event.name() != "player_hurt" {
        return;
    }
    let engine = Interfaces::engine_client();
    let attacker = engine.get_player_for_user_id(event.int(c"attacker"));
    if attacker == 0 || attacker != engine.get_localplayer_index() {
        return;
    }
    let victim = engine.get_player_for_user_id(event.int(c"userid"));
    hurt(
        victim,
        event.int(c"damageamount"),
        event.bool(c"crit") || event.bool(c"minicrit"),
    );
}

/// We hurt `victim`, the oldest shot at them that could have done it takes the damage
fn hurt(victim: i32, damage: i32, crit: bool) {
    let now = Interfaces::global_vars().realtime;
    let mut state = state();
    let shot = state.shots.iter_mut().find(|s| {
        s.prediction.target == victim
            && match s.projectile {
                // Still flying, or only just gone
                Some(_) => now - s.last_seen < GRACE,
                None => now - s.created < SPAWN_WINDOW + GRACE,
            }
    });
    if let Some(shot) = shot {
        shot.damage += damage;
        shot.crit |= crit;
    }
}

/// A shot at a player is being fired on this command
pub fn shot(localplayer: &Player, p: &Prediction, path: &[Vec3]) {
    let tick = Interfaces::global_vars().interval_per_tick;
    let land_time = p.start_time + (p.choke + p.latency_ticks + p.ticks) as f32 * tick;
    let mut state = state();
    let (life, game) = (state.life, state.game);
    state.shots.push(Shot {
        prediction: *p,
        time: localplayer.curtime(),
        land_time,
        path: path.to_vec(),
        created: Interfaces::global_vars().realtime,
        life,
        game,
        projectile: None,
        last_k: -1,
        last_seen: 0.0,
        closest: f32::MAX,
        actual: None,
        target_died: false,
        target_lost: false,
        damage: 0,
        crit: false,
    });
}

/// Start a new game when we've been out of one and a new life when we've been dead, every frame
pub fn frame(localplayer: Option<&Player>) {
    let in_game = Interfaces::engine_client().is_in_game();
    let mut state = state();
    if !in_game {
        if state.in_game {
            state.in_game = false;
            state.shots.clear();
            state.known.clear();
        }
        return;
    }
    if !state.in_game {
        state.in_game = true;
        state.game += 1;
        state.game_stats = Stats::default();
        state.dead = true;
    }
    let dead = localplayer.is_none_or(|p| p.is_dead());
    if state.dead && !dead {
        state.life += 1;
        state.life_stats = Stats::default();
    }
    state.dead = dead;
}

/// Follow each shot's projectile and target and settle the ones that are done, every update
pub fn observe() {
    let Some(localplayer) = helpers::get_localplayer() else {
        return;
    };
    let mut state = state();
    if state.shots.is_empty() {
        state.known.clear();
        return;
    }
    let list = Interfaces::entity_list();
    let tick = Interfaces::global_vars().interval_per_tick;
    let now = Interfaces::global_vars().realtime;
    let ours = projectile::our_projectiles(localplayer.index());

    // A new one belongs to the waiting shot whose path it's on
    for (handle, ent) in &ours {
        if state.known.contains(handle) {
            continue;
        }
        let (sim_time, actual) = (ent.simulation_time(), ent.network_origin());
        let closest = state
            .shots
            .iter_mut()
            .filter(|s| {
                s.projectile.is_none() && now - s.created < SPAWN_WINDOW && !s.path.is_empty()
            })
            .map(|s| {
                let k = ((sim_time - s.time) / tick).round() as i32;
                let j = k.clamp(0, s.path.len() as i32 - 1) as usize;
                (actual.distance_to(&s.path[j]), s)
            })
            .filter(|(d, _)| *d < MATCH_DISTANCE)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, shot)) = closest {
            shot.projectile = Some(*handle);
            shot.last_seen = now;
        }
    }
    state.known = ours.iter().map(|(h, _)| *h).collect();

    let mut done = Vec::new();
    state.shots.retain_mut(|shot| {
        let target = list
            .get_client_entity::<Player>(shot.prediction.target)
            .filter(|t| !t.is_dormant());
        let alive = target.as_ref().filter(|t| !t.is_dead());

        let projectile = shot
            .projectile
            .and_then(|h| ours.iter().find(|(o, _)| *o == h).map(|(_, e)| e));
        if let Some(ent) = projectile {
            shot.last_seen = now;
            shot.last_k = ((ent.simulation_time() - shot.time) / tick).round() as i32;
            if let Some(t) = alive {
                let hull = Hull {
                    origin: t.network_origin(),
                    ..t.hull()
                };
                let p = ent.network_origin();
                shot.closest = shot.closest.min(p.distance_to(&hull.nearest_point(&p)));
            }
        }

        if shot.actual.is_none() && !shot.target_died && !shot.target_lost {
            match (&target, alive) {
                (_, Some(t)) if t.simulation_time() >= shot.land_time - tick * 0.5 => {
                    shot.actual = Some(t.network_origin());
                }
                (_, Some(_)) => {}
                (Some(_), None) => shot.target_died = true,
                (None, None) => shot.target_lost = true,
            }
        }

        let gone = match shot.projectile {
            Some(_) => projectile.is_none() && now - shot.last_seen >= GRACE,
            None => now - shot.created >= SPAWN_WINDOW + GRACE,
        };
        let hit_in = shot.damage > 0 && (projectile.is_none() || shot.projectile.is_none());
        let finished = hit_in || gone || now - shot.created > GIVE_UP;
        if finished {
            done.push(Settled::of(shot));
        }
        !finished
    });

    let mut lines = Vec::new();
    for settled in done {
        if settled.life == state.life {
            state
                .life_stats
                .add(settled.hit(), settled.chance, settled.damage);
        }
        if settled.game == state.game {
            state
                .game_stats
                .add(settled.hit(), settled.chance, settled.damage);
        }
        lines.push(settled);
    }
    drop(state);

    if !Config::read().aimbot.shot_notifications {
        return;
    }
    for settled in lines {
        settled.tell();
    }
}

/// How a finished shot went
struct Settled {
    target: i32,
    chance: f32,
    damage: i32,
    crit: bool,
    life: u32,
    game: u32,
    /// Why it missed, for a miss
    reason: String,
}

impl Settled {
    fn of(shot: &Shot) -> Self {
        let p = &shot.prediction;
        let reason = if shot.damage > 0 {
            String::new()
        } else {
            miss_reason(shot)
        };
        Settled {
            target: p.target,
            chance: p.chance,
            damage: shot.damage,
            crit: shot.crit,
            life: shot.life,
            game: shot.game,
            reason,
        }
    }

    fn hit(&self) -> bool {
        self.damage > 0
    }

    /// As a notification and a log line
    fn tell(&self) {
        let info = Interfaces::engine_client().get_player_info(self.target);
        let name = str::from_utf8(&info.name)
            .unwrap_or("")
            .trim_end_matches('\0')
            .to_string();
        let chance = format!("{:.0}%", self.chance * 100.0);
        if self.hit() {
            let crit = if self.crit { " crit" } else { "" };
            log::info!("Hit {name} for {}{crit}, {chance} hit chance", self.damage);
            notifications::push(
                Kind::Good,
                format!("Hit for {}{crit}", self.damage),
                format!("{name} · {chance} hit chance"),
                chance,
            );
        } else {
            log::info!("Missed {name}, {}, {chance} hit chance", self.reason);
            notifications::push(
                Kind::Bad,
                "Missed".to_string(),
                format!("{name} · {}", self.reason),
                chance,
            );
        }
    }
}

/// Why a shot that did no damage missed, worst first
fn miss_reason(shot: &Shot) -> String {
    let p = &shot.prediction;
    if shot.projectile.is_none() {
        return "no projectile".to_string();
    }
    if shot.target_died {
        return "target died first".to_string();
    }
    if shot.target_lost {
        return "lost sight of target".to_string();
    }
    let near = shot.closest < f32::MAX;
    let off = if p.splash { OFF_SPLASH } else { OFF_DIRECT };
    if shot.last_k >= 0 && shot.last_k < p.ticks - SHORT_TICKS && !(near && shot.closest < off) {
        return "blocked".to_string();
    }
    if let Some(actual) = shot.actual {
        let err = actual - p.origin;
        let flat = err.length_2d();
        if err.z.abs() > OFF_HEIGHT && err.z.abs() > flat {
            return if err.z > 0.0 {
                "target jumped".to_string()
            } else {
                "target dropped".to_string()
            };
        }
        if flat > off {
            // The future they ended up nearest to says what they did
            let flat_err = Vec3::new(err.x, err.y, 0.0);
            let nearest = (p.futures_len == projectile::FUTURES)
                .then(|| {
                    p.futures
                        .iter()
                        .enumerate()
                        .map(|(i, f)| (i, f.distance_to(&flat_err)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                })
                .flatten()
                .filter(|(_, d)| *d < flat * 0.6);
            return match nearest {
                Some((i, _)) => FUTURE_NAMES[i].to_string(),
                None => format!("prediction off by {flat:.0}u"),
            };
        }
    }
    if near && shot.closest <= TOUCHED {
        return "no damage".to_string();
    }
    if near {
        format!("missed by {:.0}u", shot.closest)
    } else {
        "missed".to_string()
    }
}
