use super::*;

/// The color a picker last produced and the hue, saturation, value and alpha it came from
type Picker = (Color, [f32; 4]);

/// Each color being edited, keyed by its address. Kept here because greys can't be converted
/// back to their hue.
static PICKERS: LazyLock<Mutex<HashMap<usize, Picker>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Colors offered under the picker
const PRESETS: [u32; 12] = [
    0xe05252, 0xe0884a, 0xd9c24a, 0x7fc45a, 0x4ac4a0, 0x4aa8e0, 0x5b6ee0, 0xa05be0, 0xe05bb4,
    0xffffff, 0x9aa0a6, 0x2a2a2a,
];

const BLACK: Color = Color::rgba(0, 0, 0, 255);

impl Nuklear {
    /// The square of a checkbox at `b`
    fn draw_box(&self, b: nk_rect, on: bool, hovered: bool) {
        let p = self.pal();
        let b = nr(b.x.round(), b.y.round(), CHECK, CHECK);
        if on {
            self.fill_at(b, 2.0, p.accent);
            self.icon_in(Icon::Check, b, p.bg);
        } else {
            self.fill_at(b, 2.0, p.widget);
            self.stroke_at(
                b,
                2.0,
                if hovered {
                    p.text_dim
                } else {
                    p.control_border()
                },
            );
        }
    }

    /// Checkbox with `label` after it, the whole of `r` toggles it. Returns whether it changed.
    pub fn check(&self, r: Rect, label: &str, on: &mut bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let clicked = self.clicked(&s);
        if clicked {
            *on = !*on;
        }
        let p = self.pal();
        let box_y = s.b.y + (s.b.h - CHECK) / 2.0;
        self.draw_box(nr(s.b.x, box_y, CHECK, CHECK), *on, self.hovered(&s));
        let label_r = nr(
            s.b.x + CHECK + ITEM_GAP,
            s.b.y,
            s.b.w - CHECK - ITEM_GAP,
            s.b.h,
        );
        self.text_at(label_r, label, TextFont::Body, p.text, Align::Left);
        clicked
    }

    /// Checkbox without a label, centered in `r`. Returns whether it changed.
    pub fn check_box(&self, r: Rect, on: &mut bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let clicked = self.clicked(&s);
        if clicked {
            *on = !*on;
        }
        let b = Rect::from(s.b).centered(CHECK, CHECK);
        self.draw_box(b.into(), *on, self.hovered(&s));
        clicked
    }

    /// Track `r.w` wide with a square thumb, dragging or clicking sets `value` to a multiple of
    /// `step` from `min`. Returns whether it changed.
    pub fn slider(&self, r: Rect, value: &mut i32, min: i32, max: i32, step: i32) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        const THUMB: f32 = 10.0;
        let p = self.pal();
        let old = *value;
        let span = (max - min).max(1) as f32;
        // The thumb's center travels between these
        let x0 = s.b.x + THUMB / 2.0;
        let travel = s.b.w - THUMB;

        if self.held(&s, s.b) {
            let (mx, _) = self.mouse();
            let t = ((mx - x0) / travel).clamp(0.0, 1.0);
            let steps = (t * span / step.max(1) as f32).round() as i32;
            *value = (min + steps * step.max(1)).clamp(min, max);
        }

