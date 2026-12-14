//! Rows drawn by their own code: players, category names, configurations, the session and
//! the log

use std::sync::atomic::{AtomicUsize, Ordering};

use log::{Level, LevelFilter};
use nuklear::{Align, Color, Nuklear, Rect, Scroll, Strip, TextFont, kit::metrics::*};

use super::{
    Ui,
    model::{Get, get},
    popups::ColorTarget,
    render::color_swatch,
};
use crate::{
    config::{Config, ProjectileWeaponConfig},
    features::projectile::ProjectileWeapon,
    globals::Globals,
    interfaces::Interfaces,
    logger,
    player_db::{self, PlayerCategory},
    types::{Player, entity::Team},
};

/// Height of a full width button
pub const BUTTON_H: f32 = 24.0;
/// Height of a configuration in the list
const LIST_ROW_H: f32 = 24.0;
/// Height of a team's name over its players
const TEAM_HEAD_H: f32 = 20.0;
const CATEGORY_W: f32 = 110.0;
/// Width of the weapon dropdown, wide enough for the longest weapon name
const WEAPON_SELECT_W: f32 = 170.0;
const LOG_LINE_H: f32 = 18.0;
const LOG_PAD: f32 = 6.0;
/// Text fields hold this many bytes, the last one ends the string
const NAME_LEN: usize = 64;

const LEVELS: [(&str, LevelFilter); 5] = [
    ("Error", LevelFilter::Error),
    ("Warn", LevelFilter::Warn),
    ("Info", LevelFilter::Info),
    ("Debug", LevelFilter::Debug),
    ("Trace", LevelFilter::Trace),
];

/// State of the rows below that outlives a frame
pub struct RowState {
    /// Configuration last loaded or created, the one saving writes to
    pub current: String,
    new_config: [u8; NAME_LEN],
    /// Category names being edited, read from the player database when first shown
    categories: Option<[[u8; NAME_LEN]; 4]>,
    log_lines: Vec<(Level, String)>,
    /// Total line count when `log_lines` was copied from the logger
    log_seen: u64,
    log_scroll: Scroll,
}

impl Default for RowState {
    fn default() -> Self {
        RowState {
            // Loaded at startup
            current: "default".to_string(),
            new_config: [0; NAME_LEN],
            categories: None,
            log_lines: Vec::new(),
            log_seen: 0,
            log_scroll: Scroll { x: 0, y: 0 },
        }
    }
}

/// The text in a zero terminated buffer
fn buf_str(buf: &[u8]) -> &str {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    str::from_utf8(&buf[..end]).unwrap_or("")
}

fn set_buf(buf: &mut [u8; NAME_LEN], text: &str) {
    *buf = [0; NAME_LEN];
    let len = text.len().min(NAME_LEN - 1);
    buf[..len].copy_from_slice(&text.as_bytes()[..len]);
}

/// Height of `n` rows `h` tall
fn stack(n: usize, h: f32) -> f32 {
    if n == 0 {
        return ROW_H;
    }
    n as f32 * h + (n - 1) as f32 * ROW_GAP
}

struct InGame {
    team: Team,
    /// Name and GUID
    players: Vec<(String, String)>,
}

/// Players by team, None when not in a game
fn in_game() -> Option<Vec<InGame>> {
    let engine = Interfaces::engine_client();
    if !engine.is_in_game() {
        return None;
    }
    let mut teams: Vec<InGame> = Vec::new();
    for i in 1..=engine.get_max_clients() {
        let info = engine.get_player_info(i);
        let name = str::from_utf8(&info.name)
            .unwrap_or("")
            .trim_end_matches('\0')
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let guid = str::from_utf8(&info.guid)
            .unwrap_or("")
            .trim_end_matches('\0')
            .to_owned();
        let team = Interfaces::entity_list()
            .get_client_entity::<Player>(i)
            .map_or(Team::Unassigned, |p| p.team());
        match teams.iter_mut().find(|t| t.team == team) {
            Some(t) => t.players.push((name, guid)),
            None => teams.push(InGame {
                team,
                players: vec![(name, guid)],
            }),
        }
    }
    // Red, Blue, then spectators
    teams.sort_by_key(|t| match t.team {
        Team::Red => 0,
        Team::Blue => 1,
        Team::Spectator => 2,
        Team::Unassigned => 3,
    });
    Some(teams)
}

pub fn players_height(_: &Config, _: f32) -> f32 {
    let Some(teams) = in_game() else {
        return ROW_H;
    };
    let heads = teams.len();
    let players: usize = teams.iter().map(|t| t.players.len()).sum();
    heads as f32 * TEAM_HEAD_H
        + players as f32 * ROW_H
        + (heads + players).saturating_sub(1) as f32 * ROW_GAP
}

