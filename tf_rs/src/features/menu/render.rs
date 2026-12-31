//! Draws cards and rows from the menu's description.

use nuklear::{Align, Nuklear, Rect, Strip, TextFont, kit::metrics::*};

use super::{
    CardView, Ui,
    model::{Kind, Max, Multi, Row},
    popups::{ColorTarget, PopupKind},
};
use crate::{
    config::{ChamsGroupConfig, Config},
    features::{binds::Mode, chams},
    globals::Globals,
};

/// Width of a bind's hold or toggle dropdown
const MODE_W: f32 = 76.0;
/// Width of a multi-check dropdown in a row
const MULTI_W: f32 = 200.0;
/// Width of a chams material dropdown
pub const MATERIAL_W: f32 = 96.0;
/// Width of the label column of a grid
const GRID_LABEL_W: f32 = 110.0;
const GRID_HEAD_H: f32 = 16.0;
const GRID_ROW_H: f32 = ROW_H + 2.0;
const GRID_GAP: f32 = 4.0;

pub fn row_height(row: &Row, config: &Config, avail: f32) -> f32 {
    match &row.kind {
        Kind::Grid { rows, .. } => {
            let n = rows.len() as f32;
            GRID_HEAD_H + GRID_GAP + n * GRID_ROW_H + (n - 1.0).max(0.0) * GRID_GAP
        }
        Kind::Custom(c) => (c.height)(config, avail),
        _ => ROW_H,
    }
}

/// Height of `rows` stacked with gaps
pub fn rows_height<'a>(rows: impl Iterator<Item = &'a Row>, config: &Config, avail: f32) -> f32 {
    let mut h = 0.0;
    let mut n = 0;
    for row in rows {
        h += row_height(row, config, avail);
        n += 1;
    }
    h + (n.max(1) - 1) as f32 * ROW_GAP
}

/// Height of `card` showing `rows`, with `avail` the most its body can take
pub fn card_height(rows: &[&Row], config: &Config, avail: f32) -> f32 {
    CARD_CHROME_H + rows_height(rows.iter().copied(), config, avail)
}

/// Draw the card at `r`, with only the rows and title it's shown with
pub fn draw_card(nk: &Nuklear, view: &CardView, r: Rect, config: &mut Config, ui: &mut Ui) {
    let CardView {
        card,
        rows,
        title,
        gate,
    } = view;
    let gated = !gate || card.gates.iter().any(|g| !g(config));
    if gated {
        nk.fade_push(0.4, true);
    }
    let refresh = nk.card(
        r,
        title,
        card.master.map(|m| m(config)),
        card.refresh.is_some(),
    );
    if refresh && let Some(f) = card.refresh {
        f();
    }
    let master_off = card.master.is_some_and(|m| !*m(config));
    if master_off {
        nk.fade_push(0.35, true);
    }

    let x = r.x + CARD_PAD_X;
    let w = r.w - 2.0 * CARD_PAD_X;
    let mut y = r.y + CARD_BODY_Y;
    let avail = r.h - CARD_CHROME_H;
    for row in rows {
        let h = row_height(row, config, avail);
        let indent = if row.dep.is_some() { DEP_INDENT } else { 0.0 };
        let dep_off = row.dep.is_some_and(|d| !d(config));
        if dep_off {
            nk.fade_push(0.35, true);
        }
        draw_row(nk, row, Rect::new(x + indent, y, w - indent, h), config, ui);
        if dep_off {
            nk.fade_pop();
        }
        y += h + ROW_GAP;
    }

    if master_off {
        nk.fade_pop();
    }
    if gated {
        nk.fade_pop();
    }
}

