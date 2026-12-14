use std::{
    ffi::CString,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use nuklear_sys::{
    GLEW_OK, SDL_Event, SDL_GL_CreateContext, SDL_GL_GetCurrentContext, SDL_GLContext, SDL_Window,
    glewInit, nk_anti_aliasing_NK_ANTI_ALIASING_ON, nk_begin, nk_bool, nk_button_label,
    nk_buttons_NK_BUTTON_LEFT, nk_checkbox_label, nk_color, nk_combo_begin_label, nk_combo_end,
    nk_context, nk_draw_text, nk_end, nk_fill_rect, nk_flags, nk_font, nk_font_atlas,
    nk_font_atlas_add_from_memory, nk_image, nk_input_begin, nk_input_end,
    nk_input_has_mouse_click_down_in_rect, nk_input_is_key_released,
    nk_input_is_mouse_hovering_rect, nk_label_colored, nk_layout_row_dynamic, nk_rect,
    nk_sdl_font_stash_begin, nk_sdl_font_stash_end, nk_sdl_handle_event, nk_sdl_init,
    nk_sdl_render, nk_selectable_label, nk_spacer, nk_stroke_line, nk_style_item_color,
    nk_style_pop_font, nk_style_push_font, nk_style_set_font, nk_text_alignment_NK_TEXT_CENTERED,
    nk_user_font, nk_vec2, nk_widget_bounds, nk_widget_width, nk_window_flags_NK_WINDOW_HIDDEN,
    nk_window_get_bounds, nk_window_get_canvas, nk_window_get_content_region, nk_window_set_bounds,
};

use crate::{
    icon::Icon,
    style::{
        BRAND_SIZE, Color, FONT_HEADING, FONT_PROGGY, Font, HEADING_SIZE, Palette, TITLE_SIZE,
    },
};

static CONTEXT: OnceLock<Context> = OnceLock::new();
/// Index into `Font::ALL` of the body font last set with `set_font`
static BODY_FONT: AtomicUsize = AtomicUsize::new(0);

/// Fonts the menu draws text in
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextFont {
    /// The configured menu font
    Body,
    /// The configured menu font a size smaller
    Small,
    /// Bold, for card titles
    Title,
    /// Bold, a size up from `Title`, for the menu's name
    Brand,
    /// Monospace at its body size, for the log
    Mono,
}

#[derive(Clone, Copy)]
pub(crate) struct Context {
    pub nk_ctx: *mut nk_context,
    pub og_ctx: SDL_GLContext,
    pub new_ctx: SDL_GLContext,
    /// Indexed like `Font::ALL`
    fonts: [*mut nk_font; Font::ALL.len()],
    /// Indexed like `Font::ALL`, a size smaller
    small_fonts: [*mut nk_font; Font::ALL.len()],
    heading_font: *mut nk_font,
    title_font: *mut nk_font,
    brand_font: *mut nk_font,
    /// Indexed like `Icon::ALL`, None if the icon failed to load
    icons: [Option<nk_image>; Icon::ALL.len()],
}

// TODO: Is this actually thread safe? Pottentially not, trace poll_event and swap_window usage
unsafe impl Sync for Context {}
unsafe impl Send for Context {}

/// Characters baked into the fonts: Latin-1, and punctuation such as › and curly quotes
static GLYPH_RANGES: [nuklear_sys::nk_rune; 5] = [0x0020, 0x00ff, 0x2010, 0x205e, 0];

impl Context {
    pub(crate) fn get_or_init(window: *mut SDL_Window) -> &'static Context {
        CONTEXT.get_or_init(|| unsafe {
            let og_ctx = SDL_GL_GetCurrentContext();
            let new_ctx = SDL_GL_CreateContext(window);

            let err = glewInit();
            if err != GLEW_OK {
                panic!("Failed to initialize GLEW");
            }

            let nk_ctx = nk_sdl_init(window);

            let mut atlas: *mut nk_font_atlas = std::ptr::null_mut();
            nk_sdl_font_stash_begin(&mut atlas);
            // The atlas only reads the TTF data while baking in stash_end, and the slices are
            // static, so handing out a mut pointer to them is fine
            let add = |data: &'static [u8], size: f32| {
                let mut config = nuklear_sys::nk_font_config(size);
                config.range = GLYPH_RANGES.as_ptr();
                nk_font_atlas_add_from_memory(
                    atlas,
                    data.as_ptr() as *mut _,
                    data.len() as _,
                    size,
                    &config,
                )
            };
            // First font added becomes the default
            let fonts = Font::ALL.map(|f| {
                let (data, size, _) = f.data();
                add(data, size)
            });
            let small_fonts = Font::ALL.map(|f| {
                let (data, _, size) = f.data();
                add(data, size)
            });
            let heading_font = add(FONT_HEADING, HEADING_SIZE);
            let title_font = add(FONT_HEADING, TITLE_SIZE);
            let brand_font = add(FONT_PROGGY, BRAND_SIZE);
            nk_sdl_font_stash_end();

            let icons = Icon::ALL.map(Icon::load);

            // Open the first input window so poll_event calls have a valid begin/end block
            nk_input_begin(nk_ctx);

            Context {
                nk_ctx,
                og_ctx,
                new_ctx,
                fonts,
                small_fonts,
                heading_font,
                title_font,
                brand_font,
                icons,
            }
        })
    }

    pub(crate) fn row_dynamic(&self, height: f32, cols: i32) {
        unsafe {
            nk_layout_row_dynamic(self.nk_ctx, height, cols);
        }
    }

    pub(crate) fn colored_label(&self, text: CString, alignment: u32, r: u8, g: u8, b: u8, a: u8) {
        unsafe {
            let color = nk_color { r, g, b, a };
            nk_label_colored(self.nk_ctx, text.as_ptr(), alignment, color);
        }
    }

    pub(crate) fn checkbox_label(&self, text: CString, active: *mut i32) {
        unsafe {
            nk_checkbox_label(self.nk_ctx, text.as_ptr(), active);
        }
    }

    pub(crate) fn button_label(&self, label: CString) -> bool {
        unsafe { nk_button_label(self.nk_ctx, label.as_ptr()) != 0 }
    }

    pub(crate) fn window_get_bounds(&self) -> nk_rect {
        unsafe { nk_window_get_bounds(self.nk_ctx) }
    }

    pub(crate) fn window_get_content_region(&self) -> (f32, f32) {
        unsafe {
            let rect = nk_window_get_content_region(self.nk_ctx);
            (rect.w, rect.h)
        }
    }

    pub(crate) fn selectable_label(&self, label: CString, align: u32, selected: *mut i32) -> bool {
        unsafe { nk_selectable_label(self.nk_ctx, label.as_ptr(), align, selected) != 0 }
    }

    pub(crate) fn input_begin(&self) {
        unsafe {
            nk_input_begin(self.nk_ctx);
        }
    }

    pub(crate) fn input_end(&self) {
        unsafe {
            nk_input_end(self.nk_ctx);
        }
    }

    pub(crate) fn handle_event(event: *mut SDL_Event) -> nk_bool {
        unsafe { nk_sdl_handle_event(event) }
    }

    pub(crate) fn begin(&self, title: CString, bounds: nk_rect, flags: nk_flags) -> nk_bool {
        unsafe { nk_begin(self.nk_ctx, title.as_ptr(), bounds, flags) }
    }

    pub(crate) fn end(&self) {
        unsafe {
            nk_end(self.nk_ctx);
        }
    }

    pub(crate) fn render(&self) {
        const MAX_VERTEX_MEMORY: i32 = 512 * 1024;
        const MAX_ELEMENT_MEMORY: i32 = 128 * 1024;
        unsafe {
            nk_sdl_render(
                nk_anti_aliasing_NK_ANTI_ALIASING_ON,
                MAX_VERTEX_MEMORY,
                MAX_ELEMENT_MEMORY,
            )
        }
    }

    pub(crate) fn _is_key_released(&self, key: u32) -> bool {
        unsafe { nk_input_is_key_released(&(*self.nk_ctx).input, key) != 0 }
    }

    pub(crate) fn combo_begin_label(&self, label: CString) -> bool {
        unsafe {
            nk_combo_begin_label(
                self.nk_ctx,
                label.as_ptr(),
                nk_vec2(nk_widget_width(self.nk_ctx), 300.0),
            ) != 0
        }
    }

    /// Bounds of the next widget slot, without consuming it
    pub(crate) fn widget_bounds(&self) -> nk_rect {
        unsafe { nk_widget_bounds(self.nk_ctx) }
    }

    /// Small chevron in the arrow slot of the combo whose header was at `header`. Palettes turn
    /// nuklear's own triangle off, so this draws the arrow instead.
    pub(crate) fn combo_chevron(&self, header: nk_rect, p: &Palette) {
        const HALF_W: f32 = 4.0;
        const HALF_H: f32 = 2.0;
        unsafe {
            let ctx = self.nk_ctx;
            let c = &(*ctx).style.combo;
            let button_w = header.h - 2.0 * c.button_padding.y;
            let button_x = header.x + header.w - header.h - c.button_padding.x;
            let cx = (button_x + button_w / 2.0).round();
            let cy = (header.y + header.h / 2.0).round();
            let hovered = nk_input_is_mouse_hovering_rect(&(*ctx).input, header) != 0;
            let color = if hovered { p.accent } else { p.text_dim };

            let canvas = nk_window_get_canvas(ctx);
            let (left, tip, right) = (
                (cx - HALF_W, cy - HALF_H),
                (cx, cy + HALF_H),
                (cx + HALF_W, cy - HALF_H),
            );
            for (a, b) in [(left, tip), (tip, right)] {
                nk_stroke_line(canvas, a.0, a.1, b.0, b.1, 1.5, color.into());
            }
        }
    }

    pub(crate) fn combo_end(&self) {
        unsafe {
            nk_combo_end(self.nk_ctx);
        }
    }

    pub(crate) fn window_set_bounds(&self, title: CString, bounds: nk_rect) {
        unsafe {
            nk_window_set_bounds(self.nk_ctx, title.as_ptr(), bounds);
        }
    }

    pub(crate) fn set_font(&self, font: Font) {
        let idx = Font::ALL.iter().position(|f| *f == font).unwrap_or(0);
        BODY_FONT.store(idx, Ordering::Relaxed);
        unsafe {
            nk_style_set_font(self.nk_ctx, &(*self.fonts[idx]).handle);
        }
    }

    pub(crate) fn push_font_handle(&self, font: *const nk_user_font) {
        unsafe {
            nk_style_push_font(self.nk_ctx, font);
        }
    }

    pub(crate) fn pop_font(&self) {
        unsafe {
            nk_style_pop_font(self.nk_ctx);
        }
    }

    pub(crate) fn apply_palette(&self, palette: &Palette) {
        palette.apply(self.nk_ctx);
    }

    /// One tab of a horizontal tab bar, the active tab is underlined in the accent color
    pub(crate) fn tab_button(&self, label: CString, active: bool, p: &Palette) -> bool {
        unsafe {
            let ctx = self.nk_ctx;
            let saved = (*ctx).style.button;
            let b = &mut (*ctx).style.button;
            let (bg, fg) = if active {
                (p.widget_active, p.accent)
            } else {
                (p.panel, p.text_dim)
            };
            b.normal = nk_style_item_color(bg.into());
            b.hover = nk_style_item_color(if active { bg } else { p.widget }.into());
            b.active = nk_style_item_color(p.widget_active.into());
            b.border = 0.0;
            b.rounding = 0.0;
            b.text_normal = fg.into();
            b.text_hover = if active { p.accent } else { p.text }.into();
            b.text_active = p.accent.into();
            b.text_alignment = nk_text_alignment_NK_TEXT_CENTERED;

            let bounds = nk_widget_bounds(ctx);
            let clicked = nk_button_label(ctx, label.as_ptr()) != 0;
            if active {
                let bar = nk_rect(bounds.x, bounds.y + bounds.h - 2.0, bounds.w, 2.0);
                nk_fill_rect(nk_window_get_canvas(ctx), bar, 0.0, p.accent.into());
            }

            (*ctx).style.button = saved;
            clicked
        }
    }

    /// `begin` with a background other than the window style's, transparent leaves a hole
    pub(crate) fn begin_bg(
        &self,
        title: CString,
        bounds: nk_rect,
        flags: nk_flags,
        bg: Color,
    ) -> bool {
        unsafe {
            let w = &mut (*self.nk_ctx).style.window;
            let saved = w.fixed_background;
            w.fixed_background = nk_style_item_color(bg.into());
            let open = nk_begin(self.nk_ctx, title.as_ptr(), bounds, flags) != 0;
            (*self.nk_ctx).style.window.fixed_background = saved;
            open
        }
    }

    /// Bounds of the next widget slot, consuming it
    pub(crate) fn reserve_slot(&self) -> nk_rect {
        unsafe {
            let bounds = nk_widget_bounds(self.nk_ctx);
            nk_spacer(self.nk_ctx);
            bounds
        }
    }

    /// How far the mouse moved this frame while dragging with the left button pressed in `rect`
    pub(crate) fn drag_x(&self, rect: nk_rect) -> Option<f32> {
        unsafe {
            let input = &(*self.nk_ctx).input;
            let dragging =
                nk_input_has_mouse_click_down_in_rect(input, nk_buttons_NK_BUTTON_LEFT, rect, 1)
                    != 0;
            dragging.then_some(input.mouse.delta.x)
        }
    }

    /// How far the mouse moved this frame while the left button is held after pressing it inside
    /// `rect`, unless it was pressed on a window in front of the current one
    pub(crate) fn drag(&self, rect: nk_rect) -> Option<(f32, f32)> {
        unsafe {
            let ctx = self.nk_ctx;
            let input = &(*ctx).input;
            let button = &input.mouse.buttons[nk_buttons_NK_BUTTON_LEFT as usize];
            if nk_input_has_mouse_click_down_in_rect(input, nk_buttons_NK_BUTTON_LEFT, rect, 1) == 0
            {
                return None;
            }
            let at = button.clicked_pos;
            let inside =
                |r: nk_rect| at.x >= r.x && at.x < r.x + r.w && at.y >= r.y && at.y < r.y + r.h;
            let mut iter = if (*ctx).current.is_null() {
                std::ptr::null_mut()
            } else {
                (*(*ctx).current).next
            };
            while !iter.is_null() {
                if (*iter).flags & nk_window_flags_NK_WINDOW_HIDDEN == 0 && inside((*iter).bounds) {
                    return None;
                }
                iter = (*iter).next;
            }
            Some((input.mouse.delta.x, input.mouse.delta.y))
        }
    }

    /// Handle of one of the menu's fonts
    pub(crate) fn text_font(&self, font: TextFont) -> *const nk_user_font {
        let body = BODY_FONT.load(Ordering::Relaxed);
        let mono = Font::ALL
            .iter()
            .position(|f| *f == Font::Cousine)
            .unwrap_or(0);
        let f = match font {
            TextFont::Body => self.fonts[body],
            TextFont::Small => self.small_fonts[body],
            TextFont::Title => self.title_font,
            TextFont::Brand => self.brand_font,
            TextFont::Mono => self.fonts[mono],
        };
        unsafe { &(*f).handle }
    }

    /// Icon texture, None if it failed to load
    pub(crate) fn icon(&self, icon: Icon) -> Option<nk_image> {
        self.icons[icon.index()]
    }

    /// Font handle for drawing, the heading font or the current one
    fn draw_font(&self, heading: bool) -> *const nk_user_font {
        unsafe {
            if heading {
                &(*self.heading_font).handle
            } else {
                (*self.nk_ctx).style.font
            }
        }
    }

    /// Height of a line in the heading font or the current one
    pub(crate) fn font_height(&self, heading: bool) -> f32 {
        unsafe { (*self.draw_font(heading)).height }
    }

    /// Width of `text` in pixels in the heading font or the current one
    pub(crate) fn font_text_width(&self, text: &str, heading: bool) -> f32 {
        unsafe {
            let font = self.draw_font(heading);
            match (*font).width {
                Some(width) => width(
                    (*font).userdata,
                    (*font).height,
                    text.as_ptr() as *const _,
                    text.len() as i32,
                ),
                None => 0.0,
            }
        }
    }

    /// Fill `rect` on the current window's canvas, anywhere inside the window
    pub(crate) fn canvas_fill_rect(&self, rect: nk_rect, rounding: f32, color: Color) {
        unsafe {
            nk_fill_rect(
                nk_window_get_canvas(self.nk_ctx),
                rect,
                rounding,
                color.into(),
            )
        }
    }

    /// Draw `text` from the top left of `rect` on the current window's canvas, cut to its width
    pub(crate) fn canvas_text(&self, rect: nk_rect, text: &str, heading: bool, color: Color) {
        unsafe {
            nk_draw_text(
                nk_window_get_canvas(self.nk_ctx),
                rect,
                text.as_ptr() as *const _,
                text.len() as i32,
                self.draw_font(heading),
                Color::TRANSPARENT.into(),
                color.into(),
            );
        }
    }
}
