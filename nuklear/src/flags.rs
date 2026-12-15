use bitflags::bitflags;

use nuklear_sys::{
    nk_panel_flags_NK_WINDOW_BACKGROUND, nk_panel_flags_NK_WINDOW_BORDER,
    nk_panel_flags_NK_WINDOW_NO_INPUT, nk_panel_flags_NK_WINDOW_NO_SCROLLBAR,
    nk_text_alignment_NK_TEXT_CENTERED,
};

bitflags! {
    pub struct PanelFlags : u32{
        const BORDER = nk_panel_flags_NK_WINDOW_BORDER;
        const NO_SCROLLBAR = nk_panel_flags_NK_WINDOW_NO_SCROLLBAR;
        /// Kept behind every other window
        const BACKGROUND = nk_panel_flags_NK_WINDOW_BACKGROUND;
        /// Ignores the mouse and keyboard, clicks go through to what's behind
        const NO_INPUT = nk_panel_flags_NK_WINDOW_NO_INPUT;
    }
}

#[repr(u32)]
pub enum TextAlignment {
    CENTER = nk_text_alignment_NK_TEXT_CENTERED,
}
