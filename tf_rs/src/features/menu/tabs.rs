//! Every tab, sub-tab, card and row of the menu

use nuklear::{Font, Icon, kit::metrics::ROW_H};

use super::{model::*, rows};
use crate::{
    config::Config,
    features::{binds::Bind, fake_ping, glow, movement::AUTOSTRAFE_OFF, no_spread, theme},
    player_db,
};

/// Whether there's a server clock for the no spread card to show
fn clock_known(config: &Config) -> bool {
    config.no_spread.hitscan && no_spread::status().is_some() && no_spread::server_clock().is_some()
}

fn category(i: usize) -> String {
    player_db::get_names()[i].clone()
}

fn theme_options() -> Vec<String> {
    theme::THEMES.iter().map(|t| t.name.to_string()).collect()
}

fn font_options() -> Vec<String> {
    Font::ALL.iter().map(|f| f.name().to_string()).collect()
}

/// Box, name and health of one kind of entity for one team, colors overridden by team colors
/// while `$box_team` and `$name_team` are on
macro_rules! entity {
    ($title:literal, [$($esp:tt)+], [$($box_c:tt)+], [$($name_c:tt)+], [$($box_team:tt)+], [$($name_team:tt)+]) => {
        Multi {
            title: Label::Static($title),
            items: vec![
                MultiItem {
                    label: Label::Static("Box"),
                    on: get!($($esp)+.boxes),
                    color: Some(get!($($box_c)+)),
                    team: Some(test!($($box_team)+)),
                },
                MultiItem {
                    label: Label::Static("Name"),
                    on: get!($($esp)+.names),
                    color: Some(get!($($name_c)+)),
                    team: Some(test!($($name_team)+)),
                },
                item("Health bar", get!($($esp)+.health)),
                item("Health #", get!($($esp)+.health_number)),
            ],
            changed: None,
        }
    };
}

/// Sentries, dispensers or teleporters of both teams
macro_rules! building {
    ($label:literal, $enemy:literal, $friendly:literal, $esp_enemy:ident, $esp_friendly:ident, $colors:ident) => {
        (
            $label,
            [
                entity!(
                    $enemy,
                    [esp.$esp_enemy],
                    [colors.buildings.$colors.enemy_box],
                    [colors.buildings.$colors.enemy_name],
                    [colors.buildings.use_team_colors],
                    [colors.buildings.use_team_colors]
                ),
                entity!(
                    $friendly,
                    [esp.$esp_friendly],
                    [colors.buildings.$colors.friendly_box],
                    [colors.buildings.$colors.friendly_name],
                    [colors.buildings.use_team_colors],
                    [colors.buildings.use_team_colors]
                ),
            ],
        )
    };
}

fn chams_categories() -> Vec<Row> {
    vec![
        chams("", get!(esp.chams.category1)).label_dyn(|_| category(0)),
        chams("", get!(esp.chams.category2)).label_dyn(|_| category(1)),
        chams("", get!(esp.chams.category3)).label_dyn(|_| category(2)),
        chams("", get!(esp.chams.category4)).label_dyn(|_| category(3)),
    ]
}

fn glow_row(label: &'static str, on: Get<bool>, color: Get<nuklear::Color>) -> Row {
    toggle_color(label, on, color)
}

pub fn tabs() -> Vec<Tab> {
    vec![aimbot(), visuals(), players(), misc(), settings()]
}

