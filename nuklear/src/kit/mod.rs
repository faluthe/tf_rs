//! Widgets for the menu, drawn on the canvas instead of with nuklear's own widgets so they can
//! match the menu's design: cards, checkbox rows, compact sliders, swatches, key buttons,
//! multi-check dropdowns, the sidebar and floating popups.
//!
//! Everything is placed inside a free layout space (`space_begin`), with rects relative to
//! the space's top left. Widgets dim and stop taking input between `fade_push` and
//! `fade_pop`.

use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use nuklear_sys::{
    SDL_GetScancodeName, SDL_Scancode, nk_buttons_NK_BUTTON_LEFT, nk_combo_begin_label,
    nk_combo_end, nk_draw_image, nk_draw_text, nk_edit_string_zero_terminated,
    nk_fill_rect, nk_fill_rect_multi_color, nk_filter_default, nk_group_end,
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

// Plain statics, not thread locals: a thread local that needs dropping keeps the library loaded
// after dlclose until its thread exits, and the render thread never does
static FADES: Mutex<Vec<Fade>> = Mutex::new(Vec::new());
/// Window and buffer of the text field being typed in
static FOCUSED_EDIT: Mutex<Option<(usize, usize)>> = Mutex::new(None);
/// Whether that field was drawn in the window being built
static FOCUSED_DRAWN: AtomicBool = AtomicBool::new(false);
/// Screen bounds of the last widget placed
static LAST: Mutex<Rect> = Mutex::new(Rect::new(0.0, 0.0, 0.0, 0.0));

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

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

    /// Dim everything drawn until `fade_pop` to `opacity`, multiplied with fades already pushed.
    /// With `disable` the widgets also stop taking input.
    pub fn fade_push(&self, opacity: f32, disable: bool) {
        lock(&FADES).push((opacity, disable));
        self.sync_disabled();
    }

    pub fn fade_pop(&self) {
        lock(&FADES).pop();
        self.sync_disabled();
    }

    fn opacity(&self) -> f32 {
        lock(&FADES).iter().map(|(o, _)| o).product()
    }

    fn disabled(&self) -> bool {
        lock(&FADES).iter().any(|(_, d)| *d)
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
            *lock(&LAST) = b.into();
            (state != nk_widget_layout_states_NK_WIDGET_INVALID).then_some(Slot { b, state })
        }
    }

    /// Put the next nuklear widget or group, e.g. a scroll group, at `r`
    pub fn place(&self, r: Rect) {
        unsafe { nk_layout_space_push(self.context.nk_ctx, r.into()) }
    }

    /// Screen bounds of the last widget placed, e.g. to keep a popup under its opener
    pub fn last_bounds(&self) -> Rect {
        *lock(&LAST)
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
}

mod controls;
mod draw;
mod window;

pub use controls::COLOR_EDITOR_H;
