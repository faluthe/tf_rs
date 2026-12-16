//! Color, multi-check and overlay popups. Each is its own small window drawn after the menu,
//! so a color popup can open on top of another popup.

use nuklear::{
    Align, Color, Nuklear, PopupAlign, Rect, Strip, TextFont,
    kit::{COLOR_EDITOR_H, metrics::*},
};

use super::{
    Ui,
    model::{Get, Multi, MultiItem},
    render::{MATERIAL_W, color_swatch, material_order},
};
use crate::{
    config::{ChamsGroupConfig, ChamsTargetConfig, Config},
    features::chams,
};

const COLOR_W: f32 = 210.0;
const MULTI_MIN_W: f32 = 210.0;
const LAYERS_W: f32 = 290.0;
const TITLE_H: f32 = 16.0;

/// A color a swatch edits, and the pass it switches on if it does
#[derive(Clone, Copy)]
pub enum ColorTarget {
    Field(Get<Color>),
    /// Visible or occluded pass of a chams layer
    Pass {
        group: Get<ChamsGroupConfig>,
        layer: usize,
        occluded: bool,
    },
    /// Visible or occluded color of the aimbot target
    Target {
        target: Get<ChamsTargetConfig>,
        occluded: bool,
    },
}

impl ColorTarget {
    pub fn get<'a>(&self, config: &'a mut Config) -> (&'a mut Color, Option<&'a mut bool>) {
        match *self {
            ColorTarget::Field(color) => (color(config), None),
            ColorTarget::Pass {
                group,
                layer,
                occluded,
            } => {
                let l = group(config).layer_mut(layer);
                if occluded {
                    (l.occluded_color, Some(l.occluded))
                } else {
                    (l.visible_color, Some(l.visible))
                }
            }
            ColorTarget::Target { target, occluded } => {
                let t = target(config);
                if occluded {
                    (&mut t.occluded_color, Some(&mut t.occluded))
                } else {
                    (&mut t.visible_color, Some(&mut t.visible))
                }
            }
        }
    }

    /// Address of the color, which stays put while the config lives
    pub fn id(&self, config: &mut Config) -> usize {
        self.get(config).0 as *mut Color as usize
    }
}

/// Popup ids are addresses of settings, the low bits tell kinds apart
pub fn multi_id(m: &Multi, config: &mut Config) -> usize {
    m.items
        .first()
        .map_or(0, |i| (i.on)(config) as *mut bool as usize)
        | 1
}

pub fn layers_id(group: &mut ChamsGroupConfig) -> usize {
    group as *mut ChamsGroupConfig as usize | 2
}

#[derive(Clone)]
pub enum PopupKind {
    Color {
        target: ColorTarget,
        title: String,
    },
    Multi {
        title: String,
        items: Vec<MultiItem>,
        changed: Option<fn(&mut Config)>,
    },
    Layers {
        group: Get<ChamsGroupConfig>,
        first_person: bool,
        title: String,
    },
}

struct Popup {
    id: usize,
    /// Screen bounds of what opened it
    anchor: Rect,
    kind: PopupKind,
}

/// Open popups, bottom first. Only a color popup opened from another popup goes on top of it.
#[derive(Default)]
pub struct Popups {
    stack: Vec<Popup>,
    /// Closed by the last press, so the click on their opener doesn't open them again
    just_closed: Vec<usize>,
}

fn window_name(level: usize) -> String {
    format!("tf_rs_popup{level}")
}

impl Popups {
    pub fn is_open(&self, id: usize) -> bool {
        self.stack.iter().any(|p| p.id == id)
    }

    /// The opener of popup `id` was clicked: open it at `level`, closing anything at or above
    /// that level, or close it if it's open
    pub fn toggle(&mut self, level: usize, id: usize, anchor: Rect, kind: PopupKind) {
        if self.stack.get(level).is_some_and(|p| p.id == id) {
            self.stack.truncate(level);
            return;
        }
        if self.just_closed.contains(&id) {
            self.just_closed.clear();
            return;
        }
        self.stack.truncate(level);
        self.stack.push(Popup { id, anchor, kind });
    }