        let t = ((*value - min) as f32 / span).clamp(0.0, 1.0);
        let cx = (x0 + t * travel).round();
        let track = nr(s.b.x, (s.b.y + (s.b.h - 4.0) / 2.0).round(), s.b.w, 4.0);
        self.fill_at(track, 2.0, p.widget);
        self.fill_at(nr(track.x, track.y, cx - track.x, track.h), 2.0, p.accent);
        let thumb_y = (s.b.y + (s.b.h - THUMB) / 2.0).round();
        let thumb_c = if self.held(&s, s.b) || self.hovered(&s) {
            p.accent_hover
        } else {
            p.accent
        };
        self.fill_at(nr(cx - THUMB / 2.0, thumb_y, THUMB, THUMB), 2.0, thumb_c);
        *value != old
    }

    /// Header of a dropdown at `b`: box, `text`, and a chevron on the right
    fn draw_field(&self, b: nk_rect, text: &str, text_c: Color, open: bool, hovered: bool) {
        let p = self.pal();
        self.fill_at(b, 2.0, p.widget);
        let border = if open {
            p.accent
        } else if hovered {
            p.text_dim
        } else {
            p.border
        };
        self.stroke_at(b, 2.0, border);
        let chev = Icon::Chevron.size() as f32;
        let chev_x = b.x + b.w - 6.0 - chev;
        self.icon_at(
            Icon::Chevron,
            chev_x,
            b.y + (b.h - chev) / 2.0,
            if hovered || open {
                p.accent
            } else {
                p.text_dim
            },
        );
        let label = nr(b.x + 6.0, b.y, chev_x - 5.0 - (b.x + 6.0), b.h);
        self.text_at(label, text, TextFont::Small, text_c, Align::Left);
    }

    /// Dropdown picking one of `items`, `FIELD_H` tall and vertically centered in `r`. Returns
    /// whether the choice changed.
    pub fn select(&self, r: Rect, items: &[&str], selected: &mut usize) -> bool {
        let ctx = self.context.nk_ctx;
        let p = self.pal();
        let r = r.mid_h(FIELD_H);
        let header = items.get(*selected).copied().unwrap_or("");
        let old = *selected;

        unsafe {
            nk_layout_space_push(ctx, r.into());
            let bounds = nuklear_sys::nk_widget_bounds(ctx);
            *lock(&LAST) = bounds.into();
            let hovered = !self.disabled()
                && nk_input_is_mouse_hovering_rect(&(*ctx).input, bounds) != 0
                && (*(*ctx).current).flags & nk_window_flags_NK_WINDOW_ROM == 0;

            // Nuklear's combo runs the popup, its header is hidden and drawn by draw_field
            let s = &mut (*ctx).style;
            let saved_combo = s.combo;
            let saved_bg = s.window.fixed_background;
            let saved_pad = s.window.combo_padding;
            let saved_border = s.window.combo_border_color;
            let saved_sel = s.selectable;
            let c = &mut s.combo;
            c.normal = nk_style_item_hide();
            c.hover = nk_style_item_hide();
            c.active = nk_style_item_hide();
            c.border = 0.0;
            c.label_normal = Color::TRANSPARENT.into();
            c.label_hover = Color::TRANSPARENT.into();
            c.label_active = Color::TRANSPARENT.into();
            c.sym_normal = nk_symbol_type_NK_SYMBOL_NONE;
            c.sym_hover = nk_symbol_type_NK_SYMBOL_NONE;
            c.sym_active = nk_symbol_type_NK_SYMBOL_NONE;
            s.window.fixed_background = nk_style_item_color(p.popup_bg().into());
            s.window.combo_padding = nk_vec2(3.0, 3.0);
            s.window.combo_border_color = p.popup_border().into();
            let sel = &mut s.selectable;
            sel.normal = nk_style_item_hide();
            sel.hover = nk_style_item_color(p.widget_hover.into());
            sel.pressed = nk_style_item_color(p.widget_hover.into());
            sel.normal_active = nk_style_item_color(p.widget.into());
            sel.hover_active = nk_style_item_color(p.widget_hover.into());
            sel.pressed_active = nk_style_item_color(p.widget_hover.into());
            sel.text_normal = p.text.into();
            sel.text_hover = p.text.into();
            sel.text_pressed = p.text.into();
            sel.text_normal_active = p.accent.into();
            sel.text_hover_active = p.accent.into();
            sel.text_pressed_active = p.accent.into();
            sel.rounding = 2.0;
            sel.padding = nk_vec2(6.0, 0.0);

            self.context.push_font_handle(self.font(TextFont::Small));
            let label = CString::new(header).unwrap_or_default();
            let row_h = 20.0;
            let height = items.len() as f32 * row_h + 6.0 + 2.0 + 4.0;
            let open = nk_combo_begin_label(ctx, label.as_ptr(), nk_vec2(r.w, height)) != 0;
            // The popup copies the style it needs when it begins
            (*ctx).style.window.fixed_background = saved_bg;
            (*ctx).style.window.combo_padding = saved_pad;
            (*ctx).style.window.combo_border_color = saved_border;
            if open {
                let spacing = (*ctx).style.window.spacing;
                (*ctx).style.window.spacing = nk_vec2(0.0, 0.0);
                nuklear_sys::nk_layout_row_dynamic(ctx, row_h, 1);
                for (i, item) in items.iter().enumerate() {
                    let mut on = (*selected == i) as i32;
                    let label = CString::new(*item).unwrap_or_default();
                    if nk_selectable_label(
                        ctx,
                        label.as_ptr(),
                        nk_text_alignment_NK_TEXT_LEFT,
                        &mut on,
                    ) != 0
                    {
                        *selected = i;
                        nuklear_sys::nk_combo_close(ctx);
                    }
                }
                (*ctx).style.window.spacing = spacing;
                nk_combo_end(ctx);
            }
            self.context.pop_font();
            (*ctx).style.combo = saved_combo;
            (*ctx).style.selectable = saved_sel;

            self.draw_field(bounds, header, p.text, open, hovered);
        }
        *selected != old
    }

    /// Swatch of `color`, `SWATCH_W` x `SWATCH_H` and centered in `r`. Hatched while `on` is
    /// false, outlined while its popup is `open`. Returns its screen bounds when clicked.
    pub fn swatch(&self, r: Rect, color: Color, on: bool, open: bool) -> Option<Rect> {
        let s = self.alloc(r.centered(SWATCH_W, SWATCH_H))?;
        let p = self.pal();
        let b = s.b;
        if on {
            self.fill_at(b, 2.0, color.opaque());
        } else {
            self.hatch(b, p.widget, p.card_bg());
        }
        let border = if open {
            p.text
        } else if self.hovered(&s) {
            p.text_dim
        } else if on {
            Color::rgba(0, 0, 0, 128)
        } else {
            p.control_border()
        };
        self.stroke_at(b, 2.0, border);
        self.clicked(&s).then_some(b.into())
    }

    /// Diagonal stripes of `a` and `b`, 3px each, filling `r`
    fn hatch(&self, r: nk_rect, a: Color, b: Color) {
        let canvas = self.canvas();
        unsafe {
            let saved = (*canvas).clip;
            // Only inside both the current clip and the swatch
            let x0 = r.x.max(saved.x);
            let y0 = r.y.max(saved.y);
            let x1 = (r.x + r.w).min(saved.x + saved.w);
            let y1 = (r.y + r.h).min(saved.y + saved.h);
            if x1 <= x0 || y1 <= y0 {
                return;
            }
            nk_push_scissor(canvas, nr(x0, y0, x1 - x0, y1 - y0));
            self.fill_at(r, 2.0, a);
            let step = 6.0;
            let mut x = r.x - r.h;
            while x < r.x + r.w {
                // 135deg stripes: going down and to the left
                self.line_at(x + r.h + 1.5, r.y, x + 1.5, r.y + r.h, 3.0 * 0.85, b);
                x += step;
            }
            nk_push_scissor(canvas, saved);
        }
    }

    /// Short name of a key or mouse button, e.g. "M4" or "LShift"
    pub fn key_name(code: u32, is_mouse_button: bool) -> String {
        if is_mouse_button {
            return format!("M{code}");
        }
        if code == 0 {
            return "None".to_string();
        }
        let name = unsafe {
            let sc: SDL_Scancode = std::mem::transmute::<u32, SDL_Scancode>(code);
            CStr::from_ptr(SDL_GetScancodeName(sc))
                .to_string_lossy()
                .into_owned()
        };
        if name.is_empty() {
            return format!("Key {code}");
        }
        name.replace("Left ", "L").replace("Right ", "R")
    }

    /// Width of a key button showing `text`
    pub fn keybind_width(&self, text: &str) -> f32 {
        let w =
            6.0 + Icon::Keyboard.size() as f32 + 4.0 + self.text_width(text, TextFont::Small) + 6.0;
        w.max(KEY_MIN_W).ceil()
    }

    /// Key button with a keyboard icon and `text`, right aligned in `r`. Shows "..." in the
    /// accent color while `listening`. `on` is whether the key is in use. Returns whether it was
    /// clicked.
    pub fn keybind(&self, r: Rect, text: &str, listening: bool, on: bool) -> bool {
        let text = if listening { "..." } else { text };
        let w = self.keybind_width(text);
        let r = Rect {
            x: r.x + r.w - w,
            w,
            ..r
        }
        .mid_h(KEY_H);
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let hovered = self.hovered(&s);
        self.fill_at(s.b, 2.0, p.widget);
        let border = if listening {
            p.accent
        } else if hovered {
            p.text_dim
        } else {
            p.control_border()
        };
        self.stroke_at(s.b, 2.0, border);
        let fg = if listening {
            p.accent
        } else if on || hovered {
            p.text
        } else {
            p.text_dim
        };
        let icon = Icon::Keyboard.size() as f32;
        let tw = self.text_width(text, TextFont::Small);
        let content = icon + 4.0 + tw;
        let x = s.b.x + (s.b.w - content) / 2.0;
        self.icon_at(Icon::Keyboard, x, s.b.y + (s.b.h - icon) / 2.0, fg);
        self.text_at(
            nr(x + icon + 4.0, s.b.y, tw + 1.0, s.b.h),
            text,
            TextFont::Small,
            fg,
            Align::Left,
        );
        self.clicked(&s)
    }

    /// Width of a layers button showing `count` overlays
    pub fn layers_width(&self, count: usize) -> f32 {
        let text = if count > 0 {
            self.text_width(&format!("+{count}"), TextFont::Small) + 3.0
        } else {
            0.0
        };
        (5.0 + Icon::Layers.size() as f32 + text + 5.0).ceil()
    }

    /// Button with a layers icon and "+N" for `count` overlays in use, right aligned in `r`.
    /// Returns its screen bounds when clicked.
    pub fn layers_button(&self, r: Rect, count: usize, open: bool) -> Option<Rect> {
        let w = self.layers_width(count);
        let r = Rect {
            x: r.x + r.w - w,
            w,
            ..r
        }
        .mid_h(KEY_H);
        let s = self.alloc(r)?;
        let p = self.pal();
        let hovered = self.hovered(&s);
        self.fill_at(s.b, 2.0, p.widget);
        let border = if open {
            p.text
        } else if hovered {
            p.text_dim
        } else {
            p.control_border()
        };
        self.stroke_at(s.b, 2.0, border);
        let fg = if count > 0 || hovered {
            p.text
        } else {
            p.text_dim
        };
        let icon = Icon::Layers.size() as f32;
        self.icon_at(Icon::Layers, s.b.x + 5.0, s.b.y + (s.b.h - icon) / 2.0, fg);
        if count > 0 {
            let x = s.b.x + 5.0 + icon + 3.0;
            self.text_at(
                nr(x, s.b.y, s.b.x + s.b.w - x, s.b.h),
                &format!("+{count}"),
                TextFont::Small,
                fg,
                Align::Left,
            );
        }
        self.clicked(&s).then_some(s.b.into())
    }

    /// Closed multi-check dropdown, `FIELD_H` tall and vertically centered in `r`: the names
    /// that are on (shortened to "A, B, +N"), up to 4 small squares of `colors` and a chevron.
    /// Returns its screen bounds when clicked.
    pub fn multi_header(
        &self,
        r: Rect,
        names: &[&str],
        colors: &[Color],
        open: bool,
    ) -> Option<Rect> {
        let s = self.alloc(r.mid_h(FIELD_H))?;
        let p = self.pal();
        let hovered = self.hovered(&s);
        let b = s.b;
        self.fill_at(b, 2.0, p.widget);
        let border = if open {
            p.accent
        } else if hovered {
            p.text_dim
        } else {
            p.border
        };
        self.stroke_at(b, 2.0, border);

        let chev = Icon::Chevron.size() as f32;
        let mut x = b.x + b.w - 6.0 - chev;
        self.icon_at(
            Icon::Chevron,
            x,
            b.y + (b.h - chev) / 2.0,
            if hovered || open {
                p.accent
            } else {
                p.text_dim
            },
        );
        const SQ: f32 = 10.0;
        for c in colors.iter().take(4).rev() {
            x -= 5.0 + SQ;
            let sq = nr(x, (b.y + (b.h - SQ) / 2.0).round(), SQ, SQ);
            self.fill_at(sq, 1.0, c.opaque());
            self.stroke_at(sq, 1.0, Color::rgba(0, 0, 0, 128));
        }
        let text_r = nr(b.x + 6.0, b.y, x - 5.0 - (b.x + 6.0), b.h);
        if names.is_empty() {
            self.text_at(text_r, "None", TextFont::Small, p.text_dim, Align::Left);
        } else {
            let summary = self.list_summary(names, text_r.w);
            self.text_at(text_r, &summary, TextFont::Small, p.text, Align::Left);
        }
        self.clicked(&s).then_some(b.into())
    }

    /// "A, B, C", or as many as fit in `w` followed by "+N" for the rest
    fn list_summary(&self, names: &[&str], w: f32) -> String {
        let fits = |s: &str| self.text_width(s, TextFont::Small) <= w;
        let all = names.join(", ");
        if fits(&all) {
            return all;
        }
        for shown in (1..names.len()).rev() {
            let text = format!("{}, +{}", names[..shown].join(", "), names.len() - shown);
            if fits(&text) {
                return text;
            }
        }
        format!("{}, +{}", names[0], names.len() - 1)
    }

    /// Plain button filling `r`, with red text when `danger`. Returns whether it was clicked.
    pub fn button(&self, r: Rect, label: &str, danger: bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let hovered = self.hovered(&s);
        let held = self.held(&s, s.b);
        self.fill_at(
            s.b,
            2.0,
            if held {
                p.widget_active
            } else if hovered {
                p.widget_hover
            } else {
                p.widget
            },
        );
        let (fg, border) = if danger {
            (Color::DANGER, Color::DANGER.lerp(p.widget, 0.65))
        } else {
            (p.text, p.border)
        };
        self.stroke_at(s.b, 2.0, border);
        self.text_at(s.b, label, TextFont::Small, fg, Align::Center);
        self.clicked(&s)
    }

    /// Bare `icon` centered in `r`, dim until hovered. Returns whether it was clicked.
    pub fn icon_button(&self, r: Rect, icon: Icon) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let c = if self.hovered(&s) {
            p.accent
        } else {
            p.text_dim
        };
        self.icon_in(icon, s.b, c);
        self.clicked(&s)
    }

    /// Text field over `r` editing the zero terminated string in `buf`, with a box unless
    /// `bare`. Returns whether the text changed.
    pub fn edit(&self, r: Rect, buf: &mut [u8], bare: bool) -> bool {
        let ctx = self.context.nk_ctx;
        let p = self.pal();
        let before = buf.to_vec();
        unsafe {
            let s = &mut (*ctx).style;
            let saved = s.edit;
            let e = &mut s.edit;
            let bg = if bare {
                nk_style_item_hide()
            } else {
                nk_style_item_color(p.widget.into())
            };
            e.normal = bg;
            e.hover = bg;
            e.active = bg;
            e.border = if bare { 0.0 } else { 1.0 };
            e.border_color = if bare { Color::TRANSPARENT } else { p.border }.into();
            e.rounding = 2.0;
            e.padding = nk_vec2(if bare { 0.0 } else { 6.0 }, 2.0);
            e.text_normal = p.text.into();
            e.text_hover = p.text.into();
            e.text_active = p.text.into();
            e.cursor_normal = p.accent.into();
            e.cursor_hover = p.accent.into();
            e.cursor_text_normal = p.bg.into();
            e.cursor_text_hover = p.bg.into();
            e.selected_normal = p.accent.into();
            e.selected_hover = p.accent.into();
            e.selected_text_normal = p.bg.into();
            e.selected_text_hover = p.bg.into();
            self.context.push_font_handle(self.font(TextFont::Small));
            nk_layout_space_push(ctx, r.into());
            // Nuklear tells fields apart by their order in the window, so a field moves to
            // another number when one before it comes or goes. The focused one is followed by
            // its buffer instead.
            let win = (*ctx).current;
            let key = (win as usize, buf.as_ptr() as usize);
            let seq = (*win).edit.seq;
            let name = (*win).edit.name;
            let focused = *lock(&FOCUSED_EDIT) == Some(key) && (*win).edit.active != 0;
            if focused {
                (*win).edit.name = seq;
            }
            nk_edit_string_zero_terminated(
                ctx,
                nk_edit_types_NK_EDIT_FIELD,
                buf.as_mut_ptr() as *mut _,
                buf.len() as i32,
                Some(nk_filter_default),
            );
            if (*win).edit.seq == seq {
                // Scrolled out of view, nothing was drawn
                if focused {
                    (*win).edit.name = name;
                }
            } else if (*win).edit.active != 0 && (*win).edit.name == seq {
                *lock(&FOCUSED_EDIT) = Some(key);
                FOCUSED_DRAWN.store(true, Ordering::Relaxed);
            } else if *lock(&FOCUSED_EDIT) == Some(key) {
                *lock(&FOCUSED_EDIT) = None;
            }
            self.context.pop_font();
            (*ctx).style.edit = saved;
        }
        before != buf
    }

    /// Sidebar entry: `icon` and `label`, highlighted with an accent bar while `active`.
    /// Returns whether it was clicked.
    pub fn nav_item(&self, r: Rect, icon: Icon, label: &str, active: bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let hovered = self.hovered(&s);
        if active {
            self.fill_at(s.b, 0.0, p.widget);
            self.fill_at(nr(s.b.x, s.b.y, 2.0, s.b.h), 0.0, p.accent);
        }
        let fg = if active || hovered {
            p.text
        } else {
            p.text_dim
        };
        let size = icon.size() as f32;
        self.icon_at(icon, s.b.x + 14.0, s.b.y + (s.b.h - size) / 2.0, fg);
        let x = s.b.x + 14.0 + size + 10.0;
        self.text_at(
            nr(x, s.b.y, s.b.x + s.b.w - x, s.b.h),
            label,
            TextFont::Body,
            fg,
            Align::Left,
        );
        self.clicked(&s)
    }

    /// Width of a sub-tab showing `label`
    pub fn tab_width(&self, label: &str) -> f32 {
        (self.text_width(label, TextFont::Body) + 24.0).ceil()
    }

    /// Sub-tab: `label`, underlined in the accent color while `active`. Returns whether it was
    /// clicked.
    pub fn tab(&self, r: Rect, label: &str, active: bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let hovered = self.hovered(&s);
        if active {
            self.fill_at(nr(s.b.x, s.b.y + s.b.h - 2.0, s.b.w, 2.0), 0.0, p.accent);
        }
        let fg = if active || hovered {
            p.text
        } else {
            p.text_dim
        };
        self.text_at(s.b, label, TextFont::Body, fg, Align::Center);
        self.clicked(&s)
    }

    /// Row of a list, highlighted with an accent bar while `selected`. Returns whether it was
    /// clicked.
    pub fn list_item(&self, r: Rect, label: &str, selected: bool) -> bool {
        let Some(s) = self.alloc(r) else {
            return false;
        };
        let p = self.pal();
        let hovered = self.hovered(&s);
        if selected {
            self.fill_at(s.b, 2.0, p.widget);
            self.fill_at(nr(s.b.x, s.b.y, 2.0, s.b.h), 0.0, p.accent);
        } else if hovered {
            self.fill_at(s.b, 2.0, p.widget.fade(0.5));
        }
        let fg = if selected || hovered {
            p.text
        } else {
            p.text_dim
        };
        let inner = nr(s.b.x + 8.0, s.b.y, s.b.w - 16.0, s.b.h);
        self.text_at(inner, label, TextFont::Body, fg, Align::Left);
        self.clicked(&s)
    }

    /// Card background, outline and header at `r`: the title in small spaced capitals, then at
    /// the right end the card's own checkbox if it has `master`, or a refresh button with
    /// `refresh`. Returns whether refresh was clicked. The header isn't dimmed by
    /// `master` being off, so dim the body separately.
    pub fn card(&self, r: Rect, title: &str, master: Option<&mut bool>, refresh: bool) -> bool {
        let p = self.pal();
        self.draw_rect(r, 4.0, Some(p.card_bg()), Some(p.card_border()));
        let header = Rect::new(
            r.x + CARD_PAD_X,
            r.y + 1.0,
            r.w - 2.0 * CARD_PAD_X,
            CARD_HEADER,
        );
        self.draw_rect(
            Rect::new(r.x + 1.0, r.y + 1.0 + CARD_HEADER, r.w - 2.0, 1.0),
            0.0,
            Some(p.card_border()),
            None,
        );
        let mut strip = Strip::new(header);
        let mut refreshed = false;
        if let Some(on) = master {
            self.check_box(strip.right(CHECK), on);
        }
        if refresh {
            refreshed = self.icon_button(strip.right(16.0), Icon::Refresh);
        }
        let title = title.to_uppercase();
        self.spaced_text(strip.rest(), &title, TextFont::Title, p.accent, 0.9);
        refreshed
    }

    /// Saturation/value square, hue and alpha bars and presets for `color` filling `r`, which must
    /// be `COLOR_EDITOR_H` tall. Presets keep the alpha. Returns whether the color changed.
    pub fn color_editor(&self, r: Rect, color: &mut Color) -> bool {
        const SV_H: f32 = 110.0;
        const HUE_H: f32 = 10.0;
        const ALPHA_H: f32 = 10.0;
        const PRESET_H: f32 = 14.0;
        const GAP: f32 = 8.0;
        let p = self.pal();

        let key = color as *const Color as usize;
        let mut pickers = PICKERS.lock().unwrap_or_else(|e| e.into_inner());
        let (last, hsva) = pickers.entry(key).or_insert((*color, color.to_hsva()));
        // Changed from elsewhere, e.g. a configuration was loaded or a preset picked
        if *last != *color {
            (*last, *hsva) = (*color, color.to_hsva());
        }
        let mut changed = false;

        // Saturation and value
        let sv_r = Rect::new(r.x, r.y, r.w, SV_H);
        if let Some(s) = self.alloc(sv_r) {
            if self.held(&s, s.b) {
                let (mx, my) = self.mouse();
                hsva[1] = ((mx - s.b.x) / (s.b.w - 1.0)).clamp(0.0, 1.0);
                hsva[2] = 1.0 - ((my - s.b.y) / (s.b.h - 1.0)).clamp(0.0, 1.0);
                changed = true;
            }
            let white = Color::WHITE.fade(self.opacity()).into();
            let black = BLACK.fade(self.opacity()).into();
            let clear = Color::TRANSPARENT.into();
            let hue: Color = Color::from_hsv(hsva[0], 1.0, 1.0).fade(self.opacity());
            unsafe {
                nk_fill_rect_multi_color(self.canvas(), s.b, white, hue.into(), hue.into(), white);
                nk_fill_rect_multi_color(self.canvas(), s.b, clear, clear, black, black);
            }
            let x = s.b.x + hsva[1] * s.b.w;
            let y = s.b.y + (1.0 - hsva[2]) * s.b.h;
            unsafe {
                let mark = nr(x - 5.0, y - 5.0, 10.0, 10.0);
                nk_stroke_circle(self.canvas(), mark, 2.0, Color::rgba(0, 0, 0, 150).into());
                nk_stroke_circle(self.canvas(), mark, 1.0, Color::WHITE.into());
            }
        }

        // Hue
        let hue_r = Rect::new(r.x, r.y + SV_H + GAP, r.w, HUE_H);
        if let Some(s) = self.alloc(hue_r) {
            if self.held(&s, s.b) {
                let (mx, _) = self.mouse();
                hsva[0] = ((mx - s.b.x) / (s.b.w - 1.0)).clamp(0.0, 0.999);
                // A grey would stay grey, give it some color
                if hsva[1] < 0.05 {
                    hsva[1] = 0.75;
                }
                if hsva[2] < 0.05 {
                    hsva[2] = 0.9;
                }
                changed = true;
            }
            const HUES: [u32; 7] = [
                0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000,
            ];
            let seg = s.b.w / 6.0;
            for i in 0..6 {
                let (a, b): (Color, Color) = (Color::hex(HUES[i]), Color::hex(HUES[i + 1]));
                let x0 = (s.b.x + i as f32 * seg).floor();
                let x1 = if i == 5 {
                    s.b.x + s.b.w
                } else {
                    (s.b.x + (i + 1) as f32 * seg).floor() + 1.0
                };
                let rr = nr(x0, s.b.y, x1 - x0, s.b.h);
                unsafe {
                    nk_fill_rect_multi_color(
                        self.canvas(),
                        rr,
                        a.into(),
                        b.into(),
                        b.into(),
                        a.into(),
                    );
                }
            }
            self.bar_mark(s.b, hsva[0]);
        }

        if changed {
            let alpha = color.a;
            let c = unsafe { nk_hsva_colorfv(hsva.as_ptr()) };
            let new = Color {
                a: alpha,
                ..Color::from_f32(c.r, c.g, c.b, 1.0)
            };
            *last = new;
            *color = new;
        }

        // Alpha, from clear to opaque over a checkerboard
        let alpha_r = Rect::new(r.x, hue_r.y + HUE_H + GAP, r.w, ALPHA_H);
        if let Some(s) = self.alloc(alpha_r) {
            if self.held(&s, s.b) {
                let (mx, _) = self.mouse();
                let share = ((mx - s.b.x) / (s.b.w - 1.0)).clamp(0.0, 1.0);
                color.a = (share * 255.0).round() as u8;
                *last = *color;
                changed = true;
            }
            const CHECKER: f32 = ALPHA_H / 2.0;
            self.fill_at(s.b, 0.0, Color::hex(0x999999));
            for i in 0..(s.b.w / CHECKER).ceil() as usize {
                let x = i as f32 * CHECKER;
                let y = (i % 2) as f32 * CHECKER;
                let square = nr(s.b.x + x, s.b.y + y, CHECKER.min(s.b.w - x), CHECKER);
                self.fill_at(square, 0.0, Color::hex(0x666666));
            }
            let solid = color.opaque().fade(self.opacity());
            let clear = Color { a: 0, ..solid }.into();
            let solid = solid.into();
            unsafe { nk_fill_rect_multi_color(self.canvas(), s.b, clear, solid, solid, clear) };
            self.bar_mark(s.b, color.a as f32 / 255.0);
        }
        drop(pickers);

        // Presets, 6 to a row
        let top = alpha_r.y + ALPHA_H + GAP;
        let w = ((r.w - 5.0 * 4.0) / 6.0).floor();
        for (i, &preset) in PRESETS.iter().enumerate() {
            let (col, row) = (i % 6, i / 6);
            let pr = Rect::new(
                r.x + col as f32 * (w + 4.0),
                top + row as f32 * (PRESET_H + 4.0),
                if col == 5 { r.w - 5.0 * (w + 4.0) } else { w },
                PRESET_H,
            );
            let Some(s) = self.alloc(pr) else {
                continue;
            };
            let c = Color::hex(preset);
            self.fill_at(s.b, 2.0, c);
            let same = color.opaque() == c;
            let border = if same || self.hovered(&s) {
                p.text
            } else {
                Color::rgba(0, 0, 0, 100)
            };
            self.stroke_at(s.b, 2.0, border);
            if self.clicked(&s) {
                *color = Color { a: color.a, ..c };
                changed = true;
            }
        }
        changed
    }

    /// Marks `share` of the way along a color editor bar
    fn bar_mark(&self, bar: nk_rect, share: f32) {
        let x = (bar.x + share * bar.w).round();
        let mark = nr(x - 2.0, bar.y - 2.0, 4.0, bar.h + 4.0);
        self.fill_at(
            nr(mark.x - 1.0, mark.y - 1.0, mark.w + 2.0, mark.h + 2.0),
            1.0,
            Color::rgba(0, 0, 0, 150),
        );
        self.fill_at(mark, 1.0, Color::WHITE);
    }
}

impl Color {
    pub(crate) fn from_hsv(h: f32, s: f32, v: f32) -> Color {
        let c = unsafe { nuklear_sys::nk_hsv_f(h, s, v) };
        Color::rgba(c.r, c.g, c.b, 255)
    }

    /// `#RRGGBBAA`
    pub fn hex_string(&self) -> String {
        format!("{self}").to_uppercase()
    }
}

/// Height `color_editor` needs
pub const COLOR_EDITOR_H: f32 = 110.0 + 3.0 * 8.0 + 2.0 * 10.0 + 14.0 * 2.0 + 4.0;
