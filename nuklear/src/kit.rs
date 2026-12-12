//! Widgets for the menu, drawn on the canvas instead of with nuklear's own widgets so they can
//! match the menu's design: cards, checkbox rows, compact sliders, swatches, key buttons,
//! multi-check dropdowns, the sidebar and floating popups.
//!
//! Everything is placed inside a free layout space (`space_begin`), with rects relative to
//! the space's top left. Widgets dim and stop taking input between `fade_push` and
//! `fade_pop`.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{CStr, CString},
    sync::{LazyLock, Mutex},
};

use nuklear_sys::{
    SDL_GetScancodeName, SDL_Scancode, nk_buttons_NK_BUTTON_LEFT, nk_combo_begin_label,
    nk_combo_end, nk_draw_image, nk_draw_text, nk_edit_string_zero_terminated,
    nk_fill_rect, nk_fill_rect_multi_color, nk_filter_default, nk_group_begin, nk_group_end,
    nk_hsva_colorfv, nk_input, nk_input_has_mouse_click_down_in_rect, nk_input_is_mouse_hovering_rect,
    nk_input_mouse_clicked, nk_layout_space_begin, nk_layout_space_end, nk_layout_space_push,
    nk_layout_format_NK_STATIC, nk_push_scissor, nk_rect, nk_scroll, nk_selectable_label,
    nk_stroke_circle, nk_stroke_line, nk_stroke_rect, nk_style_item_color, nk_style_item_hide,
    nk_symbol_type_NK_SYMBOL_NONE, nk_text_alignment_NK_TEXT_LEFT, nk_user_font, nk_vec2, nk_widget,
    nk_widget_disable_begin, nk_widget_disable_end, nk_widget_layout_states,
    nk_widget_layout_states_NK_WIDGET_INVALID, nk_widget_layout_states_NK_WIDGET_VALID,
    nk_window_find, nk_window_flags_NK_WINDOW_HIDDEN, nk_window_flags_NK_WINDOW_ROM,
    nk_window_get_canvas, nk_group_scrolled_begin, nk_edit_types_NK_EDIT_FIELD,
    nk_command_buffer,
};

use crate::{
    Icon, Nuklear, Rect, Scroll,
    context::TextFont,
    flags::PanelFlags,
    style::{Color, Palette},
};

/// Sizes shared by the widgets and the code laying them out
pub mod metrics {
    /// Height of a setting row
    pub const ROW_H: f32 = 22.0;
    /// Space between setting rows
    pub const ROW_GAP: f32 = 2.0;
    /// Height of a card's header
    pub const CARD_HEADER: f32 = 28.0;
    /// Space between a card's edge and its rows
    pub const CARD_PAD_X: f32 = 10.0;
    pub const CARD_PAD_TOP: f32 = 5.0;
    pub const CARD_PAD_BOTTOM: f32 = 7.0;
    /// Top of a card's first row below the card's top edge
    pub const CARD_BODY_Y: f32 = 1.0 + CARD_HEADER + 1.0 + CARD_PAD_TOP;
    /// Card height besides its rows
    pub const CARD_CHROME_H: f32 = CARD_BODY_Y + CARD_PAD_BOTTOM + 1.0;
    /// Space between cards and between columns
    pub const GAP: f32 = 10.0;
    /// Space between the parts of a row
    pub const ITEM_GAP: f32 = 8.0;
    /// Indent of a row that depends on the one above it
    pub const DEP_INDENT: f32 = 21.0;
    pub const CHECK: f32 = 13.0;
    pub const SWATCH_W: f32 = 22.0;
    pub const SWATCH_H: f32 = 12.0;
    pub const SLIDER_W: f32 = 130.0;
    pub const VALUE_W: f32 = 58.0;
    pub const SELECT_W: f32 = 140.0;
    pub const FIELD_H: f32 = 20.0;
    pub const KEY_H: f32 = 18.0;
    pub const KEY_MIN_W: f32 = 44.0;
    /// Inner padding of a popup
    pub const POPUP_PAD: f32 = 8.0;
    /// Room around a popup for its shadow
    pub const POPUP_SHADOW: f32 = 12.0;
}

use metrics::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Where a popup sits against the widget that opened it
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PopupAlign {
    /// Under it, right edges lined up
    Right,
    /// Under it, left edges lined up
    Left,
}

