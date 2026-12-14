//! The menu: a title bar with search, a sidebar of tabs, a bar of sub-tabs, and cards of
//! settings described in `tabs`

mod model;
mod popups;
mod preview;
mod render;
mod rows;
mod tabs;

use std::{
    borrow::Cow,
    sync::{LazyLock, Mutex},
};

use nuklear::{
    Align, Color, Icon, Nuklear, Palette, Rect, Scroll, TextFont, flags::PanelFlags,
    kit::metrics::*,
};

use crate::{config::Config, features::projectile::ProjectileWeapon};
use model::{Card, Row, Sub, Tab};

const TITLE: &str = "TF_RS";
const TITLE_H: f32 = 34.0;
const NAV_W: f32 = 148.0;
const NAV_ITEM_H: f32 = 34.0;
const SUB_H: f32 = 34.0;
const SEARCH_W: f32 = 240.0;
const SEARCH_H: f32 = 22.0;
const MIN_W: f32 = 760.0;
const MIN_H: f32 = 480.0;
const SEARCH_LEN: usize = 64;

/// Where the menu was last drawn. Nuklear forgets a window once it stops being drawn, so this
/// keeps the position and size across closing and reopening the menu.
static MENU_BOUNDS: Mutex<Rect> = Mutex::new(Rect {
    x: 200.0,
    y: 200.0,
    w: 900.0,
    h: 600.0,
});

static TABS: LazyLock<Vec<Tab>> = LazyLock::new(tabs::tabs);
static UI: Mutex<Option<Ui>> = Mutex::new(None);

/// Menu state that outlives a frame
pub struct Ui {
    pub popups: popups::Popups,
    tab: usize,
    /// Sub-tab shown on each tab
    subs: Vec<usize>,
    search: [u8; SEARCH_LEN],
    scroll: Scroll,
    rows: rows::RowState,
    /// Whether the menu was drawn last frame
    shown: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            popups: Default::default(),
            tab: 0,
            subs: vec![0; TABS.len()],
            search: [0; SEARCH_LEN],
            scroll: Scroll { x: 0, y: 0 },
            rows: Default::default(),
            shown: false,
        }
    }
}

impl Ui {
    fn query(&self) -> String {
        let end = self
            .search
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(SEARCH_LEN);
        str::from_utf8(&self.search[..end])
            .unwrap_or("")
            .trim()
            .to_lowercase()
    }

    /// Show another view, from the top and with no popups
    fn switch(&mut self) {
        self.popups.close_all();
        self.scroll = Scroll { x: 0, y: 0 };
    }
}

/// The active theme's palette. Not theme::current(), which reads the config the menu holds
/// the write lock on.
fn palette(nk: &Nuklear) -> Palette {
    nk.palette()
        .unwrap_or(crate::features::theme::THEMES[0].palette)
}

/// A card as shown: all of its rows or only those matching the search
struct CardView<'a> {
    card: &'a Card,
    rows: Vec<&'a Row>,
    title: Cow<'a, str>,
    /// Whether what the card sits under, the sub-tab's checkbox, is on
    gate: bool,
}

struct BlockView<'a> {
    cols: Vec<Vec<CardView<'a>>>,
    /// Width of the first column relative to the second
    ratio: f32,
}

fn shown(row: &Row, config: &Config) -> bool {
    row.show.is_none_or(|s| s(config))
}

fn sub_gate(sub: &Sub, config: &mut Config) -> bool {
    sub.master.is_none_or(|m| *m(config))
}

fn sub_view<'a>(sub: &'a Sub, config: &mut Config) -> Vec<BlockView<'a>> {
    let gate = sub_gate(sub, config);
    sub.blocks
        .iter()
        .map(|b| BlockView {
            cols: b
                .cols
                .iter()
                .map(|col| {
                    col.iter()
                        .map(|card| CardView {
                            card,
                            rows: card.rows.iter().filter(|r| shown(r, config)).collect(),
                            title: Cow::Borrowed(card.title),
                            gate,
                        })
                        .collect()
                })
                .collect(),
            ratio: sub.ratio,
        })
        .collect()
}

