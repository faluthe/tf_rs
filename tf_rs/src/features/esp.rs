use std::sync::OnceLock;

use crate::{
    config::{BuildingColorConfig, Config, EntityESPConfig, EspColorConfig},
    features::{aimbot, projectile},
    globals::Globals,
    helpers,
    interfaces::{Interfaces, Surface},
    player_db,
    types::{BBox, ClassId, Color, Cond, Entity, Player, Vec3, rgba},
};

static ESP_FONT: OnceLock<u64> = OnceLock::new();
static HEALTH_FONT: OnceLock<u64> = OnceLock::new();

pub fn esp_font(surface: &Surface) -> u64 {
    *ESP_FONT.get_or_init(|| {
        let font = surface.create_font();
        surface.set_font_glyph_set(font, "DejaVu Sans Mono", 14, 400, 0, 0, 0x0);
        font
    })
}

/// The ESP font a size smaller
fn health_font(surface: &Surface) -> u64 {
    *HEALTH_FONT.get_or_init(|| {
        let font = surface.create_font();
        surface.set_font_glyph_set(font, "DejaVu Sans Mono", 12, 400, 0, 0, 0x0);
        font
    })
}

pub fn run(localplayer: &Player, surface: &Surface, config: &Config) {
    if !config.esp.master {
        return;
    }

    // Copied out so the lock isn't held while drawing
    let target = Globals::read()
        .target
        .as_ref()
        .map(|t| (t.target_index, t.should_headshot));

    for i in 1..Interfaces::entity_list().max_entities() {
        if let Some(entity) = Interfaces::entity_list().get_client_entity::<Entity>(i) {
            if entity.is_dormant() || entity == localplayer.ent {
                continue;
            }

            let mut conds: Vec<(String, Color)> = Vec::new();
            let mut number_beside = false;

            let is_target = if config.esp.aimbot_target {
                if Some(i) == target.map(|t| t.0) {
                    conds.push(("TARGET".to_string(), rgba::WHITE));

                    if Some(true) == target.map(|t| t.1) {
                        conds.push(("HS".to_string(), rgba::RED));
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };

            let class_id = match entity.class_id() {
                Some(class_id) => class_id,
                None => continue,
            };

            let bbox = match class_id {
                ClassId::Player => {
                    let player = Player { ent: entity };

                    if player.is_dead() {
                        continue;
                    }

                    let friendly = player.team() == localplayer.team();

                    if friendly && !config.esp.player_friendly.bool() {
                        continue;
                    }

                    if config.esp.ignore_invis && player.is_invisible() {
                        continue;
                    }

                    let Some(bbox) = helpers::get_bounding_box(&player) else {
                        continue;
                    };

                    let cfg = if friendly {
                        &config.esp.player_friendly
                    } else {
                        &config.esp.player_enemy
                    };

                    let team_color = player.team().as_color();
                    let box_color =
                        esp_color(is_target, friendly, team_color, &config.colors.boxes);
                    let name_color =
                        esp_color(is_target, friendly, team_color, &config.colors.names);

                    let info = Interfaces::engine_client().get_player_info(i);
                    let guid = str::from_utf8(&info.guid)
                        .unwrap_or("")
                        .trim_end_matches('\0');
                    let player_cat = player_db::get(guid);
                    let (box_color, name_color) = match player_cat {
                        player_db::PlayerCategory::None => (box_color, name_color),
                        cat => {
                            let cat_color = cat.color(&config.colors.player_categories);
                            (cat_color, cat_color)
                        }
                    };

                    if cfg.boxes {
                        draw_box(&bbox, &box_color, surface);
                    }

                    if cfg.names {
                        let name = Interfaces::engine_client().get_player_info(i).name;
                        let name = str::from_utf8(&name).unwrap_or("");

                        draw_name(&bbox, name, &name_color, surface);
                    }

                    draw_health(&bbox, &player, cfg, surface, false);
                    number_beside = cfg.health_number;

                    let cc = &config.esp.conds;

                    if !friendly || cc.teammates {
                        if cc.disguised.enabled && player.in_cond(Cond::Disguised) {
                            conds.push(("DISGUISED".to_string(), cc.disguised.color));
                        }

                        if cc.taunting.enabled && player.in_cond(Cond::Taunting) {
                            conds.push(("TAUNTING".to_string(), cc.taunting.color));
                        }

                        if cc.zoomed.enabled && player.in_cond(Cond::Zoomed) {
                            conds.push(("ZOOMED".to_string(), cc.zoomed.color));
                        }

                        if cc.invisible.enabled && player.is_invisible() {
                            conds.push(("INVISIBLE".to_string(), cc.invisible.color));
                        }

                        if cc.milked.enabled && player.in_cond(Cond::MadMilk) {
                            conds.push(("MILKED".to_string(), cc.milked.color));
                        }

                        if cc.ubercharged.enabled && player.is_ubercharged() {
                            conds.push(("UBER".to_string(), cc.ubercharged.color));
                        }

                        if !friendly
                            && cc.mg.enabled
                            && localplayer.is_soldier()
                            && player.health() > 195
                        {
                            conds.push(("NO MG".to_string(), cc.mg.color));
                        }

                        if !friendly
                            && cc.butter.enabled
                            && localplayer.is_soldier()
                            && player.health() <= 65
                        {
                            conds.push(("BUTTER".to_string(), cc.butter.color));
                        }

                        if cc.category && player_cat != player_db::PlayerCategory::None {
                            let label = player_cat.display_name();
                            conds.push((label, player_cat.color(&config.colors.player_categories)));
                        }
                    }

                    Some(bbox)
                }
                ClassId::Sentry => {
                    let friendly = entity.team() == localplayer.team();
                    let cfg = if friendly {
                        &config.esp.sentry_friendly
                    } else {
                        &config.esp.sentry_enemy
                    };
                    // Enemy ones still show they're the aimbot's target
                    if friendly && !cfg.bool() {
                        continue;
                    }
                    let colors = building_colors(
                        is_target,
                        friendly,
                        entity.team().as_color(),
                        config.colors.buildings.use_team_colors,
                        &config.colors.buildings.sentry,
                    );
                    building_esp(&entity, "Sentry Gun", cfg, surface, colors)
                }
                ClassId::Dispenser => {
                    let friendly = entity.team() == localplayer.team();
                    let cfg = if friendly {
                        &config.esp.dispenser_friendly
                    } else {
                        &config.esp.dispenser_enemy
                    };
                    // Enemy ones still show they're the aimbot's target
                    if friendly && !cfg.bool() {
                        continue;
                    }
                    let colors = building_colors(
                        is_target,
                        friendly,
                        entity.team().as_color(),
                        config.colors.buildings.use_team_colors,
                        &config.colors.buildings.dispenser,
                    );
                    building_esp(&entity, "Dispenser", cfg, surface, colors)
                }
                ClassId::Teleporter => {
                    let friendly = entity.team() == localplayer.team();
                    let cfg = if friendly {
                        &config.esp.teleporter_friendly
                    } else {
                        &config.esp.teleporter_enemy
                    };
                    // Enemy ones still show they're the aimbot's target
                    if friendly && !cfg.bool() {
                        continue;
                    }
                    let colors = building_colors(
                        is_target,
                        friendly,
                        entity.team().as_color(),
                        config.colors.buildings.use_team_colors,
                        &config.colors.buildings.teleporter,
                    );
                    building_esp(&entity, "Teleporter", cfg, surface, colors)
                }
                _ => continue,
            };

            let Some(bbox) = bbox else {
                continue;
            };

            draw_conds(&bbox, &conds, number_beside, surface);
        }
    }
}

fn building_esp(
    entity: &Entity,
    name: &str,
    cfg: &EntityESPConfig,
    surface: &Surface,
    (box_color, name_color): (Color, Color),
) -> Option<BBox> {
    let bbox = helpers::get_bounding_box(entity)?;

    if cfg.boxes {
        draw_box(&bbox, &box_color, surface);
    }

    if cfg.names {
        draw_name(&bbox, name, &name_color, surface);
    }

    draw_health(&bbox, entity, cfg, surface, true);

    Some(bbox)
}

// TODO: Outline in black for visibility
pub(crate) fn draw_box(bbox: &BBox, color: &Color, surface: &Surface) {
    surface.draw_set_color(0, 0, 0, color.a as i32);
    surface.draw_outlined_rect(bbox.left - 1, bbox.top - 1, bbox.right + 1, bbox.bottom + 1);
    surface.draw_outlined_rect(bbox.left + 1, bbox.top + 1, bbox.right - 1, bbox.bottom - 1);
    surface.draw_set_color_c(color);
    surface.draw_outlined_rect(bbox.left, bbox.top, bbox.right, bbox.bottom);
}

// TODO: Add custom positioning
pub(crate) fn draw_name(bbox: &BBox, name: &str, color: &Color, surface: &Surface) {
    surface.draw_set_text_color_c(color);
    surface.draw_set_text_pos(bbox.left as u32, (bbox.top - 20) as u32);
    surface.draw_print_text(name);
}

/// Labels listed down the right of the box, past the health number when it's `number_beside` it
pub(crate) fn draw_conds(
    bbox: &BBox,
    conds: &[(impl AsRef<str>, Color)],
    number_beside: bool,
    surface: &Surface,
) {
    let mut left = bbox.right + 10;
    if number_beside && !conds.is_empty() {
        // Room for three digits whatever the health, so the labels don't shift with it
        left += surface.get_text_size(health_font(surface), "000").0;
    }
    for (j, (cond, color)) in conds.iter().enumerate() {
        surface.draw_set_text_color_c(color);
        surface.draw_set_text_pos(left as u32, (bbox.top + (j as i32 * 10)) as u32);
        surface.draw_print_text(cond.as_ref());
    }
}

fn draw_health(
    bbox: &BBox,
    entity: &Entity,
    cfg: &EntityESPConfig,
    surface: &Surface,
    horizontal: bool,
) {
    if cfg.health || cfg.health_number {
        draw_health_values(
            bbox,
            entity.health(),
            entity.max_health(),
            cfg,
            surface,
            horizontal,
        );
    }
}

// TODO: Add overheal + custom positioning
/// The health bar and number as `cfg` has them, down the right of the box or under it when
/// `horizontal`
pub(crate) fn draw_health_values(
    bbox: &BBox,
    health_raw: i32,
    max_health: i32,
    cfg: &EntityESPConfig,
    surface: &Surface,
    horizontal: bool,
) {
    if !(cfg.health || cfg.health_number) || max_health <= 0 {
        return;
    }

    let height = bbox.bottom - bbox.top;
    let width = bbox.right - bbox.left;
    if height <= 0 || width <= 0 {
        return;
    }

    let health = health_raw.clamp(0, max_health);

    let mut hp_pct = health as f32 / max_health as f32;
    if !hp_pct.is_finite() {
        return;
    }
    hp_pct = hp_pct.clamp(0.0, 1.0);

    // Color gradient
    let green = (hp_pct * 2.0 * 255.0).clamp(0.0, 255.0) as i32;
    let red = ((1.0 - hp_pct) * 2.0 * 255.0).clamp(0.0, 255.0) as i32;

    if horizontal {
        let bar_width = (width as f32 * hp_pct).round().clamp(0.0, width as f32) as i32;

        let bar_left = bbox.left;
        let bar_right = bbox.left + bar_width;
        let bar_top = bbox.bottom + 2;
        let bar_bot = bbox.bottom + 5;

        if cfg.health {
            // Background
            surface.draw_set_color(0, 0, 0, 128);
            surface.draw_filled_rect(bbox.left, bar_top, bbox.right, bar_bot);

            // Health amount
            surface.draw_set_color(red, green, 0, 255);
            surface.draw_filled_rect(bar_left, bar_top + 1, bar_right, bar_bot - 1);
        }
        if cfg.health_number {
            // Under the bar, centered on the end of the fill
            draw_health_number(health_raw, surface, |w, _| {
                let x = (bar_right - w / 2).clamp(bbox.left, (bbox.right - w).max(bbox.left));
                (x, bar_bot + 2)
            });
        }
    } else {
        let bar_height = (height as f32 * hp_pct).round().clamp(0.0, height as f32) as i32;

        let bg_top = bbox.bottom - height;
        let bar_top = bbox.bottom - bar_height;

        if cfg.health {
            surface.draw_set_color(0, 0, 0, 128);
            surface.draw_filled_rect(bbox.right + 1, bg_top, bbox.right + 4, bbox.bottom);

            surface.draw_set_color(red, green, 0, 255);
            surface.draw_filled_rect(bbox.right + 2, bar_top, bbox.right + 3, bbox.bottom - 1);
        }
        if cfg.health_number {
            // Right of the bar, centered on the top of the fill
            draw_health_number(health_raw, surface, |_, h| {
                let y = (bar_top - h / 2).clamp(bbox.top, (bbox.bottom - h).max(bbox.top));
                (bbox.right + 7, y)
            });
        }
    }
}

/// `health` in the health font, at the top left `place` gives for the text's size. Outlined so it
/// reads over whatever is behind it.
fn draw_health_number(health: i32, surface: &Surface, place: impl Fn(i32, i32) -> (i32, i32)) {
    let font = health_font(surface);
    let text = health.max(0).to_string();
    let (w, h) = surface.get_text_size(font, &text);
    let (x, y) = place(w, h);
    // The outline reaches a pixel further out
    if x < 1 || y < 1 {
        return;
    }

    let print_at = |x: i32, y: i32| {
        surface.draw_set_text_pos(x as u32, y as u32);
        surface.draw_print_text(&text);
    };

    surface.draw_set_text_font(font);
    // Drawn under the text, the font's own outline flag leaves gaps around smoothed edges
    surface.draw_set_text_color(0, 0, 0, 255);
    for dy in -1..=1 {
        for dx in -1..=1 {
            if (dx, dy) != (0, 0) {
                print_at(x + dx, y + dy);
            }
        }
    }
    surface.draw_set_text_color(255, 255, 255, 255);
    print_at(x, y);
    surface.draw_set_text_font(esp_font(surface));
}

/// Lines through `points`
fn draw_path(surface: &Surface, points: &[Vec3], color: &Color) {
    surface.draw_set_color_c(color);
    let screen: Vec<_> = points.iter().map(helpers::view::world_to_screen).collect();
    for w in screen.windows(2) {
        if let (Some(a), Some(b)) = (w[0], w[1]) {
            surface.draw_line(a.x as i32, a.y as i32, b.x as i32, b.y as i32);
        }
    }
}

/// Where a shot along the view would go, whether or not the aimbot is on
pub fn draw_view_path(localplayer: &Player, surface: &Surface, config: &Config) {
    let aim = &config.aimbot;
    if !aim.draw_view_path {
        return;
    }
    let Some((path, hit)) = projectile::view_path(localplayer) else {
        return;
    };
    let color = &aim.view_path_color;
    draw_path(surface, &path, color);
    if let Some(end) = path.last() {
        match aim.view_path_marker {
            VIEW_PATH_FLAT => draw_flat_square(surface, end, hit, color),
            _ => draw_cube(surface, end, LANDING_SIZE, color),
        }
    }
}

/// The paths the projectile aimbot predicted for its last shot, and optionally where the shot the
/// aimbot would take lands
pub fn draw_prediction(surface: &Surface, config: &Config) {
    let aim = &config.aimbot;
    if !aim.master || !aim.draw_prediction {
        return;
    }

    // A copy, nothing is drawn while holding the lock, and only while it's still shown
    let now = Interfaces::global_vars().realtime;
    let shown = aim.shot_fade_delay as f32 / 1000.0;
    let (fired, preview) = {
        let g = Globals::read();
        let fired = g
            .prediction
            .as_ref()
            .filter(|p| now < p.fired_at + shown + SHOT_FADE)
            .cloned();
        let preview = g.aim_preview.filter(|(_, until)| now <= *until);
        (fired, preview)
    };
    if let Some(paths) = fired {
        // Held, then faded out, the next shot fired replaces it straight away
        let left = (paths.fired_at + shown + SHOT_FADE - now) / SHOT_FADE;
        let fade = |c: &Color| Color {
            a: (c.a as f32 * left.clamp(0.0, 1.0)) as u8,
            ..*c
        };
        let (target_color, shot_color) = (fade(&aim.target_path_color), fade(&aim.shot_path_color));
        draw_path(surface, &paths.player, &target_color);
        draw_path(surface, &paths.projectile, &shot_color);
        match (aim.shot_marker, paths.projectile.last()) {
            (SHOT_PLAYER_BOX, Some(end)) => {
                draw_box_outline(surface, end, &PLAYER_HALF, &shot_color)
            }
            (_, Some(end)) => draw_cube(surface, end, LANDING_SIZE, &shot_color),
            _ => {}
        }
        if let Some((center, radius)) = paths.blast {
            let circle: Vec<Vec3> = (0..=BLAST_SEGMENTS)
                .map(|i| {
                    let a = i as f32 / BLAST_SEGMENTS as f32 * std::f32::consts::TAU;
                    center + Vec3::new(a.cos() * radius, a.sin() * radius, 0.0)
                })
                .collect();
            draw_path(surface, &circle, &shot_color);
        }
    }
    if aim.draw_aim_point
        && let Some((end, _)) = preview
    {
        match aim.aim_point_marker {
            AIM_POINT_CROSSHAIR => draw_crosshair(surface, &end, &aim.aim_point_color),
            _ => draw_cube(surface, &end, LANDING_SIZE, &aim.aim_point_color),
        }
    }
}

/// Seconds a fired shot's paths take to fade out
const SHOT_FADE: f32 = 1.0;
/// Half the width of the boxes marking where projectiles land
const LANDING_SIZE: f32 = 3.0;
/// Lines around the circle a blast still counts as a hit within
const BLAST_SEGMENTS: usize = 32;
/// `shot_marker` for a player sized box rather than a cube
const SHOT_PLAYER_BOX: usize = 1;
/// `aim_point_marker` for a crosshair rather than a cube
const AIM_POINT_CROSSHAIR: usize = 1;
/// Pixels each arm of the aim point crosshair reaches out from its middle
const CROSSHAIR_ARM: i32 = 8;
/// Pixels across each bar of the aim point crosshair
const CROSSHAIR_WIDTH: i32 = 2;

/// A "+" on the screen over `point`, the same size however far away it is
fn draw_crosshair(surface: &Surface, point: &Vec3, color: &Color) {
    let Some(at) = helpers::view::world_to_screen(point) else {
        return;
    };
    let (x, y) = (at.x.round() as i32, at.y.round() as i32);
    let (arm, w) = (CROSSHAIR_ARM, CROSSHAIR_WIDTH);
    surface.draw_set_color_c(color);
    surface.draw_filled_rect(x - arm, y - w / 2, x + arm + 1, y - w / 2 + w);
    surface.draw_filled_rect(x - w / 2, y - arm, x - w / 2 + w, y + arm + 1);
}

/// `view_path_marker` for a square lying on the surface rather than a cube
const VIEW_PATH_FLAT: usize = 1;
/// Half the width of the square marking where the view path lands
const FLAT_SIZE: f32 = 8.0;

/// A square outline lying on the surface `hit` gives the point on and the normal of, or around
/// `end` facing the camera when the path ends in the air
fn draw_flat_square(
    surface: &Surface,
    end: &Vec3,
    hit: Option<projectile::SurfaceHit>,
    color: &Color,
) {
    let Some((camera, angles)) = helpers::view::camera() else {
        return;
    };
    let (center, normal) = hit.map_or_else(
        || (*end, (camera - *end).normalized()),
        |h| (h.point, h.normal),
    );
    if normal.is_zero() {
        return;
    }
    // Edges level along walls and slopes, and square to the view on floors and ceilings
    let up = Vec3::new(0.0, 0.0, 1.0);
    let across = normal.cross(&up);
    let across = if across.length() > 0.1 {
        across.normalized()
    } else {
        let (_, right, _) = angles.angle_vectors();
        (right - normal * right.dot(&normal)).normalized()
    };
    let along = normal.cross(&across).normalized();
    let corners: Vec<_> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|&(a, b)| {
            helpers::view::world_to_screen(
                &(center + across * (a * FLAT_SIZE) + along * (b * FLAT_SIZE)),
            )
        })
        .collect();
    surface.draw_set_color_c(color);
    for i in 0..4 {
        if let (Some(a), Some(b)) = (corners[i], corners[(i + 1) % 4]) {
            surface.draw_line(a.x as i32, a.y as i32, b.x as i32, b.y as i32);
        }
    }
}

/// Half the size of a standing player's box on each axis
const PLAYER_HALF: Vec3 = Vec3 {
    x: 24.0,
    y: 24.0,
    z: 41.0,
};

/// The edges of a box `half` out from `center` on each axis
fn draw_box_outline(surface: &Surface, center: &Vec3, half: &Vec3, color: &Color) {
    let corner = |i: usize| {
        let side = |bit: usize, h: f32| if i & bit != 0 { h } else { -h };
        helpers::view::world_to_screen(
            &(*center + Vec3::new(side(1, half.x), side(2, half.y), side(4, half.z))),
        )
    };
    let corners: Vec<_> = (0..8).map(corner).collect();
    surface.draw_set_color_c(color);
    // Each edge joins two corners one bit apart
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0
                && let (Some(a), Some(b)) = (corners[i], corners[i | bit])
            {
                surface.draw_line(a.x as i32, a.y as i32, b.x as i32, b.y as i32);
            }
        }
    }
}