/// Splits a rect into parts from either end, `ITEM_GAP` apart
#[derive(Clone, Copy)]
pub struct Strip {
    left: f32,
    right: f32,
    y: f32,
    h: f32,
}

impl Strip {
    pub fn new(r: Rect) -> Self {
        Strip {
            left: r.x,
            right: r.x + r.w,
            y: r.y,
            h: r.h,
        }
    }

    pub fn right(&mut self, w: f32) -> Rect {
        let r = Rect {
            x: self.right - w,
            y: self.y,
            w,
            h: self.h,
        };
        self.right -= w + ITEM_GAP;
        r
    }

    pub fn left(&mut self, w: f32) -> Rect {
        let r = Rect {
            x: self.left,
            y: self.y,
            w,
            h: self.h,
        };
        self.left += w + ITEM_GAP;
        r
    }

    /// What's left between the parts taken
    pub fn rest(&self) -> Rect {
        Rect {
            x: self.left,
            y: self.y,
            w: (self.right - self.left).max(0.0),
            h: self.h,
        }
    }
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    /// Same center, `w` x `h`
    pub fn centered(self, w: f32, h: f32) -> Rect {
        Rect {
            x: (self.x + (self.w - w) / 2.0).round(),
            y: (self.y + (self.h - h) / 2.0).round(),
            w,
            h,
        }
    }

    /// Vertically centered, `h` tall
    pub fn mid_h(self, h: f32) -> Rect {
        Rect {
            y: (self.y + (self.h - h) / 2.0).round(),
            h,
            ..self
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn shrink(self, by: f32) -> Rect {
        Rect {
            x: self.x + by,
            y: self.y + by,
            w: self.w - 2.0 * by,
            h: self.h - 2.0 * by,
        }
    }
}

/// Fade stack entry: opacity, and whether input is off
type Fade = (f32, bool);

thread_local! {
    static FADES: RefCell<Vec<Fade>> = const { RefCell::new(Vec::new()) };
    /// Window and buffer of the text field being typed in
    static FOCUSED_EDIT: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
    /// Whether that field was drawn in the window being built
    static FOCUSED_DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Screen bounds of the last widget placed
    static LAST: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)) };
}

/// Hue, saturation, value and alpha for each color being edited, keyed by its address, plus the
/// color they last produced. Kept here because greys can't be converted back to their hue.
static PICKERS: LazyLock<Mutex<HashMap<usize, (Color, [f32; 4])>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Colors offered under the picker
const PRESETS: [u32; 12] = [
    0xe05252, 0xe0884a, 0xd9c24a, 0x7fc45a, 0x4ac4a0, 0x4aa8e0, 0x5b6ee0, 0xa05be0, 0xe05bb4,
    0xffffff, 0x9aa0a6, 0x2a2a2a,
];

const BLACK: Color = Color::rgba(0, 0, 0, 255);

/// `nk_rect` without the FFI call
const fn nr(x: f32, y: f32, w: f32, h: f32) -> nk_rect {
    nk_rect { x, y, w, h }
}

/// A widget slot that is at least partly visible
struct Slot {
    /// Screen bounds
    b: nk_rect,
    state: nk_widget_layout_states,
}

impl Nuklear {
    fn pal(&self) -> Palette {
        self.palette().unwrap_or(crate::style::FALLBACK_PALETTE)
    }

    // ---- Fading --------------------------------------------------------------------------

    /// Dim everything drawn until `fade_pop` to `opacity`, multiplied with fades already pushed.
    /// With `disable` the widgets also stop taking input.
    pub fn fade_push(&self, opacity: f32, disable: bool) {
        FADES.with_borrow_mut(|f| f.push((opacity, disable)));
        self.sync_disabled();
    }

    pub fn fade_pop(&self) {
        FADES.with_borrow_mut(|f| f.pop());
        self.sync_disabled();
    }

    fn opacity(&self) -> f32 {
        FADES.with_borrow(|f| f.iter().map(|(o, _)| o).product())
    }

    fn disabled(&self) -> bool {
        FADES.with_borrow(|f| f.iter().any(|(_, d)| *d))
    }