fn draw_row(nk: &Nuklear, row: &Row, r: Rect, config: &mut Config, ui: &mut Ui) {
    let p = super::palette(nk);
    let label = row.label.text(config);
    let mut s = Strip::new(r);
    match &row.kind {
        Kind::Bind(bind) => {
            let mode = bind.mode(config);
            let mut index = Mode::ALL.iter().position(|&m| m == mode).unwrap_or(0);
            let key = bind.key_mut(config);
            let name = Nuklear::key_name(key.code, key.is_mouse_button);
            let mut g = Globals::write();
            let editing = g.editing_bind == Some(*bind);
            let w = nk.keybind_width(if editing { "..." } else { &name });
            if nk.keybind(s.right(w), &name, editing, key.use_key) {
                g.editing_bind = (!editing).then_some(*bind);
            }
            drop(g);
            if nk.select(s.right(MODE_W), &Mode::NAMES, &mut index) {
                bind.set_mode(config, Mode::ALL[index]);
            }
            nk.check(s.rest(), &label, &mut bind.key_mut(config).use_key);
        }
        Kind::Toggle { on, color } => {
            if let Some(c) = color {
                let target = ColorTarget::Field(*c);
                color_swatch(nk, s.right(SWATCH_W), target, &label, 0, config, ui);
            }
            nk.check(s.rest(), &label, on(config));
        }
        Kind::Slider {
            value,
            min,
            max,
            step,
            unit,
        } => {
            let max = match max {
                Max::Fixed(m) => *m,
                Max::Dyn(f) => f(config),
            };
            let v = value(config);
            let text = format!("{v}{unit}");
            nk.text(
                s.right(VALUE_W),
                &text,
                TextFont::Small,
                p.text_dim,
                Align::Right,
            );
            nk.slider(s.right(SLIDER_W), v, *min, max.max(*min), *step);
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Select {
            value,
            options,
            changed,
        } => {
            let list = options.list();
            let items: Vec<&str> = list.iter().map(|s| s.as_ref()).collect();
            if nk.select(s.right(SELECT_W), &items, value(config))
                && let Some(f) = changed
            {
                f(config);
            }
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Swatch { color } => {
            let target = ColorTarget::Field(*color);
            color_swatch(nk, s.right(SWATCH_W), target, &label, 0, config, ui);
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Multi(m) => {
            multi_header(nk, s.right(MULTI_W), m, config, ui);
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Grid { cols, rows } => {
            let cell_w = ((r.w - GRID_LABEL_W - 2.0 * GAP) / 2.0).floor();
            let col_x = |i: usize| r.x + GRID_LABEL_W + GAP + i as f32 * (cell_w + GAP);
            for (i, col) in cols.iter().enumerate() {
                let head = Rect::new(col_x(i), r.y, cell_w, GRID_HEAD_H);
                nk.text(head, col, TextFont::Small, p.text_dim, Align::Left);
            }
            let mut y = r.y + GRID_HEAD_H + GRID_GAP;
            for (row_label, cells) in rows {
                let lr = Rect::new(r.x, y, GRID_LABEL_W, GRID_ROW_H);
                nk.text(lr, row_label, TextFont::Body, p.text, Align::Left);
                for (i, cell) in cells.iter().enumerate() {
                    let cr = Rect::new(col_x(i), y, cell_w, GRID_ROW_H);
                    multi_header(nk, cr, cell, config, ui);
                }
                y += GRID_ROW_H + GRID_GAP;
            }
        }
        Kind::Chams {
            group,
            first_person,
        } => {
            let g = *group(config);
            let overlays = [&g.overlay1, &g.overlay2]
                .iter()
                .filter(|l| l.enabled)
                .count();
            let id = super::popups::layers_id(group(config));
            let open = ui.popups.is_open(id);
            let lw = nk.layers_width(overlays);
            if let Some(b) = nk.layers_button(s.right(lw), overlays, open) {
                let kind = PopupKind::Layers {
                    group: *group,
                    first_person: *first_person,
                    title: format!("{label} overlays"),
                };
                ui.popups.toggle(0, id, b, kind);
            } else if open {
                ui.popups.anchor(id, nk.last_bounds());
            }
            if !chams::is_original(g.material) {
                let passes: &[bool] = if *first_person {
                    &[false]
                } else {
                    &[false, true]
                };
                let mut rects: Vec<Rect> = passes.iter().map(|_| s.right(SWATCH_W)).collect();
                rects.reverse();
                for (rr, occluded) in rects.into_iter().zip(passes) {
                    let target = ColorTarget::Pass {
                        group: *group,
                        layer: 0,
                        occluded: *occluded,
                    };
                    let title =
                        format!("{label} {}", if *occluded { "occluded" } else { "visible" });
                    color_swatch(nk, rr, target, &title, 0, config, ui);
                }
            }
            material_select(nk, s.right(MATERIAL_W), group(config));
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::ChamsTarget { target } => {
            let mut rects = [s.right(SWATCH_W), s.right(SWATCH_W)];
            rects.reverse();
            for (rr, occluded) in rects.into_iter().zip([false, true]) {
                let t = ColorTarget::Target {
                    target: *target,
                    occluded,
                };
                let title = format!("{label} {}", if occluded { "occluded" } else { "visible" });
                color_swatch(nk, rr, t, &title, 0, config, ui);
            }
            // Lines up with the other rows' material dropdowns
            s.right(MATERIAL_W);
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Info(value) => {
            let text = value();
            nk.text(
                s.right(SELECT_W),
                &text,
                TextFont::Small,
                p.text_dim,
                Align::Right,
            );
            nk.text(s.rest(), &label, TextFont::Body, p.text, Align::Left);
        }
        Kind::Custom(c) => (c.draw)(nk, config, r, ui),
    }
}

/// Swatch for `target` that opens its color popup at `level`
pub fn color_swatch(
    nk: &Nuklear,
    r: Rect,
    target: ColorTarget,
    title: &str,
    level: usize,
    config: &mut Config,
    ui: &mut Ui,
) {
    let (color, on) = target.get(config);
    let (color, on) = (*color, on.map(|b| *b));
    let id = target.id(config);
    let open = ui.popups.is_open(id);
    if let Some(b) = nk.swatch(r, color, on.unwrap_or(true), open) {
        let kind = PopupKind::Color {
            target,
            title: title.to_string(),
        };
        ui.popups.toggle(level, id, b, kind);
    } else if open {
        ui.popups.anchor(id, nk.last_bounds());
    }
}

/// Header of a multi-check dropdown that opens its popup
pub fn multi_header(nk: &Nuklear, r: Rect, m: &Multi, config: &mut Config, ui: &mut Ui) {
    let mut names = Vec::new();
    let mut colors = Vec::new();
    for item in &m.items {
        if !*(item.on)(config) {
            continue;
        }
        names.push(item.label.text(config));
        let team = item.team.is_some_and(|t| t(config));
        if let Some(c) = item.color
            && !team
        {
            colors.push(*c(config));
        }
    }
    let names: Vec<&str> = names.iter().map(|n| n.as_ref()).collect();
    let id = super::popups::multi_id(m, config);
    let open = ui.popups.is_open(id);
    if let Some(b) = nk.multi_header(r, &names, &colors, open) {
        let kind = PopupKind::Multi {
            title: m.title.text(config).into_owned(),
            items: m.items.clone(),
            changed: m.changed,
        };
        ui.popups.toggle(0, id, b, kind);
    } else if open {
        ui.popups.anchor(id, nk.last_bounds());
    }
}

/// Material indexes in the order the menu lists them, the model's own materials first
pub fn material_order() -> Vec<usize> {
    let original = (0..chams::MATERIALS.len()).filter(|&i| chams::is_original(i));
    let rest = (0..chams::MATERIALS.len()).filter(|&i| !chams::is_original(i));
    original.chain(rest).collect()
}

/// Dropdown of the base layer's material
fn material_select(nk: &Nuklear, r: Rect, group: &mut ChamsGroupConfig) {
    let order = material_order();
    let labels: Vec<&str> = order.iter().map(|&i| chams::MATERIALS[i].label).collect();
    let mut sel = order.iter().position(|&i| i == group.material).unwrap_or(0);
    if nk.select(r, &labels, &mut sel) {
        group.material = order[sel];
        if chams::is_original(group.material) {
            // Only drawn where it can be seen, and it has no swatches to turn it on
            group.visible = true;
            group.occluded = false;
        }
    }
}