pub fn players(nk: &Nuklear, _: &mut Config, r: Rect, _: &mut Ui) {
    let p = super::palette(nk);
    let Some(teams) = in_game() else {
        nk.text(r, "Not in a game.", TextFont::Body, p.text_dim, Align::Left);
        return;
    };
    let options = category_options();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    let mut y = r.y;
    for team in &teams {
        let label = match team.team {
            Team::Red => "RED",
            Team::Blue => "BLU",
            Team::Spectator => "SPECTATOR",
            Team::Unassigned => "UNASSIGNED",
        };
        let color = match team.team {
            Team::Red | Team::Blue => *team.team.as_color(),
            _ => p.text_dim,
        };
        let head = Rect::new(r.x, y + 4.0, r.w, TEAM_HEAD_H - 5.0);
        nk.spaced_text(head, label, TextFont::Title, color, 0.9);
        let rule = Rect::new(r.x, y + TEAM_HEAD_H - 1.0, r.w, 1.0);
        nk.draw_rect(rule, 0.0, Some(p.card_border()), None);
        y += TEAM_HEAD_H + ROW_GAP;

        for (name, guid) in &team.players {
            let row = Rect::new(r.x, y, r.w, ROW_H);
            let mut s = Strip::new(row);
            let mut selected = player_db::get(guid).index() as usize;
            if nk.select(s.right(CATEGORY_W).mid_h(FIELD_H), &options, &mut selected) {
                player_db::set(guid, PlayerCategory::from_index(selected));
            }
            let name_w = (r.w * 0.34).floor();
            nk.text(s.left(name_w), name, TextFont::Body, p.text, Align::Left);
            nk.text(s.rest(), guid, TextFont::Small, p.text_dim, Align::Left);
            y += ROW_H + ROW_GAP;
        }
    }
}

fn category_options() -> Vec<String> {
    let mut list = vec!["None".to_string()];
    list.extend(player_db::get_names());
    list
}

/// Name and color of player category `i`
pub fn category(nk: &Nuklear, config: &mut Config, r: Rect, ui: &mut Ui, i: usize) {
    let color: Get<Color> = match i {
        0 => get!(colors.player_categories.category1),
        1 => get!(colors.player_categories.category2),
        2 => get!(colors.player_categories.category3),
        _ => get!(colors.player_categories.category4),
    };
    let names = *ui.rows.categories.get_or_insert_with(|| {
        let mut bufs = [[0; NAME_LEN]; 4];
        for (buf, name) in bufs.iter_mut().zip(player_db::get_names()) {
            set_buf(buf, &name);
        }
        bufs
    });
    let mut s = Strip::new(r);
    let title = format!("{} color", buf_str(&names[i]));
    color_swatch(
        nk,
        s.right(SWATCH_W),
        ColorTarget::Field(color),
        &title,
        0,
        config,
        ui,
    );
    if let Some(bufs) = &mut ui.rows.categories
        && nk.edit(s.rest(), &mut bufs[i], false)
    {
        player_db::set_name(i, buf_str(&bufs[i]));
    }
}

pub fn configs_height(_: &Config, _: f32) -> f32 {
    stack(Config::list_configs().len(), LIST_ROW_H)
}

/// Every configuration, clicking one loads it and the selected one can be saved over
pub fn configs(nk: &Nuklear, config: &mut Config, r: Rect, ui: &mut Ui) {
    let list = Config::list_configs().clone();
    let save_w = nk.text_width("Save", TextFont::Small) + 20.0;
    for (i, name) in list.iter().enumerate() {
        let row = Rect::new(
            r.x,
            r.y + i as f32 * (LIST_ROW_H + ROW_GAP),
            r.w,
            LIST_ROW_H,
        );
        let mut s = Strip::new(row);
        let selected = ui.rows.current == *name;
        if selected && nk.button(s.right(save_w).mid_h(FIELD_H), "Save", false) {
            save(config, name);
        }
        if nk.list_item(s.rest(), name, selected) {
            ui.rows.current = name.clone();
            if let Err(e) = config.load(name) {
                log::error!("Failed to load config {name}: {e:#}");
            }
        }
    }
}

/// Write `config` over the configuration `name`
pub fn save(config: &Config, name: &str) {
    match config.save(name) {
        Ok(()) => log::info!("Saved config {name}"),
        Err(e) => log::error!("Failed to save config {name}: {e:#}"),
    }
}

pub fn new_config(nk: &Nuklear, config: &mut Config, r: Rect, ui: &mut Ui) {
    let mut s = Strip::new(r);
    let create_w = nk.text_width("Create", TextFont::Small) + 24.0;
    let create = nk.button(s.right(create_w), "Create", false);
    nk.edit(s.rest(), &mut ui.rows.new_config, false);
    if !create {
        return;
    }
    let name = buf_str(&ui.rows.new_config).trim().to_string();
    if name.is_empty() {
        log::warn!("Config name is empty, not creating");
        return;
    }
    if let Err(e) = config.save(&name) {
        log::error!("Failed to create config {name}: {e:#}");
        return;
    }
    Config::refresh_configs();
    ui.rows.current = name;
    ui.rows.new_config = [0; NAME_LEN];
}