    /// Turn nuklear's own disabled state on or off to match the fade stack. Only its input
    /// blocking is used, its darkening is undone since the kit draws with real opacity.
    fn sync_disabled(&self) {
        let ctx = self.context.nk_ctx;
        unsafe {
            if (*ctx).current.is_null() {
                return;
            }
            if self.disabled() {
                nk_widget_disable_begin(ctx);
                let s = &mut (*ctx).style;
                s.text.color_factor = 1.0;
                s.combo.color_factor = 1.0;
                s.combo.button.color_factor_text = 1.0;
                s.combo.button.color_factor_background = 1.0;
                s.selectable.color_factor = 1.0;
                s.edit.color_factor = 1.0;
                s.button.color_factor_text = 1.0;
                s.button.color_factor_background = 1.0;
            } else {
                nk_widget_disable_end(ctx);
            }
        }
    }

    // ---- Layout --------------------------------------------------------------------------

    /// Start a free layout space `height` tall filling the current panel's width, which is
    /// returned. Rects passed to the kit's widgets are relative to its top left.
    pub fn space_begin(&self, height: f32) -> f32 {
        let ctx = self.context.nk_ctx;
        unsafe {
            nk_layout_space_begin(ctx, nk_layout_format_NK_STATIC, height, i32::MAX);
            (*(*(*ctx).current).layout).bounds.w
        }
    }

    pub fn space_end(&self) {
        unsafe { nk_layout_space_end(self.context.nk_ctx) }
    }

    /// Place the next widget at `r` and allocate it, None if it's scrolled out of view
    fn alloc(&self, r: Rect) -> Option<Slot> {
        let ctx = self.context.nk_ctx;
        unsafe {
            nk_layout_space_push(ctx, r.into());
            let mut b = nr(0.0, 0.0, 0.0, 0.0);
            let state = nk_widget(&mut b, ctx);
            LAST.set(b.into());
            (state != nk_widget_layout_states_NK_WIDGET_INVALID).then_some(Slot { b, state })
        }
    }

    /// Put the next nuklear widget or group, e.g. a scroll group, at `r`
    pub fn place(&self, r: Rect) {
        unsafe { nk_layout_space_push(self.context.nk_ctx, r.into()) }
    }

    /// Screen bounds of the last widget placed, e.g. to keep a popup under its opener
    pub fn last_bounds(&self) -> Rect {
        LAST.get()
    }

    /// Input for a slot, None while it's disabled, under another window or the mouse is off
    /// its visible part
    fn input(&self, slot: &Slot) -> Option<&nk_input> {
        let ctx = self.context.nk_ctx;
        unsafe {
            let win = (*ctx).current;
            let rom = (*win).flags & nk_window_flags_NK_WINDOW_ROM != 0
                || (*(*win).layout).flags & nk_window_flags_NK_WINDOW_ROM != 0;
            (slot.state == nk_widget_layout_states_NK_WIDGET_VALID && !rom)
                .then(|| &(*ctx).input)
        }
    }

    fn hovered(&self, slot: &Slot) -> bool {
        self.input(slot)
            .is_some_and(|i| unsafe { nk_input_is_mouse_hovering_rect(i, slot.b) != 0 })
    }

    /// Pressed and released inside the slot
    fn clicked(&self, slot: &Slot) -> bool {
        self.input(slot).is_some_and(|i| unsafe {
            nk_input_mouse_clicked(i, nk_buttons_NK_BUTTON_LEFT, slot.b) != 0
        })
    }

    /// Left button held after being pressed inside `r`, wherever the mouse is now. Nuklear
    /// marks a widget read only while the mouse is off it, which a drag doesn't care about.
    fn held(&self, slot: &Slot, r: nk_rect) -> bool {
        let ctx = self.context.nk_ctx;
        unsafe {
            let win = (*ctx).current;
            let rom = (*win).flags & nk_window_flags_NK_WINDOW_ROM != 0
                || (*(*win).layout).flags & nk_window_flags_NK_WINDOW_ROM != 0;
            let live = slot.state == nk_widget_layout_states_NK_WIDGET_VALID
                || slot.state == nuklear_sys::nk_widget_layout_states_NK_WIDGET_ROM;
            live && !rom
                && nk_input_has_mouse_click_down_in_rect(
                    &(*ctx).input,
                    nk_buttons_NK_BUTTON_LEFT,
                    r,
                    1,
                ) != 0
        }
    }

    fn mouse(&self) -> (f32, f32) {
        unsafe {
            let m = (*self.context.nk_ctx).input.mouse.pos;
            (m.x, m.y)
        }
    }

    // ---- Drawing primitives, in screen space ---------------------------------------------