/// A solid cube `half` units out from `center` on each side, its faces shaded so it reads as 3D
fn draw_cube(surface: &Surface, center: &Vec3, half: f32, color: &Color) {
    let Some((camera, _)) = helpers::view::camera() else {
        return;
    };
    let corner = |i: usize| {
        let side = |bit: usize| if i & bit != 0 { half } else { -half };
        *center + Vec3::new(side(1), side(2), side(4))
    };
    // Each face by the axis bit it's on and which side, corners in order around it
    for (axis, shade) in [(1usize, 0.7f32), (2, 0.85), (4, 1.0)] {
        let (u, v) = match axis {
            1 => (2, 4),
            2 => (1, 4),
            _ => (1, 2),
        };
        for positive in [false, true] {
            let base = if positive { axis } else { 0 };
            let mut normal = Vec3::default();
            let sign = if positive { 1.0 } else { -1.0 };
            match axis {
                1 => normal.x = sign,
                2 => normal.y = sign,
                _ => normal.z = sign,
            }
            let face_center = *center + normal * half;
            // Faces turned away from the camera are behind the others
            if (camera - face_center).dot(&normal) <= 0.0 {
                continue;
            }
            let quad: Option<Vec<_>> = [base, base | u, base | u | v, base | v]
                .iter()
                .map(|&i| helpers::view::world_to_screen(&corner(i)))
                .collect();
            let Some(quad) = quad else {
                continue;
            };
            // The bottom is darkest, like the sides it's lit from above
            let shade = if axis == 4 && !positive { 0.55 } else { shade };
            let scale = |c: u8| (c as f32 * shade) as i32;
            surface.draw_set_color(
                scale(color.r),
                scale(color.g),
                scale(color.b),
                color.a as i32,
            );
            fill_convex(surface, &quad);
        }
    }
}