fn aimbot() -> Tab {
    let aim = test!(aimbot.master);
    let projectile = test!(aimbot.projectile);
    let range = test!(aimbot.range_scale);
    let general = Sub::new(
        "General",
        vec![Block::two(
            vec![
                Card::new(
                    "Aimbot",
                    vec![
                        toggle("Silent aim", get!(aimbot.silent_aim)),
                        toggle("Building aim", get!(aimbot.building_aim)),
                        bind("Aim key", Bind::Aim),
                        toggle("Aim when firing", get!(aimbot.aim_when_firing))
                            .dep(test!(aimbot.key.use_key)),
                        bind("Disable key", Bind::AimDisable),
                        select(
                            "Disable when spectated",
                            get!(aimbot.disable_when_spectated),
                            &["Off", "On", "Firstperson only"],
                        ),
                        bind("Aim while spectated", Bind::AimSpectated)
                            .dep(|c| c.aimbot.disable_when_spectated != 0),
                    ],
                )
                .master(get!(aimbot.master)),
                Card::new(
                    "Targets",
                    vec![
                        multi(
                            "Ignore",
                            vec![
                                item("Invisible", get!(aimbot.ignore.invisible)),
                                item("Ubercharged", get!(aimbot.ignore.ubercharged)),
                                item("", get!(aimbot.ignore.categories.category1))
                                    .label_dyn(|_| category(0)),
                                item("", get!(aimbot.ignore.categories.category2))
                                    .label_dyn(|_| category(1)),
                                item("", get!(aimbot.ignore.categories.category3))
                                    .label_dyn(|_| category(2)),
                                item("", get!(aimbot.ignore.categories.category4))
                                    .label_dyn(|_| category(3)),
                            ],
                        )
                        .on_change(|c| {
                            let a = &mut c.aimbot;
                            a.prioritize.remove(&a.ignore.categories);
                        }),
                        multi(
                            "Prioritize",
                            vec![
                                item("", get!(aimbot.prioritize.category1))
                                    .label_dyn(|_| category(0)),
                                item("", get!(aimbot.prioritize.category2))
                                    .label_dyn(|_| category(1)),
                                item("", get!(aimbot.prioritize.category3))
                                    .label_dyn(|_| category(2)),
                                item("", get!(aimbot.prioritize.category4))
                                    .label_dyn(|_| category(3)),
                            ],
                        )
                        .on_change(|c| {
                            let a = &mut c.aimbot;
                            a.ignore.categories.remove(&a.prioritize);
                        }),
                    ],
                )
                .gate(aim),
            ],
            vec![
                Card::new(
                    "Field of view",
                    vec![
                        slider("Field of view", get!(aimbot.fov), 1, 100, 1, "°").label_dyn(|c| {
                            if c.aimbot.range_scale {
                                "Close field of view".into()
                            } else {
                                "Field of view".into()
                            }
                        }),
                        toggle("Scale with range", get!(aimbot.range_scale)),
                        slider("Far field of view", get!(aimbot.far_fov), 1, 100, 1, "°")
                            .max_dyn(|c| c.aimbot.fov)
                            .dep(range),
                        slider("Close range", get!(aimbot.close_range), 0, 3000, 50, " u")
                            .dep(range),
                        slider("Far range", get!(aimbot.far_range), 0, 5000, 50, " u").dep(range),
                        toggle_color(
                            "Draw FOV circle",
                            get!(aimbot.draw_fov),
                            get!(aimbot.fov_color),
                        ),
                    ],
                )
                .gate(aim),
                Card::new(
                    "Melee",
                    vec![
                        toggle("Auto swing", get!(aimbot.auto_swing)),
                        toggle("Swing prediction", get!(aimbot.swing_prediction)),
                        toggle("Auto backstab", get!(aimbot.auto_backstab)),
                    ],
                )
                .master(get!(aimbot.melee))
                .gate(aim),
                Card::new(
                    "Medigun",
                    vec![multi(
                        "Prioritize",
                        vec![
                            item("", get!(aimbot.medigun_prioritize.category1))
                                .label_dyn(|_| category(0)),
                            item("", get!(aimbot.medigun_prioritize.category2))
                                .label_dyn(|_| category(1)),
                            item("", get!(aimbot.medigun_prioritize.category3))
                                .label_dyn(|_| category(2)),
                            item("", get!(aimbot.medigun_prioritize.category4))
                                .label_dyn(|_| category(3)),
                        ],
                    )],
                )
                .master(get!(aimbot.medigun))
                .gate(aim),
            ],
        )],
    );
    let projectile_sub = Sub::new(
        "Projectile",
        vec![Block::two(
            vec![
                Card::new(
                    "Projectile",
                    vec![
                        slider(
                            "Max simulation time",
                            get!(aimbot.max_sim_time),
                            100,
                            2500,
                            50,
                            " ms",
                        ),
                        toggle("Only aim inside FOV", get!(aimbot.aim_inside_fov)),
                        toggle("Splash", get!(aimbot.splash)),
                        toggle("Auto detonate", get!(aimbot.auto_detonate)),
                        toggle("Shot notifications", get!(aimbot.shot_notifications)),
                    ],
                )
                .master(get!(aimbot.projectile))
                .gate(aim),
                Card::new(
                    "Weapons",
                    vec![
                        custom("Weapon", |_, _| ROW_H, rows::weapon_select),
                        slider(
                            "Hit chance",
                            |c| &mut rows::weapon_settings(c).hit_chance,
                            0,
                            95,
                            5,
                            "%",
                        ),
                        slider(
                            "Close hit chance",
                            get!(aimbot.close_hit_chance),
                            0,
                            100,
                            5,
                            "% of set",
                        )
                        .dep(range),
                        toggle("Wait for previous shot", |c| {
                            &mut rows::weapon_settings(c).wait_for_shot
                        })
                        .show(|_| rows::weapon().throws()),
                        toggle("Wait for arm time", |c| {
                            &mut rows::weapon_settings(c).wait_for_arm
                        })
                        .show(|_| rows::weapon().arms()),
                        multi(
                            "Prioritize",
                            vec![
                                item("", |c| &mut rows::weapon_settings(c).prioritize.category1)
                                    .label_dyn(|_| category(0)),
                                item("", |c| &mut rows::weapon_settings(c).prioritize.category2)
                                    .label_dyn(|_| category(1)),
                                item("", |c| &mut rows::weapon_settings(c).prioritize.category3)
                                    .label_dyn(|_| category(2)),
                                item("", |c| &mut rows::weapon_settings(c).prioritize.category4)
                                    .label_dyn(|_| category(3)),
                            ],
                        )
                        .show(|_| rows::weapon().heals()),
                        toggle("Charge with aim key", |c| {
                            &mut rows::weapon_settings(c).charge
                        })
                        .show(|_| rows::weapon().charges()),
                        bind("Charge key", Bind::Charge)
                            .show(|_| rows::weapon().charges())
                            .dep(|c| rows::weapon().settings(&c.aimbot.weapons).charge),
                    ],
                )
                .gate(aim)
                .gate(projectile),
            ],
            vec![
                Card::new(
                    "Movement prediction",
                    vec![
                        toggle("Ground strafing", get!(aimbot.strafe_ground)),
                        toggle("Air strafing", get!(aimbot.strafe_air)),
                    ],
                )
                .gate(aim)
                .gate(projectile),
                Card::new(
                    "Prediction visuals",
                    vec![
                        swatch("Shot path", get!(aimbot.shot_path_color)),
                        select(
                            "Shot marker",
                            get!(aimbot.shot_marker),
                            &["Cube", "Player box"],
                        ),
                        swatch("Target path", get!(aimbot.target_path_color)),
                        slider(
                            "Fade delay",
                            get!(aimbot.shot_fade_delay),
                            0,
                            10000,
                            100,
                            " ms",
                        ),
                        toggle_color(
                            "Aim point",
                            get!(aimbot.draw_aim_point),
                            get!(aimbot.aim_point_color),
                        ),
                        select(
                            "Marker",
                            get!(aimbot.aim_point_marker),
                            &["Cube", "Crosshair"],
                        )
                        .dep(test!(aimbot.draw_aim_point)),
                    ],
                )
                .master(get!(aimbot.draw_prediction))
                .gate(aim)
                .gate(projectile),
                Card::new(
                    "View path",
                    vec![
                        swatch("Color", get!(aimbot.view_path_color)),
                        select("Marker", get!(aimbot.view_path_marker), &["Cube", "Flat"]),
                    ],
                )
                .master(get!(aimbot.draw_view_path)),
            ],
        )],
    );
    let accuracy = Sub::new(
        "Accuracy",
        vec![Block::two(
            vec![Card::new(
                "Crits",
                vec![
                    bind("Force crits", Bind::Crit),
                    toggle("Always crit with melee", get!(crits.melee)),
                    toggle("Avoid random crits", get!(crits.avoid)),
                    toggle("Indicator", get!(crits.indicator)),
                ],
            )],
            vec![Card::new(
                "No spread",
                vec![
                    toggle("Hitscan", get!(no_spread.hitscan)),
                    info("Status", || {
                        no_spread::status().unwrap_or_default().to_string()
                    })
                    .dep(test!(no_spread.hitscan))
                    .show(|c| c.no_spread.hitscan && no_spread::status().is_some()),
                    info("Uptime", || {
                        no_spread::server_clock().map_or_else(String::new, |(uptime, _)| uptime)
                    })
                    .dep(test!(no_spread.hitscan))
                    .show(clock_known),
                    info("Step", || {
                        no_spread::server_clock().map_or_else(String::new, |(_, step)| step)
                    })
                    .dep(test!(no_spread.hitscan))
                    .show(clock_known),
                    toggle("Projectile", get!(no_spread.projectile)),
                ],
            )],
        )],
    );
    Tab {
        label: "Aimbot",
        icon: Icon::Crosshair,
        subs: vec![general, projectile_sub, accuracy],
    }
}