    fn canvas(&self) -> *mut nk_command_buffer {
        unsafe { nk_window_get_canvas(self.context.nk_ctx) }
    }

    fn fill_at(&self, r: nk_rect, rounding: f32, c: Color) {
        let c = c.fade(self.opacity());
        if c.a > 0 {
            unsafe { nk_fill_rect(self.canvas(), r, rounding, c.into()) }
        }
    }

    fn stroke_at(&self, r: nk_rect, rounding: f32, c: Color) {
        let c = c.fade(self.opacity());
        if c.a > 0 {
            // Inset half a pixel so the 1px line lands on whole pixels
            let r = nr(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
            unsafe { nk_stroke_rect(self.canvas(), r, rounding, 1.0, c.into()) }
        }
    }

    fn line_at(&self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, c: Color) {
        let c = c.fade(self.opacity());
        unsafe { nk_stroke_line(self.canvas(), x0, y0, x1, y1, thickness, c.into()) }
    }

    fn icon_at(&self, icon: Icon, x: f32, y: f32, c: Color) {
        if let Some(img) = self.context.icon(icon) {
            let s = icon.size() as f32;
            let r = nr(x.round(), y.round(), s, s);
            unsafe { nk_draw_image(self.canvas(), r, &img, c.fade(self.opacity()).into()) }
        }
    }

    /// `icon` centered in `r`
    fn icon_in(&self, icon: Icon, r: nk_rect, c: Color) {
        let s = icon.size() as f32;
        self.icon_at(icon, r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, c);
    }

    fn font(&self, font: TextFont) -> *const nk_user_font {
        self.context.text_font(font)
    }

    fn font_h(&self, font: TextFont) -> f32 {
        unsafe { (*self.font(font)).height }
    }

    /// Width of `text` in pixels in `font`
    pub fn text_width(&self, text: &str, font: TextFont) -> f32 {
        let f = self.font(font);
        unsafe {
            match (*f).width {
                Some(width) => width(
                    (*f).userdata,
                    (*f).height,
                    text.as_ptr() as *const _,
                    text.len() as i32,
                ),
                None => 0.0,
            }
        }
    }

    /// Longest start of `text` that fits in `w`, with "..." when cut
    fn fit(&self, text: &str, w: f32, font: TextFont) -> String {
        if self.text_width(text, font) <= w {
            return text.to_string();
        }
        let dots = self.text_width("...", font);
        let mut end = text.len();
        while end > 0 {
            end -= 1;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            if self.text_width(&text[..end], font) + dots <= w {
                break;
            }
        }
        format!("{}...", text[..end].trim_end())
    }

    /// One line of text vertically centered in `r`, cut with "..." if it doesn't fit
    fn text_at(&self, r: nk_rect, text: &str, font: TextFont, c: Color, align: Align) {
        let text = self.fit(text, r.w, font);
        let w = self.text_width(&text, font);
        let h = self.font_h(font);
        let x = match align {
            Align::Left => r.x,
            Align::Center => r.x + (r.w - w) / 2.0,
            Align::Right => r.x + r.w - w,
        };
        let y = r.y + (r.h - h) / 2.0;
        let c = c.fade(self.opacity());
        unsafe {
            nk_draw_text(
                self.canvas(),
                nr(x.round(), y.round(), w + 1.0, h),
                text.as_ptr() as *const _,
                text.len() as i32,
                self.font(font),
                Color::TRANSPARENT.into(),
                c.into(),
            );
        }
    }

    /// Text with `spacing` extra pixels after each character, vertically centered in `r`
    fn spaced_text_at(&self, r: nk_rect, text: &str, font: TextFont, c: Color, spacing: f32) {
        let h = self.font_h(font);
        let y = (r.y + (r.h - h) / 2.0).round();
        let c = c.fade(self.opacity());
        let mut x = r.x;
        let mut buf = [0u8; 4];
        for ch in text.chars() {
            let s = ch.encode_utf8(&mut buf);
            let w = self.text_width(s, font);
            unsafe {
                nk_draw_text(
                    self.canvas(),
                    nr(x, y, w + 1.0, h),
                    s.as_ptr() as *const _,
                    s.len() as i32,
                    self.font(font),
                    Color::TRANSPARENT.into(),
                    c.into(),
                );
            }
            x += w + spacing;
        }
    }

    /// Width of `text` drawn by `spaced_text`
    pub fn spaced_text_width(&self, text: &str, font: TextFont, spacing: f32) -> f32 {
        let mut buf = [0u8; 4];
        text.chars()
            .map(|ch| self.text_width(ch.encode_utf8(&mut buf), font) + spacing)
            .sum::<f32>()
            - spacing
    }

    // ---- Decoration ----------------------------------------------------------------------

    /// Fill and/or outline `r`
    pub fn draw_rect(&self, r: Rect, rounding: f32, fill: Option<Color>, border: Option<Color>) {
        if let Some(s) = self.alloc(r) {
            if let Some(c) = fill {
                self.fill_at(s.b, rounding, c);
            }
            if let Some(c) = border {
                self.stroke_at(s.b, rounding, c);
            }
        }
    }

    /// One line of text vertically centered in `r`, cut with "..." if it doesn't fit
    pub fn text(&self, r: Rect, text: &str, font: TextFont, color: Color, align: Align) {
        if let Some(s) = self.alloc(r) {
            self.text_at(s.b, text, font, color, align);
        }
    }

    /// Text with extra space between its characters, vertically centered in `r`
    pub fn spaced_text(&self, r: Rect, text: &str, font: TextFont, color: Color, spacing: f32) {
        if let Some(s) = self.alloc(r) {
            self.spaced_text_at(s.b, text, font, color, spacing);
        }
    }

    pub fn icon(&self, r: Rect, icon: Icon, color: Color) {
        if let Some(s) = self.alloc(r) {
            self.icon_in(icon, s.b, color);
        }
    }

    // ---- Controls ------------------------------------------------------------------------

    /// The square of a checkbox at `b`
    fn draw_box(&self, b: nk_rect, on: bool, hovered: bool) {
        let p = self.pal();
        let b = nr(b.x.round(), b.y.round(), CHECK, CHECK);
        if on {
            self.fill_at(b, 2.0, p.accent);
            self.icon_in(Icon::Check, b, p.bg);
        } else {
            self.fill_at(b, 2.0, p.widget);
            self.stroke_at(b, 2.0, if hovered { p.text_dim } else { p.control_border() });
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
        self.fill_at(
            nr(track.x, track.y, cx - track.x, track.h),
            2.0,
            p.accent,
        );
        let thumb_y = (s.b.y + (s.b.h - THUMB) / 2.0).round();
        let thumb_c = if self.held(&s, s.b) || self.hovered(&s) {
            p.accent_hover
        } else {
            p.accent
        };
        self.fill_at(
            nr(cx - THUMB / 2.0, thumb_y, THUMB, THUMB),
            2.0,
            thumb_c,
        );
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
            if hovered || open { p.accent } else { p.text_dim },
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
            LAST.set(bounds.into());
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
                    if nk_selectable_label(ctx, label.as_ptr(), nk_text_alignment_NK_TEXT_LEFT, &mut on)
                        != 0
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
        let w = 6.0 + Icon::Keyboard.size() as f32 + 4.0 + self.text_width(text, TextFont::Small) + 6.0;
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
        let fg = if count > 0 || hovered { p.text } else { p.text_dim };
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
            if hovered || open { p.accent } else { p.text_dim },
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
        let c = if self.hovered(&s) { p.accent } else { p.text_dim };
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
            let bg = if bare { nk_style_item_hide() } else { nk_style_item_color(p.widget.into()) };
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
            let focused = FOCUSED_EDIT.get() == Some(key) && (*win).edit.active != 0;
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
                FOCUSED_EDIT.set(Some(key));
                FOCUSED_DRAWN.set(true);
            } else if FOCUSED_EDIT.get() == Some(key) {
                FOCUSED_EDIT.set(None);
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
        let fg = if active || hovered { p.text } else { p.text_dim };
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
        let fg = if active || hovered { p.text } else { p.text_dim };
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
        let fg = if selected || hovered { p.text } else { p.text_dim };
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
        let header = Rect::new(r.x + CARD_PAD_X, r.y + 1.0, r.w - 2.0 * CARD_PAD_X, CARD_HEADER);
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

    /// Saturation/value square, hue bar and presets for `color` filling `r`, which must be
    /// `COLOR_EDITOR_H` tall. Alpha is kept as it is. Returns whether the color changed.
    pub fn color_editor(&self, r: Rect, color: &mut Color) -> bool {
        const SV_H: f32 = 110.0;
        const HUE_H: f32 = 10.0;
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
                let x1 = if i == 5 { s.b.x + s.b.w } else { (s.b.x + (i + 1) as f32 * seg).floor() + 1.0 };
                let rr = nr(x0, s.b.y, x1 - x0, s.b.h);
                unsafe {
                    nk_fill_rect_multi_color(self.canvas(), rr, a.into(), b.into(), b.into(), a.into());
                }
            }
            let x = (s.b.x + hsva[0] * s.b.w).round();
            let mark = nr(x - 2.0, s.b.y - 2.0, 4.0, s.b.h + 4.0);
            self.fill_at(nr(mark.x - 1.0, mark.y - 1.0, mark.w + 2.0, mark.h + 2.0), 1.0, Color::rgba(0, 0, 0, 150));
            self.fill_at(mark, 1.0, Color::WHITE);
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
        drop(pickers);

        // Presets, 6 to a row
        let top = r.y + SV_H + GAP + HUE_H + GAP;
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

    // ---- Popups --------------------------------------------------------------------------

    /// Begin a floating popup `w` x `h` as its own window called `name`, under `anchor` (screen
    /// space) and lined up with it per `align`, or above it when there's no room below in
    /// `container`. Returns the popup's content area relative to the popup's layout space, call
    /// `popup_end` either way.
    pub fn popup_begin(
        &self,
        name: &str,
        anchor: Rect,
        w: f32,
        h: f32,
        align: PopupAlign,
        container: Rect,
    ) -> Option<Rect> {
        let mut x = match align {
            PopupAlign::Right => anchor.x + anchor.w - w,
            PopupAlign::Left => anchor.x,
        };
        x = x.min(container.x + container.w - w - 8.0).max(container.x + 8.0);
        let mut y = anchor.y + anchor.h + 4.0;
        if y + h > container.y + container.h - 8.0 {
            y = anchor.y - h - 4.0;
        }
        let window = Rect::new(
            (x - POPUP_SHADOW).round(),
            (y - POPUP_SHADOW).round(),
            w + 2.0 * POPUP_SHADOW,
            h + 2.0 * POPUP_SHADOW,
        );

        let ctx = self.context.nk_ctx;
        unsafe {
            let s = &mut (*ctx).style.window;
            nuklear_sys::nk_style_push_vec2(ctx, &mut s.padding, nk_vec2(0.0, 0.0));
            nuklear_sys::nk_style_push_vec2(ctx, &mut s.spacing, nk_vec2(0.0, 0.0));
            nuklear_sys::nk_style_push_float(ctx, &mut s.border, 0.0);
        }
        let open = self.begin_bg(
            name,
            PanelFlags::NO_SCROLLBAR,
            window,
            Color::TRANSPARENT,
        );
        if !open {
            return None;
        }
        let p = self.pal();
        self.space_begin(window.h);
        let b = Rect::new(POPUP_SHADOW, POPUP_SHADOW, w, h);
        // Soft shadow, offset down
        for i in 0..6 {
            let grow = 2.0 + i as f32 * 2.0;
            let sh = Rect::new(b.x - grow + 2.0, b.y - grow + 6.0, b.w + 2.0 * grow - 4.0, b.h + 2.0 * grow - 6.0);
            self.draw_rect(sh, 4.0 + grow, Some(Color::rgba(0, 0, 0, 22)), None);
        }
        self.draw_rect(b, 4.0, Some(p.popup_bg()), Some(p.popup_border()));
        Some(b.shrink(POPUP_PAD))
    }

    pub fn popup_end(&self) {
        let ctx = self.context.nk_ctx;
        self.end();
        unsafe {
            nuklear_sys::nk_style_pop_float(ctx);
            nuklear_sys::nk_style_pop_vec2(ctx);
            nuklear_sys::nk_style_pop_vec2(ctx);
        }
    }

    /// Call before ending a window with text fields. Nuklear drops the focus when the number
    /// of fields in a window changes, e.g. when search results replace a tab, this keeps it
    /// while the focused field is still drawn.
    pub fn keep_edit_focus(&self) {
        let ctx = self.context.nk_ctx;
        unsafe {
            let win = (*ctx).current;
            if !win.is_null()
                && FOCUSED_DRAWN.get()
                && FOCUSED_EDIT.get().is_some_and(|(w, _)| w == win as usize)
            {
                (*win).edit.old = (*win).edit.seq;
            }
        }
        FOCUSED_DRAWN.set(false);
    }

    /// Whether `x, y` is on the window `name` or a dropdown it has open
    pub fn window_contains(&self, name: &str, x: f32, y: f32) -> bool {
        let Ok(name) = CString::new(name) else {
            return false;
        };
        unsafe {
            let win = nk_window_find(self.context.nk_ctx, name.as_ptr());
            if win.is_null() || (*win).flags & nk_window_flags_NK_WINDOW_HIDDEN != 0 {
                return false;
            }
            if Rect::from((*win).bounds).contains(x, y) {
                return true;
            }
            let popup = (*win).popup.win;
            !popup.is_null() && (*win).popup.active != 0 && Rect::from((*popup).bounds).contains(x, y)
        }
    }

    /// Where the left button went down this frame, if it did
    pub fn mouse_pressed_at(&self) -> Option<(f32, f32)> {
        unsafe {
            let b = &(*self.context.nk_ctx).input.mouse.buttons[nk_buttons_NK_BUTTON_LEFT as usize];
            (b.down != 0 && b.clicked != 0).then_some((b.clicked_pos.x, b.clicked_pos.y))
        }
    }

    /// Move the current window with the mouse while the left button is held after being pressed
    /// in `handle` (screen space) but not in `exclude`, like nuklear does with a title bar
    pub fn drag_window(&self, handle: Rect, exclude: Rect) {
        let ctx = self.context.nk_ctx;
        unsafe {
            let win = (*ctx).current;
            if win.is_null() {
                return;
            }
            let input = &mut (*ctx).input;
            let btn = &mut input.mouse.buttons[nk_buttons_NK_BUTTON_LEFT as usize];
            let at = btn.clicked_pos;
            if btn.down == 0
                || btn.clicked != 0
                || !handle.contains(at.x, at.y)
                || exclude.contains(at.x, at.y)
            {
                return;
            }
            // Not when the press landed on a window in front of this one
            let mut iter = (*win).next;
            while !iter.is_null() {
                if (*iter).flags & nk_window_flags_NK_WINDOW_HIDDEN == 0
                    && Rect::from((*iter).bounds).contains(at.x, at.y)
                {
                    return;
                }
                iter = (*iter).next;
            }
            let d = input.mouse.delta;
            (*win).bounds.x += d.x;
            (*win).bounds.y += d.y;
            btn.clicked_pos.x += d.x;
            btn.clicked_pos.y += d.y;
        }
    }

    /// Grip at `r` in the bottom right corner of the current window, dragging it resizes the
    /// window down to `min_w` x `min_h`
    pub fn resize_grip(&self, r: Rect, min_w: f32, min_h: f32) {
        let Some(s) = self.alloc(r) else {
            return;
        };
        let p = self.pal();
        let held = self.held(&s, s.b);
        let c = if held || self.hovered(&s) { p.text_dim } else { p.border };
        let b = s.b;
        unsafe {
            nuklear_sys::nk_fill_triangle(
                self.canvas(),
                b.x + b.w,
                b.y,
                b.x + b.w,
                b.y + b.h,
                b.x,
                b.y + b.h,
                c.fade(self.opacity()).into(),
            );
        }
        if !held {
            return;
        }
        let ctx = self.context.nk_ctx;
        unsafe {
            let win = (*ctx).current;
            let input = &mut (*ctx).input;
            let d = input.mouse.delta;
            let bounds = &mut (*win).bounds;
            let w = (bounds.w + d.x).max(min_w);
            let h = (bounds.h + d.y).max(min_h);
            // Keep the press on the grip as it moves, like nuklear's own scaler
            let btn = &mut input.mouse.buttons[nk_buttons_NK_BUTTON_LEFT as usize];
            btn.clicked_pos.x += w - bounds.w;
            btn.clicked_pos.y += h - bounds.h;
            bounds.w = w;
            bounds.h = h;
        }
    }

    /// Group that scrolls vertically with a thin scrollbar, `padding` from its edges.
    /// `scroll` must stay put until `scroll_group_end`.
    pub fn scroll_group_begin(&self, name: &str, scroll: &mut Scroll, padding: f32) -> bool {
        let ctx = self.context.nk_ctx;
        let p = self.pal();
        unsafe {
            let st = &mut (*ctx).style;
            nuklear_sys::nk_style_push_vec2(ctx, &mut st.window.group_padding, nk_vec2(padding, padding));
            nuklear_sys::nk_style_push_vec2(ctx, &mut st.window.scrollbar_size, nk_vec2(8.0, 8.0));
            nuklear_sys::nk_style_push_float(ctx, &mut st.window.group_border, 0.0);
            nuklear_sys::nk_style_push_style_item(ctx, &mut st.window.fixed_background, nk_style_item_hide());
            let sc = &mut st.scrollv;
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.normal, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.hover, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.active, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.cursor_normal, nk_style_item_color(p.border.into()));
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.cursor_hover, nk_style_item_color(p.text_dim.into()));
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.cursor_active, nk_style_item_color(p.text_dim.into()));
            nuklear_sys::nk_style_push_float(ctx, &mut sc.rounding_cursor, 4.0);
            let name = CString::new(name).unwrap_or_default();
            let open = nk_group_scrolled_begin(
                ctx,
                (scroll as *mut Scroll).cast::<nk_scroll>(),
                name.as_ptr(),
                0,
            ) != 0;
            if !open {
                self.pop_scroll_style();
            }
            open
        }
    }