    /// Keep popup `id` under its opener, which was drawn at `anchor`
    pub fn anchor(&mut self, id: usize, anchor: Rect) {
        if let Some(p) = self.stack.iter_mut().find(|p| p.id == id) {
            p.anchor = anchor;
        }
    }

    pub fn close_all(&mut self) {
        self.stack.clear();
    }

    /// Close the popups above wherever the left button went down this frame, or all of them
    /// when it wasn't on one. Call before drawing anything.
    pub fn handle_press(&mut self, nk: &Nuklear) {
        let Some((x, y)) = nk.mouse_pressed_at() else {
            return;
        };
        let keep = (0..self.stack.len())
            .rev()
            .find(|&i| nk.window_contains(&window_name(i), x, y))
            .map_or(0, |i| i + 1);
        self.just_closed = self.stack[keep..].iter().map(|p| p.id).collect();
        self.stack.truncate(keep);
    }
}

/// Draw the open popups, kept inside `container` (screen space), editing `config`
pub fn draw(nk: &Nuklear, config: &mut Config, container: Rect, ui: &mut Ui) {
    let mut level = 0;
    while level < ui.popups.stack.len() {
        let anchor = ui.popups.stack[level].anchor;
        let kind = ui.popups.stack[level].kind.clone();
        let name = window_name(level);
        match &kind {
            PopupKind::Color { target, title } => {
                let h = 2.0 * POPUP_PAD + TITLE_H + 8.0 + COLOR_EDITOR_H;
                if let Some(c) =
                    nk.popup_begin(&name, anchor, COLOR_W, h, PopupAlign::Right, container)
                {
                    color_popup(nk, c, target, title, config);
                }
                nk.popup_end();
            }
            PopupKind::Multi {
                title,
                items,
                changed,
            } => {
                let w = anchor.w.max(MULTI_MIN_W);
                let h = 2.0 * POPUP_PAD + TITLE_H + 6.0 + items.len() as f32 * (ROW_H + 1.0) - 1.0;
                if let Some(c) = nk.popup_begin(&name, anchor, w, h, PopupAlign::Left, container) {
                    multi_popup(nk, c, title, items, *changed, level, config, ui);
                }
                nk.popup_end();
            }
            PopupKind::Layers {
                group,
                first_person,
                title,
            } => {
                let h = 2.0 * POPUP_PAD + TITLE_H + 2.0 * (8.0 + ROW_H);
                if let Some(c) =
                    nk.popup_begin(&name, anchor, LAYERS_W, h, PopupAlign::Right, container)
                {
                    layers_popup(nk, c, *group, *first_person, title, level, config, ui);
                }
                nk.popup_end();
            }
        }
        level += 1;
    }
}

fn color_popup(nk: &Nuklear, c: Rect, target: &ColorTarget, title: &str, config: &mut Config) {
    let p = super::palette(nk);
    let (color, on) = target.get(config);
    let mut head = Strip::new(Rect::new(c.x, c.y, c.w, TITLE_H));
    nk.text(
        head.right(60.0),
        &color.hex_string(),
        TextFont::Small,
        p.text_dim,
        Align::Right,
    );
    if let Some(on) = on {
        nk.check_box(head.left(CHECK), on);
    }
    nk.text(head.rest(), title, TextFont::Small, p.text, Align::Left);
    let editor = Rect::new(c.x, c.y + TITLE_H + 8.0, c.w, COLOR_EDITOR_H);
    nk.color_editor(editor, color);
}