fn visuals() -> Tab {
    let grid = Row {
        label: Label::Static(""),
        kind: Kind::Grid {
            cols: ["Enemy", "Friendly"],
            rows: vec![
                (
                    "Players",
                    [
                        entity!(
                            "Enemies",
                            [esp.player_enemy],
                            [colors.boxes.enemy],
                            [colors.names.enemy],
                            [colors.boxes.use_team_colors],
                            [colors.names.use_team_colors]
                        ),
                        entity!(
                            "Teammates",
                            [esp.player_friendly],
                            [colors.boxes.friendly],
                            [colors.names.friendly],
                            [colors.boxes.use_team_colors],
                            [colors.names.use_team_colors]
                        ),
                    ],
                ),
                building!(
                    "Sentry",
                    "Enemy sentry",
                    "Friendly sentry",
                    sentry_enemy,
                    sentry_friendly,
                    sentry
                ),
                building!(
                    "Dispenser",
                    "Enemy dispenser",
                    "Friendly dispenser",
                    dispenser_enemy,
                    dispenser_friendly,
                    dispenser
                ),
                building!(
                    "Teleporter",
                    "Enemy teleporter",
                    "Friendly teleporter",
                    teleporter_enemy,
                    teleporter_friendly,
                    teleporter
                ),
            ],
        },
        dep: None,
        show: None,
    };
    let esp = Sub::new(
        "ESP",
        vec![
            Block::one(vec![Card::new("Players & buildings", vec![grid])]),
            Block::two(
                vec![Card::new(
                    "Pickups",
                    vec![
                        multi(
                            "Health packs",
                            vec![
                                item_color(
                                    "Name",
                                    get!(esp.health.names),
                                    get!(esp.health.name_color),
                                ),
                                item_color(
                                    "Respawn timer",
                                    get!(esp.health.timer),
                                    get!(esp.health.timer_color),
                                ),
                            ],
                        ),
                        multi(
                            "Ammo packs",
                            vec![
                                item_color("Name", get!(esp.ammo.names), get!(esp.ammo.name_color)),
                                item_color(
                                    "Respawn timer",
                                    get!(esp.ammo.timer),
                                    get!(esp.ammo.timer_color),
                                ),
                            ],
                        ),
                    ],
                )],
                vec![Card::new(
                    "Options",
                    vec![
                        multi(
                            "Team colors",
                            vec![
                                item("Boxes", get!(colors.boxes.use_team_colors)),
                                item("Names", get!(colors.names.use_team_colors)),
                                item("Buildings", get!(colors.buildings.use_team_colors)),
                            ],
                        ),
                        multi(
                            "Conditions",
                            vec![
                                item_color(
                                    "Disguised",
                                    get!(esp.conds.disguised.enabled),
                                    get!(esp.conds.disguised.color),
                                ),
                                item_color(
                                    "Taunting",
                                    get!(esp.conds.taunting.enabled),
                                    get!(esp.conds.taunting.color),
                                ),
                                item_color(
                                    "Zoomed",
                                    get!(esp.conds.zoomed.enabled),
                                    get!(esp.conds.zoomed.color),
                                ),
                                item_color(
                                    "Invisible",
                                    get!(esp.conds.invisible.enabled),
                                    get!(esp.conds.invisible.color),
                                ),
                                item_color(
                                    "Milked",
                                    get!(esp.conds.milked.enabled),
                                    get!(esp.conds.milked.color),
                                ),
                                item_color(
                                    "Ubercharged",
                                    get!(esp.conds.ubercharged.enabled),
                                    get!(esp.conds.ubercharged.color),
                                ),
                                item_color(
                                    "No MG",
                                    get!(esp.conds.mg.enabled),
                                    get!(esp.conds.mg.color),
                                ),
                                item_color(
                                    "Butter",
                                    get!(esp.conds.butter.enabled),
                                    get!(esp.conds.butter.color),
                                ),
                                item("Category", get!(esp.conds.category)),
                            ],
                        ),
                        toggle("Conditions on teammates", get!(esp.conds.teammates)),
                        toggle("Show aimbot target", get!(esp.aimbot_target)),
                        toggle("Ignore invisible", get!(esp.ignore_invis)),
                    ],
                )],
            ),
        ],
    )
    .master(get!(esp.master))
    .preview();

    let chams_sub = Sub::new(
        "Chams",
        vec![Block::two(
            vec![
                Card::new(
                    "Players",
                    vec![
                        chams("Enemies", get!(esp.chams.enemy)),
                        Row {
                            label: Label::Static("Aimbot target"),
                            kind: Kind::ChamsTarget {
                                target: get!(esp.chams.aimbot_target),
                            },
                            dep: None,
                            show: None,
                        },
                        chams("Teammates", get!(esp.chams.friendly)),
                        chams("Local player", get!(esp.chams.local)),
                        chams("Backtrack", get!(esp.chams.backtrack)),
                        chams("Backtrack target", get!(esp.chams.backtrack_target)),
                    ],
                ),
                Card::new(
                    "First person",
                    vec![
                        chams("Hands", get!(esp.chams.hands)).first_person(),
                        chams("Weapon", get!(esp.chams.weapon)).first_person(),
                    ],
                ),
            ],
            vec![
                Card::new(
                    "Buildings",
                    vec![
                        chams("Enemy", get!(esp.chams.building_enemy)),
                        chams("Friendly", get!(esp.chams.building_friendly)),
                    ],
                ),
                Card::new(
                    "Pickups",
                    vec![
                        chams("Health", get!(esp.chams.health)),
                        chams("Ammo", get!(esp.chams.ammo)),
                    ],
                ),
                Card::new("Categories", chams_categories()),
            ],
        )],
    )
    .master(get!(esp.chams.enabled))
    .preview();

    let glow_sub = Sub::new(
        "Glow",
        vec![Block::two(
            vec![
                Card::new(
                    "Glow",
                    vec![slider(
                        "Thickness",
                        get!(esp.glow.thickness),
                        1,
                        glow::MAX_THICKNESS,
                        1,
                        " px",
                    )],
                ),
                Card::new(
                    "Players",
                    vec![
                        glow_row(
                            "Enemies",
                            get!(esp.glow.enemy.enabled),
                            get!(esp.glow.enemy.color),
                        ),
                        glow_row(
                            "Aimbot target",
                            get!(esp.glow.aimbot_target.enabled),
                            get!(esp.glow.aimbot_target.color),
                        ),
                        glow_row(
                            "Teammates",
                            get!(esp.glow.friendly.enabled),
                            get!(esp.glow.friendly.color),
                        ),
                        glow_row(
                            "Local player",
                            get!(esp.glow.local.enabled),
                            get!(esp.glow.local.color),
                        ),
                    ],
                ),
            ],
            vec![
                Card::new(
                    "World",
                    vec![
                        glow_row(
                            "Enemy buildings",
                            get!(esp.glow.building_enemy.enabled),
                            get!(esp.glow.building_enemy.color),
                        ),
                        glow_row(
                            "Friendly buildings",
                            get!(esp.glow.building_friendly.enabled),
                            get!(esp.glow.building_friendly.color),
                        ),
                        glow_row(
                            "Health",
                            get!(esp.glow.health.enabled),
                            get!(esp.glow.health.color),
                        ),
                        glow_row(
                            "Ammo",
                            get!(esp.glow.ammo.enabled),
                            get!(esp.glow.ammo.color),
                        ),
                    ],
                ),
                Card::new(
                    "Categories",
                    vec![
                        glow_row(
                            "",
                            get!(esp.glow.category1.enabled),
                            get!(esp.glow.category1.color),
                        )
                        .label_dyn(|_| category(0)),
                        glow_row(
                            "",
                            get!(esp.glow.category2.enabled),
                            get!(esp.glow.category2.color),
                        )
                        .label_dyn(|_| category(1)),
                        glow_row(
                            "",
                            get!(esp.glow.category3.enabled),
                            get!(esp.glow.category3.color),
                        )
                        .label_dyn(|_| category(2)),
                        glow_row(
                            "",
                            get!(esp.glow.category4.enabled),
                            get!(esp.glow.category4.color),
                        )
                        .label_dyn(|_| category(3)),
                    ],
                ),
            ],
        )],
    )
    .master(get!(esp.glow.enabled))
    .preview();

    let view = Sub::new(
        "View",
        vec![Block::two(
            vec![Card::new(
                "Camera",
                vec![
                    toggle("No zoom", get!(no_zoom)),
                    toggle("Remove scope", get!(remove_scope)),
                    bind("Thirdperson", Bind::Thirdperson),
                ],
            )],
            vec![Card::new(
                "Overlays",
                vec![
                    toggle("Spectator list", get!(spectator_list)),
                    toggle("Bind list", get!(bind_list)),
                    toggle("Blast jump indicator", get!(blast_jump_indicator)),
                ],
            )],
        )],
    );

    Tab {
        label: "Visuals",
        icon: Icon::Eye,
        subs: vec![esp, chams_sub, glow_sub, view],
    }
}