    pub fn scroll_group_end(&self) {
        unsafe { nk_group_end(self.context.nk_ctx) };
        self.pop_scroll_style();
    }

    fn pop_scroll_style(&self) {
        let ctx = self.context.nk_ctx;
        unsafe {
            nuklear_sys::nk_style_pop_float(ctx);
            for _ in 0..6 {
                nuklear_sys::nk_style_pop_style_item(ctx);
            }
            nuklear_sys::nk_style_pop_style_item(ctx);
            nuklear_sys::nk_style_pop_float(ctx);
            nuklear_sys::nk_style_pop_vec2(ctx);
            nuklear_sys::nk_style_pop_vec2(ctx);
        }
    }

    /// Group without background, border, padding or scrollbar, for placing widgets in a fixed
    /// area
    pub fn plain_group_begin(&self, name: &str) -> bool {
        let ctx = self.context.nk_ctx;
        unsafe {
            let st = &mut (*ctx).style;
            nuklear_sys::nk_style_push_vec2(ctx, &mut st.window.group_padding, nk_vec2(0.0, 0.0));
            nuklear_sys::nk_style_push_float(ctx, &mut st.window.group_border, 0.0);
            nuklear_sys::nk_style_push_style_item(ctx, &mut st.window.fixed_background, nk_style_item_hide());
            let name = CString::new(name).unwrap_or_default();
            let open = nk_group_begin(ctx, name.as_ptr(), PanelFlags::NO_SCROLLBAR.bits()) != 0;
            if !open {
                self.pop_plain_style();
            }
            open
        }
    }