/// One full width column of every card matching `query`, titled with where it is
fn search_view<'a>(tabs: &'a [Tab], query: &str, config: &mut Config) -> Vec<BlockView<'a>> {
    let mut found = Vec::new();
    for tab in tabs {
        for sub in &tab.subs {
            let gate = sub_gate(sub, config);
            for card in sub.blocks.iter().flat_map(|b| &b.cols).flatten() {
                let rows: Vec<&Row> = if card.title.to_lowercase().contains(query) {
                    card.rows.iter().filter(|r| shown(r, config)).collect()
                } else {
                    card.rows
                        .iter()
                        .filter(|r| {
                            shown(r, config) && r.label.text(config).to_lowercase().contains(query)
                        })
                        .collect()
                };
                if rows.is_empty() {
                    continue;
                }
                let title = if tab.subs.len() > 1 {
                    format!("{} › {} › {}", tab.label, sub.label, card.title)
                } else {
                    format!("{} › {}", tab.label, card.title)
                };
                found.push(CardView {
                    card,
                    rows,
                    title: Cow::Owned(title),
                    gate,
                });
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    vec![BlockView {
        cols: vec![found],
        ratio: 1.0,
    }]
}

/// Note the menu is closed, for when it next opens
pub fn hide() {
    if let Some(ui) = UI.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        ui.shown = false;
    }
}

/// Draw the menu, showing `held` in the weapons card if it was closed until now
pub fn draw(nk: &Nuklear, held: Option<ProjectileWeapon>) {
    let mut bounds = MENU_BOUNDS.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = UI.lock().unwrap_or_else(|e| e.into_inner());
    let ui = guard.get_or_insert_with(Ui::default);
    if !ui.shown
        && let Some(weapon) = held
    {
        rows::select_weapon(weapon);
    }
    ui.shown = true;
    let tabs = &*TABS;
    let mut config = Config::write();
    let p = palette(nk);

    ui.popups.handle_press(nk);

    let mut preview = false;
    nk.push_window_spacing(0.0, 0.0);
    if nk.begin_bg(TITLE, PanelFlags::NO_SCROLLBAR, *bounds, Color::TRANSPARENT) {
        let (w, h) = (bounds.w, bounds.h);
        nk.space_begin(h);
        nk.draw_rect(Rect::new(0.0, 0.0, w, h), 4.0, Some(p.bg), Some(p.border));
        title_bar(nk, ui, &config, &p, *bounds);
        sidebar(nk, ui, tabs, &p, h);

        let query = ui.query();
        let tab = &tabs[ui.tab];
        let sub_i = ui.subs[ui.tab].min(tab.subs.len() - 1);
        let sub = &tab.subs[sub_i];
        let mut body = Rect::new(NAV_W + 1.0, TITLE_H, w - NAV_W - 2.0, h - TITLE_H - 1.0);
        if query.is_empty() && tab.subs.len() > 1 {
            sub_bar(nk, ui, tab, sub_i, &mut config, &p, body);
            body.y += SUB_H;
            body.h -= SUB_H;
        }
        preview = query.is_empty() && sub.preview && sub_gate(sub, &mut config);

        let blocks = if query.is_empty() {
            sub_view(sub, &mut config)
        } else {
            search_view(tabs, &query, &mut config)
        };
        body_view(nk, ui, &blocks, &query, &mut config, &p, body);

        nk.resize_grip(Rect::new(w - 11.0, h - 11.0, 10.0, 10.0), MIN_W, MIN_H);
        nk.space_end();
        *bounds = nk.window_get_bounds();
    }
    nk.keep_edit_focus();
    nk.end();
    nk.pop_window_spacing();

    popups::draw(nk, &mut config, *bounds, ui);

    // Values that can't pass each other
    let aim = &mut config.aimbot;
    aim.far_fov = aim.far_fov.min(aim.fov);
    aim.far_range = aim.far_range.max(aim.close_range);
    drop(config);

    if preview {
        preview::preview_panel(nk, *bounds);
    } else {
        crate::features::preview::hide();
    }
}

/// Name, a button saving the current configuration, the search field, and the handle the
/// window is moved by. `bounds` is the window on screen.
fn title_bar(nk: &Nuklear, ui: &mut Ui, config: &Config, p: &Palette, bounds: Rect) {
    let w = bounds.w;
    // Square bottom corners under rounded top ones
    nk.draw_rect(
        Rect::new(1.0, 1.0, w - 2.0, TITLE_H - 1.0),
        3.0,
        Some(p.panel),
        None,
    );
    nk.draw_rect(
        Rect::new(1.0, 10.0, w - 2.0, TITLE_H - 10.0),
        0.0,
        Some(p.panel),
        None,
    );
    nk.draw_rect(
        Rect::new(1.0, TITLE_H - 1.0, w - 2.0, 1.0),
        0.0,
        Some(p.border),
        None,
    );
    nk.spaced_text(
        Rect::new(14.0, 0.0, 80.0, TITLE_H),
        "TF_RS",
        TextFont::Brand,
        p.accent,
        1.4,
    );

    let field = Rect::new(
        w - 10.0 - SEARCH_W,
        (TITLE_H - SEARCH_H) / 2.0,
        SEARCH_W,
        SEARCH_H,
    );
    nk.draw_rect(field, 3.0, Some(p.widget), Some(p.border));
    nk.icon(
        Rect::new(field.x + 8.0, field.y, 13.0, SEARCH_H),
        Icon::Search,
        p.text_dim,
    );
    let searching = ui.search[0] != 0;
    let mut text_w = SEARCH_W - 27.0 - 8.0;
    if searching {
        text_w -= 18.0;
        let clear = Rect::new(field.x + SEARCH_W - 8.0 - 14.0, field.y, 14.0, SEARCH_H);
        if nk.icon_button(clear, Icon::Clear) {
            ui.search = [0; SEARCH_LEN];
            ui.switch();
        }
    }
    let before = ui.query();
    nk.edit(
        Rect::new(field.x + 27.0, field.y + 1.0, text_w, SEARCH_H - 2.0),
        &mut ui.search,
        true,
    );
    if ui.query() != before {
        ui.switch();
    }

    let save_w = (nk.text_width("Save", TextFont::Small) + 24.0).ceil();
    let save = Rect::new(field.x - 8.0 - save_w, field.y, save_w, SEARCH_H);
    if nk.button(save, "Save", false) {
        rows::save(config, &ui.rows.current);
    }

    // Pressing the button or the field doesn't move the window
    let handle = Rect::new(bounds.x, bounds.y, w, TITLE_H);
    let controls = Rect::new(
        bounds.x + save.x,
        bounds.y + field.y,
        field.x + field.w - save.x,
        field.h,
    );
    nk.drag_window(handle, controls);
}

fn sidebar(nk: &Nuklear, ui: &mut Ui, tabs: &[Tab], p: &Palette, h: f32) {
    let side = Rect::new(1.0, TITLE_H, NAV_W - 1.0, h - TITLE_H - 1.0);
    // Rounded only at the bottom left
    nk.draw_rect(side, 3.0, Some(p.panel), None);
    nk.draw_rect(
        Rect::new(side.x, side.y, side.w, 10.0),
        0.0,
        Some(p.panel),
        None,
    );
    nk.draw_rect(
        Rect::new(side.x + side.w - 10.0, side.y, 10.0, side.h),
        0.0,
        Some(p.panel),
        None,
    );
    nk.draw_rect(
        Rect::new(NAV_W, TITLE_H, 1.0, side.h),
        0.0,
        Some(p.border),
        None,
    );

    let searching = ui.search[0] != 0;
    let last = tabs.len() - 1;
    for (i, tab) in tabs.iter().enumerate() {
        // The last one, settings, sits at the bottom
        let y = if i == last {
            h - 1.0 - 8.0 - NAV_ITEM_H
        } else {
            TITLE_H + 8.0 + i as f32 * NAV_ITEM_H
        };
        let r = Rect::new(1.0, y, NAV_W - 1.0, NAV_ITEM_H);
        if nk.nav_item(r, tab.icon, tab.label, !searching && ui.tab == i) {
            ui.tab = i;
            ui.search = [0; SEARCH_LEN];
            ui.switch();
        }
    }
}

/// Sub-tabs of `tab` across the top of `body`, and the checkbox of the one shown
fn sub_bar(
    nk: &Nuklear,
    ui: &mut Ui,
    tab: &Tab,
    shown: usize,
    config: &mut Config,
    p: &Palette,
    body: Rect,
) {
    let mut x = body.x + 10.0;
    for (i, sub) in tab.subs.iter().enumerate() {
        let tw = nk.tab_width(sub.label);
        if nk.tab(Rect::new(x, body.y, tw, SUB_H - 1.0), sub.label, i == shown) && i != shown {
            ui.subs[ui.tab] = i;
            ui.switch();
        }
        x += tw + 2.0;
    }
    let line = Rect::new(body.x, body.y + SUB_H - 1.0, body.w, 1.0);
    nk.draw_rect(line, 0.0, Some(p.border), None);
    if let Some(master) = tab.subs[shown].master {
        let label = "Enabled";
        let ew = CHECK + ITEM_GAP + nk.text_width(label, TextFont::Body) + 4.0;
        let r = Rect::new(body.x + body.w - 10.0 - ew, body.y, ew, SUB_H - 1.0);
        nk.check(r, label, master(config));
    }
}

/// Lay out `blocks` down a scrolling `body`
fn body_view(
    nk: &Nuklear,
    ui: &mut Ui,
    blocks: &[BlockView],
    query: &str,
    config: &mut Config,
    p: &Palette,
    body: Rect,
) {
    if blocks.is_empty() && !query.is_empty() {
        let r = Rect::new(body.x, body.y + 40.0, body.w, 20.0);
        let text = format!("No settings match “{query}”");
        nk.text(r, &text, TextFont::Body, p.text_dim, Align::Center);
        return;
    }

    // What a card can fill, for the log
    let avail = body.h - 2.0 * GAP - CARD_CHROME_H;
    let heights: Vec<Vec<Vec<f32>>> = blocks
        .iter()
        .map(|b| {
            b.cols
                .iter()
                .map(|col| {
                    col.iter()
                        .map(|c| render::card_height(&c.rows, config, avail))
                        .collect()
                })
                .collect()
        })
        .collect();
    let col_h = |hs: &Vec<f32>| hs.iter().sum::<f32>() + hs.len().saturating_sub(1) as f32 * GAP;
    let block_h: Vec<f32> = heights
        .iter()
        .map(|cols| cols.iter().map(col_h).fold(0.0, f32::max))
        .collect();
    let total = block_h.iter().sum::<f32>() + block_h.len().saturating_sub(1) as f32 * GAP;

    nk.place(body);
    if !nk.scroll_group_begin("menu_body", &mut ui.scroll, GAP) {
        return;
    }
    let w = nk.space_begin(total);
    let mut y = 0.0;
    for ((block, cols_h), bh) in blocks.iter().zip(&heights).zip(&block_h) {
        let widths = if block.cols.len() > 1 {
            let first = ((w - GAP) * block.ratio / (block.ratio + 1.0)).floor();
            vec![first, w - GAP - first]
        } else {
            vec![w]
        };
        let mut x = 0.0;
        for ((col, hs), cw) in block.cols.iter().zip(cols_h).zip(&widths) {
            let mut cy = y;
            for (card, ch) in col.iter().zip(hs) {
                let r = Rect::new(x, cy, *cw, *ch);
                render::draw_card(
                    nk,
                    card.card,
                    &card.rows,
                    &card.title,
                    r,
                    config,
                    card.gate,
                    ui,
                );
                cy += ch + GAP;
            }
            x += cw + GAP;
        }
        y += bh + GAP;
    }
    nk.space_end();
    nk.scroll_group_end();
}
