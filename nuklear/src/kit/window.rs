use super::*;

impl Nuklear {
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
        x = x
            .min(container.x + container.w - w - 8.0)
            .max(container.x + 8.0);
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
        let open = self.begin_bg(name, PanelFlags::NO_SCROLLBAR, window, Color::TRANSPARENT);
        if !open {
            return None;
        }
        let p = self.pal();
        self.space_begin(window.h);
        let b = Rect::new(POPUP_SHADOW, POPUP_SHADOW, w, h);
        // Soft shadow, offset down
        for i in 0..6 {
            let grow = 2.0 + i as f32 * 2.0;
            let sh = Rect::new(
                b.x - grow + 2.0,
                b.y - grow + 6.0,
                b.w + 2.0 * grow - 4.0,
                b.h + 2.0 * grow - 6.0,
            );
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
                && FOCUSED_DRAWN.load(Ordering::Relaxed)
                && lock(&FOCUSED_EDIT).is_some_and(|(w, _)| w == win as usize)
            {
                (*win).edit.old = (*win).edit.seq;
            }
        }
        FOCUSED_DRAWN.store(false, Ordering::Relaxed);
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
            !popup.is_null()
                && (*win).popup.active != 0
                && Rect::from((*popup).bounds).contains(x, y)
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
        let c = if held || self.hovered(&s) {
            p.text_dim
        } else {
            p.border
        };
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
            nuklear_sys::nk_style_push_vec2(
                ctx,
                &mut st.window.group_padding,
                nk_vec2(padding, padding),
            );
            nuklear_sys::nk_style_push_vec2(ctx, &mut st.window.scrollbar_size, nk_vec2(8.0, 8.0));
            nuklear_sys::nk_style_push_float(ctx, &mut st.window.group_border, 0.0);
            nuklear_sys::nk_style_push_style_item(
                ctx,
                &mut st.window.fixed_background,
                nk_style_item_hide(),
            );
            let sc = &mut st.scrollv;
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.normal, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.hover, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(ctx, &mut sc.active, nk_style_item_hide());
            nuklear_sys::nk_style_push_style_item(
                ctx,
                &mut sc.cursor_normal,
                nk_style_item_color(p.border.into()),
            );
            nuklear_sys::nk_style_push_style_item(
                ctx,
                &mut sc.cursor_hover,
                nk_style_item_color(p.text_dim.into()),
            );
            nuklear_sys::nk_style_push_style_item(
                ctx,
                &mut sc.cursor_active,
                nk_style_item_color(p.text_dim.into()),
            );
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