    pub fn plain_group_end(&self) {
        unsafe { nk_group_end(self.context.nk_ctx) };
        self.pop_plain_style();
    }

    fn pop_plain_style(&self) {
        let ctx = self.context.nk_ctx;
        unsafe {
            nuklear_sys::nk_style_pop_style_item(ctx);
            nuklear_sys::nk_style_pop_float(ctx);
            nuklear_sys::nk_style_pop_vec2(ctx);
        }
    }

    /// Window padding and spacing until `pop_window_spacing`, read by `begin` and by rows laid
    /// out inside, so pop after `end`
    pub fn push_window_spacing(&self, padding: f32, spacing: f32) {
        let ctx = self.context.nk_ctx;
        unsafe {
            let s = &mut (*ctx).style.window;
            nuklear_sys::nk_style_push_vec2(ctx, &mut s.padding, nk_vec2(padding, padding));
            nuklear_sys::nk_style_push_vec2(ctx, &mut s.spacing, nk_vec2(spacing, spacing));
        }
    }

    pub fn pop_window_spacing(&self) {
        unsafe {
            nuklear_sys::nk_style_pop_vec2(self.context.nk_ctx);
            nuklear_sys::nk_style_pop_vec2(self.context.nk_ctx);
        }
    }
}

impl Color {
    pub(crate) fn from_hsv(h: f32, s: f32, v: f32) -> Color {
        let c = unsafe { nuklear_sys::nk_hsv_f(h, s, v) };
        Color::rgba(c.r, c.g, c.b, 255)
    }

    /// `#RRGGBB`
    pub fn hex_string(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Height `color_editor` needs
pub const COLOR_EDITOR_H: f32 = 110.0 + 8.0 + 10.0 + 8.0 + 14.0 * 2.0 + 4.0;
