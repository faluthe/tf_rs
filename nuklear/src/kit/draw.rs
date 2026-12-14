use super::*;

impl Nuklear {
    pub(super) fn canvas(&self) -> *mut nk_command_buffer {
        unsafe { nk_window_get_canvas(self.context.nk_ctx) }
    }

    pub(super) fn fill_at(&self, r: nk_rect, rounding: f32, c: Color) {
        let c = c.fade(self.opacity());
        if c.a > 0 {
            unsafe { nk_fill_rect(self.canvas(), r, rounding, c.into()) }
        }
    }

    pub(super) fn stroke_at(&self, r: nk_rect, rounding: f32, c: Color) {
        let c = c.fade(self.opacity());
        if c.a > 0 {
            // Inset half a pixel so the 1px line lands on whole pixels
            let r = nr(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
            unsafe { nk_stroke_rect(self.canvas(), r, rounding, 1.0, c.into()) }
        }
    }

    pub(super) fn line_at(&self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, c: Color) {
        let c = c.fade(self.opacity());
        unsafe { nk_stroke_line(self.canvas(), x0, y0, x1, y1, thickness, c.into()) }
    }

    pub(super) fn icon_at(&self, icon: Icon, x: f32, y: f32, c: Color) {
        if let Some(img) = self.context.icon(icon) {
            let s = icon.size() as f32;
            let r = nr(x.round(), y.round(), s, s);
            unsafe { nk_draw_image(self.canvas(), r, &img, c.fade(self.opacity()).into()) }
        }
    }

    /// `icon` centered in `r`
    pub(super) fn icon_in(&self, icon: Icon, r: nk_rect, c: Color) {
        let s = icon.size() as f32;
        self.icon_at(icon, r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, c);
    }

    pub(super) fn font(&self, font: TextFont) -> *const nk_user_font {
        self.context.text_font(font)
    }

    pub(super) fn font_h(&self, font: TextFont) -> f32 {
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
    pub(super) fn fit(&self, text: &str, w: f32, font: TextFont) -> String {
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
    pub(super) fn text_at(&self, r: nk_rect, text: &str, font: TextFont, c: Color, align: Align) {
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
    pub(super) fn spaced_text_at(
        &self,
        r: nk_rect,
        text: &str,
        font: TextFont,
        c: Color,
        spacing: f32,
    ) {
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
}