#[allow(clippy::too_many_arguments)]
fn multi_popup(
    nk: &Nuklear,
    c: Rect,
    title: &str,
    items: &[MultiItem],
    changed: Option<fn(&mut Config)>,
    level: usize,
    config: &mut Config,
    ui: &mut Ui,
) {
    let p = super::palette(nk);
    nk.text(
        Rect::new(c.x, c.y, c.w, TITLE_H),
        title,
        TextFont::Small,
        p.text,
        Align::Left,
    );
    for (i, item) in items.iter().enumerate() {
        let r = Rect::new(
            c.x,
            c.y + TITLE_H + 6.0 + i as f32 * (ROW_H + 1.0),
            c.w,
            ROW_H,
        );
        let mut s = Strip::new(r);
        let label = item.label.text(config);
        let on = *(item.on)(config);
        let team = item.team.is_some_and(|t| t(config));
        if on && let Some(color) = item.color {
            if team {
                nk.text(
                    s.right(30.0),
                    "Team",
                    TextFont::Small,
                    p.text_dim,
                    Align::Right,
                );
            } else {
                let target = ColorTarget::Field(color);
                let title = format!("{title} {}", label.to_lowercase());
                color_swatch(nk, s.right(SWATCH_W), target, &title, level + 1, config, ui);
            }
        }
        if nk.check(s.rest(), &label, (item.on)(config))
            && let Some(f) = changed
        {
            f(config);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn layers_popup(
    nk: &Nuklear,
    c: Rect,
    group: Get<ChamsGroupConfig>,
    first_person: bool,
    title: &str,
    level: usize,
    config: &mut Config,
    ui: &mut Ui,
) {
    let p = super::palette(nk);
    nk.text(
        Rect::new(c.x, c.y, c.w, TITLE_H),
        title,
        TextFont::Small,
        p.text,
        Align::Left,
    );
    // Overlays can't be the model's own materials, "None" takes that place
    let order: Vec<usize> = material_order()
        .into_iter()
        .filter(|&i| !chams::is_original(i))
        .collect();
    let mut labels = vec!["None"];
    labels.extend(order.iter().map(|&i| chams::MATERIALS[i].label));

    for layer in 1..=2 {
        let r = Rect::new(
            c.x,
            c.y + TITLE_H + 8.0 + (layer - 1) as f32 * (ROW_H + 8.0),
            c.w,
            ROW_H,
        );
        let mut s = Strip::new(r);
        let g = group(config);
        let overlay = if layer == 1 {
            &mut g.overlay1
        } else {
            &mut g.overlay2
        };
        let enabled = overlay.enabled;

        let passes: &[bool] = if first_person {
            &[false]
        } else {
            &[false, true]
        };
        if enabled {
            let mut rects: Vec<Rect> = passes.iter().map(|_| s.right(SWATCH_W)).collect();
            rects.reverse();
            for (rr, occluded) in rects.into_iter().zip(passes) {
                let target = ColorTarget::Pass {
                    group,
                    layer,
                    occluded: *occluded,
                };
                let pass = if *occluded { "occluded" } else { "visible" };
                let t = format!("Overlay {layer} {pass}");
                color_swatch(nk, rr, target, &t, level + 1, config, ui);
            }
        } else {
            // Keep the dropdowns lined up
            for _ in passes {
                s.right(SWATCH_W);
            }
        }

        let g = group(config);
        let overlay = if layer == 1 {
            &mut g.overlay1
        } else {
            &mut g.overlay2
        };
        let mut sel = if overlay.enabled {
            order
                .iter()
                .position(|&i| i == overlay.material)
                .map_or(0, |i| i + 1)
        } else {
            0
        };
        if nk.select(s.right(MATERIAL_W), &labels, &mut sel) {
            if sel == 0 {
                overlay.enabled = false;
            } else {
                overlay.material = order[sel - 1];
                if !overlay.enabled && !overlay.visible && !overlay.occluded {
                    overlay.visible = true;
                }
                overlay.enabled = true;
            }
        }
        nk.text(
            s.rest(),
            &format!("Overlay {layer}"),
            TextFont::Small,
            p.text,
            Align::Left,
        );
    }
}