fn players() -> Tab {
    let sub = Sub::new(
        "Players",
        vec![Block::two(
            vec![Card::new(
                "In game",
                vec![custom("", rows::players_height, rows::players)],
            )],
            vec![Card::new(
                "Categories",
                vec![
                    custom(
                        "",
                        |_, _| ROW_H,
                        |nk, c, r, ui| rows::category(nk, c, r, ui, 0),
                    ),
                    custom(
                        "",
                        |_, _| ROW_H,
                        |nk, c, r, ui| rows::category(nk, c, r, ui, 1),
                    ),
                    custom(
                        "",
                        |_, _| ROW_H,
                        |nk, c, r, ui| rows::category(nk, c, r, ui, 2),
                    ),
                    custom(
                        "",
                        |_, _| ROW_H,
                        |nk, c, r, ui| rows::category(nk, c, r, ui, 3),
                    ),
                ],
            )],
        )],
    )
    .ratio(1.6);
    Tab {
        label: "Players",
        icon: Icon::People,
        subs: vec![sub],
    }
}

fn misc() -> Tab {
    let sub = Sub::new(
        "Misc",
        vec![Block::two(
            vec![Card::new(
                "Movement",
                vec![
                    toggle("Bunnyhop", get!(bunnyhop)),
                    select(
                        "Autostrafe",
                        get!(autostrafe),
                        &["Off", "Mouse", "Directional"],
                    ),
                    bind("Autostrafe key", Bind::Autostrafe)
                        .dep(|c| c.autostrafe != AUTOSTRAFE_OFF),
                ],
            )],
            vec![
                Card::new(
                    "Backtrack",
                    vec![
                        toggle(
                            "Disable interpolation",
                            get!(backtrack.disable_interpolation),
                        ),
                        slider("Length", get!(backtrack.length), 0, 400, 5, " ms"),
                        slider(
                            "Fake ping",
                            get!(backtrack.fake_ping),
                            0,
                            fake_ping::MAX_MS,
                            10,
                            " ms",
                        ),
                    ],
                )
                .master(get!(backtrack.enabled)),
            ],
        )],
    );
    Tab {
        label: "Misc",
        icon: Icon::Sliders,
        subs: vec![sub],
    }
}

fn settings() -> Tab {
    let configurations = Sub::new(
        "Configurations",
        vec![Block::two(
            vec![
                Card::new(
                    "Configurations",
                    vec![custom("", rows::configs_height, rows::configs)],
                )
                .refresh(Config::refresh_configs),
            ],
            vec![Card::new(
                "New configuration",
                vec![custom("", |_, _| ROW_H, rows::new_config)],
            )],
        )],
    );
    let interface = Sub::new(
        "Interface",
        vec![Block::two(
            vec![Card::new(
                "Interface",
                vec![
                    select("Theme", get!(menu.theme), &[]).options_dyn(theme_options),
                    select("Font", get!(menu.font), &[]).options_dyn(font_options),
                ],
            )],
            vec![Card::new(
                "Session",
                vec![custom("Unload", |_, _| rows::BUTTON_H, rows::unload)],
            )],
        )],
    );
    let log = Sub::new(
        "Log",
        vec![Block::one(vec![Card::new(
            "Log",
            vec![
                custom("Level", |_, _| ROW_H, rows::log_level),
                custom("", rows::log_height, rows::log_view),
            ],
        )])],
    );
    Tab {
        label: "Settings",
        icon: Icon::Gear,
        subs: vec![configurations, interface, log],
    }
}
