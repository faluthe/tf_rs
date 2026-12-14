use std::{
    ffi::{CString, c_void},
    mem, ptr, slice,
    sync::{
        RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use nuklear_sys::{
    SDL_BUTTON_LEFT, SDL_BUTTON_X2, SDL_Event, SDL_EventType, SDL_GL_MakeCurrent,
    SDL_GetKeyboardState, SDL_GetMouseState, SDL_Scancode, SDL_Window,
};

use crate::{
    Rect,
    context::Context,
    flags::{PanelFlags, TextAlignment},
    input::Input,
    style::{Color, Font, Palette},
};

/// Scroll offset of a group, layout compatible with `nk_scroll`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Scroll {
    pub x: u32,
    pub y: u32,
}

static DO_DRAW: AtomicBool = AtomicBool::new(false);
/// Palette last applied with `set_palette`, used by the custom widgets
static PALETTE: RwLock<Option<Palette>> = RwLock::new(None);
pub struct Nuklear {
    window: *mut SDL_Window,
    pub(crate) context: &'static Context,
}

impl Nuklear {
    pub fn get_or_init(window: *mut c_void) -> Self {
        let window = window as *mut SDL_Window;
        let context = Context::get_or_init(window);

        unsafe {
            SDL_GL_MakeCurrent(window, context.new_ctx);
        }

        Nuklear { window, context }
    }

    pub fn should_draw() -> bool {
        DO_DRAW.load(Ordering::Relaxed)
    }

    pub fn set_draw(val: bool) {
        DO_DRAW.store(val, Ordering::Relaxed);
    }

    pub fn is_delete_keyup(event: *mut c_void) -> bool {
        unsafe {
            let event = event as *mut SDL_Event;
            (*event).type_ == SDL_EventType::SDL_KEYUP as u32
                && (*event).key.keysym.scancode == SDL_Scancode::SDL_SCANCODE_DELETE
        }
    }

    pub fn begin<T: Into<Vec<u8>>>(&self, title: T, flags: PanelFlags, size: Rect) -> bool {
        self.context
            .begin(CString::new(title).unwrap(), size.into(), flags.bits())
            != 0
    }

    /// `begin` with its own background color, which may be transparent
    pub fn begin_bg<T: Into<Vec<u8>>>(
        &self,
        title: T,
        flags: PanelFlags,
        size: Rect,
        bg: Color,
    ) -> bool {
        self.context
            .begin_bg(CString::new(title).unwrap(), size.into(), flags.bits(), bg)
    }

    /// Screen bounds of the next widget slot, which is left empty
    pub fn reserve_slot(&self) -> Rect {
        self.context.reserve_slot().into()
    }

    /// Horizontal mouse movement this frame while the left button is held after pressing it
    /// inside `rect`
    pub fn drag_x(&self, rect: Rect) -> Option<f32> {
        self.context.drag_x(rect.into())
    }

    /// Mouse movement this frame while the left button is held after pressing it inside `rect`,
    /// on the current window rather than one in front of it
    pub fn drag(&self, rect: Rect) -> Option<(f32, f32)> {
        self.context.drag(rect.into())
    }

    pub fn row_dynamic(&self, height: f32, cols: i32) -> &Self {
        self.context.row_dynamic(height, cols);
        self
    }

    pub fn colored_label<T: Into<Vec<u8>>>(
        &self,
        text: T,
        alignment: TextAlignment,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    ) -> &Self {
        self.context
            .colored_label(CString::new(text).unwrap(), alignment as u32, r, g, b, a);
        self
    }

    pub fn checkbox<T: Into<Vec<u8>>>(&self, text: T, active: &mut bool) -> &Self {
        let mut active_i32 = if *active { 1 } else { 0 };
        self.context
            .checkbox_label(CString::new(text).unwrap(), &mut active_i32);
        *active = active_i32 != 0;
        self
    }

    /// Bounds of the current window, call between `begin` and `end`.
    pub fn window_get_bounds(&self) -> Rect {
        self.context.window_get_bounds().into()
    }

    pub fn get_content_region(&self) -> (f32, f32) {
        self.context.window_get_content_region()
    }

    pub fn end(&self) {
        self.context.end();
    }

    pub fn render(&self) {
        self.context.render();
        unsafe { SDL_GL_MakeCurrent(self.window, self.context.og_ctx) };
    }

    pub fn input_begin(&self) {
        self.context.input_begin();
    }

    pub fn input_end(&self) {
        self.context.input_end();
    }

    pub fn handle_event(event: *mut c_void) -> bool {
        Context::handle_event(event as _) != 0
    }

    pub fn capture_input(event: *mut c_void) {
        let event = event as *mut SDL_Event;
        unsafe { (*event).type_ = 0 };
    }

    pub fn is_input_pressed(code: u32, is_mouse_button: bool) -> bool {
        if is_mouse_button {
            let state = unsafe { SDL_GetMouseState(ptr::null_mut(), ptr::null_mut()) };
            // SDL_BUTTON macro
            state & (1 << (code - 1)) != 0
        } else {
            let state = unsafe { SDL_GetKeyboardState(ptr::null_mut()) };
            unsafe { *state.add(code as usize) != 0 }
        }
    }

    pub fn get_input_pressed() -> Input {
        let state = unsafe { SDL_GetKeyboardState(ptr::null_mut()) };
        let state =
            unsafe { slice::from_raw_parts(state, SDL_Scancode::SDL_NUM_SCANCODES as usize) };

        for (i, &pressed) in state.iter().enumerate() {
            if pressed != 0 {
                return Input::Key(unsafe { mem::transmute::<u32, SDL_Scancode>(i as u32) });
            }
        }

        let state = unsafe { SDL_GetMouseState(ptr::null_mut(), ptr::null_mut()) };
        for i in SDL_BUTTON_LEFT..=SDL_BUTTON_X2 {
            // SDL_BUTTON macro
            if state & (1 << (i - 1)) != 0 {
                return Input::MouseButton(i);
            }
        }

        Input::None
    }

    pub fn single_select_combo(&self, items: &[&str], selected: &mut usize) -> &Self {
        let header = items.get(*selected).copied().unwrap_or("None");
        let bounds = self.context.widget_bounds();

        if self
            .context
            .combo_begin_label(CString::new(header).unwrap())
        {
            for (i, item) in items.iter().enumerate() {
                let mut sel = if *selected == i { 1i32 } else { 0 };
                self.context.row_dynamic(25.0, 1);
                self.context.selectable_label(
                    CString::new(*item).unwrap(),
                    TextAlignment::CENTER as u32,
                    &mut sel,
                );
                if sel != 0 {
                    *selected = i;
                }
            }
            self.context.combo_end();
        }
        self.combo_chevron(bounds);

        self
    }

    fn combo_chevron(&self, header: nuklear_sys::nk_rect) {
        if let Some(p) = self.palette() {
            self.context.combo_chevron(header, &p);
        }
    }

    pub fn window_set_bounds(&self, window: &str, rect: Rect) {
        self.context
            .window_set_bounds(CString::new(window).unwrap(), rect.into());
    }

    /// Restyle every widget from `palette`. Only does work when the palette changed.
    pub fn set_palette(&self, palette: &Palette) {
        let mut cur = PALETTE.write().unwrap_or_else(|e| e.into_inner());
        if cur.as_ref() != Some(palette) {
            self.context.apply_palette(palette);
            *cur = Some(*palette);
        }
    }

    pub fn palette(&self) -> Option<Palette> {
        *PALETTE.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_font(&self, font: Font) {
        self.context.set_font(font);
    }

    /// Row of tabs, one per item, `selected` is the index of the active tab
    pub fn tab_bar(&self, items: &[&str], selected: &mut usize) -> &Self {
        self.context.row_dynamic(28.0, items.len() as i32);
        let palette = self.palette();
        for (i, item) in items.iter().enumerate() {
            let label = CString::new(*item).unwrap();
            let clicked = match &palette {
                Some(p) => self.context.tab_button(label, *selected == i, p),
                None => self.context.button_label(label),
            };
            if clicked {
                *selected = i;
            }
        }
        self
    }

    /// Height of a line in the bold heading font, or the current font
    pub fn font_height(&self, heading: bool) -> f32 {
        self.context.font_height(heading)
    }

    /// Width of `text` in the bold heading font, or the current font
    pub fn font_text_width(&self, text: &str, heading: bool) -> f32 {
        self.context.font_text_width(text, heading)
    }

    /// Fill `rect`, in screen space, on the current window. Drawn over its widgets and cut
    /// to its bounds.
    pub fn fill_rect(&self, rect: Rect, rounding: f32, color: Color) {
        self.context.canvas_fill_rect(rect.into(), rounding, color);
    }

    /// Draw `text` at the top left of `rect`, in screen space, on the current window, in the
    /// bold heading font or the current font. Cut to fit the width.
    pub fn draw_text(&self, rect: Rect, text: &str, heading: bool, color: Color) {
        self.context.canvas_text(rect.into(), text, heading, color);
    }
}