/// Fill a convex polygon on the screen a row at a time
fn fill_convex(surface: &Surface, points: &[crate::types::Vec2]) {
    let (top, bottom) = points
        .iter()
        .fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
    let (_, screen_h) = Interfaces::engine_client().get_screen_size();
    let top = top.max(0.0).floor() as i32;
    let bottom = bottom.min(screen_h as f32).ceil() as i32;
    for y in top..bottom {
        let row = y as f32 + 0.5;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if (a.y <= row) != (b.y <= row) {
                let x = a.x + (row - a.y) / (b.y - a.y) * (b.x - a.x);
                left = left.min(x);
                right = right.max(x);
            }
        }
        if left <= right {
            surface.draw_filled_rect(left.round() as i32, y, right.round() as i32 + 1, y + 1);
        }
    }
}

pub fn draw_fov(surface: &Surface, config: &Config) {
    if !aimbot::enabled(config) || !config.aimbot.draw_fov {
        return;
    }

    let aim = &config.aimbot;
    let (width, height) = Interfaces::engine_client().get_screen_size();
    surface.draw_set_color(255, 255, 255, 255);
    // Scaled with range, the far one inside the close one
    let far = aim.range_scale.then_some(aim.far_fov.min(aim.fov));
    for fov in std::iter::once(aim.fov).chain(far) {
        let Some(radius) = helpers::view::angle_radius(fov as f32) else {
            continue;
        };
        // Outside the corners none of it would show
        if radius > (width as f32).hypot(height as f32) / 2.0 {
            continue;
        }
        surface.draw_circle(width / 2, height / 2, radius as i32, 255);
    }
}

/// Box and name colors of a building
fn building_colors(
    is_target: bool,
    friendly: bool,
    team_color: &Color,
    use_team_colors: bool,
    bldg: &BuildingColorConfig,
) -> (Color, Color) {
    if is_target {
        (rgba::ORANGE, rgba::ORANGE)
    } else if use_team_colors {
        (*team_color, *team_color)
    } else if friendly {
        (bldg.friendly_box, bldg.friendly_name)
    } else {
        (bldg.enemy_box, bldg.enemy_name)
    }
}

pub(crate) fn esp_color(
    is_target: bool,
    friendly: bool,
    team_color: &Color,
    cfg: &EspColorConfig,
) -> Color {
    if is_target {
        rgba::ORANGE
    } else if cfg.use_team_colors {
        *team_color
    } else if friendly {
        cfg.friendly
    } else {
        cfg.enemy
    }
}