/// Place in `ProjectileWeapon::ALL` of the weapon the weapons card shows
static WEAPON: AtomicUsize = AtomicUsize::new(0);

/// Weapon the weapons card shows
pub fn weapon() -> ProjectileWeapon {
    ProjectileWeapon::ALL[WEAPON.load(Ordering::Relaxed)]
}

/// Have the weapons card show `weapon`
pub fn select_weapon(weapon: ProjectileWeapon) {
    let i = ProjectileWeapon::ALL.iter().position(|w| *w == weapon);
    WEAPON.store(i.unwrap_or(0), Ordering::Relaxed);
}

/// Settings of the weapon the weapons card shows
pub fn weapon_settings(config: &mut Config) -> &mut ProjectileWeaponConfig {
    weapon().settings_mut(&mut config.aimbot.weapons)
}

pub fn weapon_select(nk: &Nuklear, _: &mut Config, r: Rect, _: &mut Ui) {
    let p = super::palette(nk);
    let mut s = Strip::new(r);
    let names = ProjectileWeapon::ALL.map(|w| w.name());
    let mut i = WEAPON.load(Ordering::Relaxed);
    if nk.select(s.right(WEAPON_SELECT_W), &names, &mut i) {
        WEAPON.store(i, Ordering::Relaxed);
    }
    nk.text(s.rest(), "Weapon", TextFont::Body, p.text, Align::Left);
}

pub fn unload(nk: &Nuklear, _: &mut Config, r: Rect, _: &mut Ui) {
    if nk.button(r, "Unload", true) {
        log::info!("Unload requested");
        Globals::write().unload_requested = true;
    }
}

pub fn log_level(nk: &Nuklear, _: &mut Config, r: Rect, ui: &mut Ui) {
    let p = super::palette(nk);
    let names = LEVELS.map(|(name, _)| name);
    let current = logger::level();
    let mut selected = LEVELS.iter().position(|&(_, l)| l == current).unwrap_or(2);
    let mut s = Strip::new(r);
    if nk.select(s.right(SELECT_W), &names, &mut selected) {
        logger::set_level(LEVELS[selected].1);
        // Jump to the newest line, nuklear clamps the offset to the bottom
        ui.rows.log_scroll.y = u32::MAX;
    }
    nk.text(s.rest(), "Level", TextFont::Body, p.text, Align::Left);
}

/// Fills what's left of the card under the level
pub fn log_height(_: &Config, avail: f32) -> f32 {
    (avail - ROW_H - ROW_GAP).max(120.0)
}

pub fn log_view(nk: &Nuklear, _: &mut Config, r: Rect, ui: &mut Ui) {
    let p = super::palette(nk);
    let rows = &mut ui.rows;
    let level = logger::level();
    if let Some((lines, total)) = logger::lines_since(rows.log_seen) {
        // Scroll past the new lines, nuklear clamps the offset to the bottom
        let new = total.saturating_sub(rows.log_seen).min(lines.len() as u64) as usize;
        let new = lines[lines.len() - new..]
            .iter()
            .filter(|(l, _)| *l <= level)
            .count() as u32;
        rows.log_scroll.y = rows.log_scroll.y.saturating_add(new * LOG_LINE_H as u32);
        rows.log_lines = lines;
        rows.log_seen = total;
    }

    nk.draw_rect(r, 2.0, Some(p.panel), Some(p.card_border()));
    nk.place(r.shrink(1.0));
    if !nk.scroll_group_begin("log", &mut rows.log_scroll, LOG_PAD) {
        return;
    }
    let shown: Vec<&(Level, String)> = rows.log_lines.iter().filter(|(l, _)| *l <= level).collect();
    let w = nk.space_begin(shown.len() as f32 * LOG_LINE_H);
    // Only the lines in view
    let first = (rows.log_scroll.y as f32 / LOG_LINE_H) as usize;
    let count = (r.h / LOG_LINE_H) as usize + 2;
    for (i, (line_level, line)) in shown.iter().enumerate().skip(first).take(count) {
        let color = match line_level {
            Level::Error => Color::ERROR,
            Level::Warn => Color::WARN,
            _ => p.text,
        };
        let lr = Rect::new(0.0, i as f32 * LOG_LINE_H, w, LOG_LINE_H);
        nk.text(lr, line, TextFont::Mono, color, Align::Left);
    }
    nk.space_end();
    nk.scroll_group_end();
}
