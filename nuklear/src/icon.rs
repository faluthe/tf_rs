use std::io::Cursor;

use nuklear_sys::{
    GL_CLAMP_TO_EDGE, GL_LINEAR, GL_RGBA, GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER,
    GL_TEXTURE_MIN_FILTER, GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_UNSIGNED_BYTE, glBindTexture,
    glGenTextures, glTexImage2D, glTexParameteri, nk_image, nk_image_id,
};

/// Icons loaded from PNGs in `nuklear/assets/icons`. Only the alpha channel is used, the
/// icon is drawn white and tinted when drawn, so the source can be any color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    /// Circular arrow
    Refresh,
    Crosshair,
    Eye,
    People,
    Sliders,
    Gear,
    /// Magnifier
    Search,
    /// Diagonal cross
    Clear,
    Keyboard,
    /// Two stacked sheets
    Layers,
    Check,
    /// Downward arrow head
    Chevron,
}

impl Icon {
    pub(crate) const ALL: [Icon; 12] = [
        Icon::Refresh,
        Icon::Crosshair,
        Icon::Eye,
        Icon::People,
        Icon::Sliders,
        Icon::Gear,
        Icon::Search,
        Icon::Clear,
        Icon::Keyboard,
        Icon::Layers,
        Icon::Check,
        Icon::Chevron,
    ];

    fn png(self) -> &'static [u8] {
        match self {
            Icon::Refresh => include_bytes!("../assets/icons/refresh.png"),
            Icon::Crosshair => include_bytes!("../assets/icons/crosshair.png"),
            Icon::Eye => include_bytes!("../assets/icons/eye.png"),
            Icon::People => include_bytes!("../assets/icons/people.png"),
            Icon::Sliders => include_bytes!("../assets/icons/sliders.png"),
            Icon::Gear => include_bytes!("../assets/icons/gear.png"),
            Icon::Search => include_bytes!("../assets/icons/search.png"),
            Icon::Clear => include_bytes!("../assets/icons/clear.png"),
            Icon::Keyboard => include_bytes!("../assets/icons/keyboard.png"),
            Icon::Layers => include_bytes!("../assets/icons/layers.png"),
            Icon::Check => include_bytes!("../assets/icons/check.png"),
            Icon::Chevron => include_bytes!("../assets/icons/chevron.png"),
        }
    }

    /// Width and height the icon is scaled to at load, it's drawn 1:1 to stay crisp
    pub fn size(self) -> u32 {
        match self {
            Icon::Crosshair | Icon::Eye | Icon::People | Icon::Sliders | Icon::Gear => 15,
            Icon::Refresh | Icon::Search => 13,
            Icon::Clear | Icon::Keyboard | Icon::Layers => 12,
            Icon::Chevron => 10,
            Icon::Check => 9,
        }
    }

    pub(crate) fn index(self) -> usize {
        Icon::ALL.iter().position(|i| *i == self).unwrap_or(0)
    }

    /// Decode, scale and upload the icon as a GL texture. Must run with the menu's GL context
    /// current. Returns None and logs nothing if the PNG can't be decoded, the icon just won't
    /// draw.
    pub(crate) fn load(self) -> Option<nk_image> {
        let size = self.size();
        let (alpha, w, h) = decode_alpha(self.png())?;
        let alpha = resample(&alpha, w, h, size);
        let rgba: Vec<u8> = alpha.iter().flat_map(|&a| [255, 255, 255, a]).collect();

        unsafe {
            let mut tex = 0;
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as i32);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as i32,
                size as i32,
                size as i32,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                rgba.as_ptr() as *const _,
            );
            glBindTexture(GL_TEXTURE_2D, 0);
            Some(nk_image_id(tex as i32))
        }
    }
}

/// Alpha channel of a PNG as one byte per pixel, plus its width and height
fn decode_alpha(data: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;

    let channels = info.color_type.samples();
    let pixels = buf[..info.buffer_size()].chunks_exact(channels);
    let alpha = match info.color_type {
        png::ColorType::Rgba | png::ColorType::GrayscaleAlpha => {
            pixels.map(|px| px[channels - 1]).collect()
        }
        // No alpha channel, treat the whole image as opaque
        _ => pixels.map(|_| 255).collect(),
    };
    Some((alpha, info.width, info.height))
}

/// Area average `src` (w x h) down or up to `size` x `size`
fn resample(src: &[u8], w: u32, h: u32, size: u32) -> Vec<u8> {
    let sx = w as f32 / size as f32;
    let sy = h as f32 / size as f32;
    let mut out = Vec::with_capacity((size * size) as usize);

    for oy in 0..size {
        let (y0, y1) = (oy as f32 * sy, (oy + 1) as f32 * sy);
        for ox in 0..size {
            let (x0, x1) = (ox as f32 * sx, (ox + 1) as f32 * sx);
            let mut sum = 0.0;
            let mut weight = 0.0;
            for y in y0.floor() as u32..(y1.ceil() as u32).min(h) {
                let wy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
                for x in x0.floor() as u32..(x1.ceil() as u32).min(w) {
                    let wx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
                    sum += src[(y * w + x) as usize] as f32 * wx * wy;
                    weight += wx * wy;
                }
            }
            out.push(if weight > 0.0 {
                (sum / weight).round() as u8
            } else {
                0
            });
        }
    }
    out
}
