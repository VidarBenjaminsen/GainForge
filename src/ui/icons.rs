//! Phosphor glyphs restored from the original GainForge chrome.

use gpui::{div, px, rgb, IntoElement, ParentElement, Styled};

use crate::model::Nav;

pub const WAVEFORM: &str = "\u{E802}";
pub const PLAYLIST: &str = "\u{E6AA}";
pub const MICROPHONE: &str = "\u{E326}";
pub const FOLDER: &str = "\u{E24A}";
pub const SLIDERS: &str = "\u{E432}";
pub const GEAR: &str = "\u{E270}";
pub const PENCIL: &str = "\u{E3B4}";
pub const MINUS: &str = "\u{E32A}";
pub const SQUARE: &str = "\u{E45E}";
pub const X: &str = "\u{E4F6}";
pub const PLUS: &str = "\u{E3D4}";
pub const CARET_DOWN: &str = "\u{E136}";
pub const TRASH: &str = "\u{E4A6}";
pub const PLAY: &str = "\u{E3D0}";
pub const PAUSE: &str = "\u{E39E}";
pub const FOLDER_OPEN: &str = "\u{E256}";
pub const FLOPPY_DISK: &str = "\u{E248}";
pub const EXPORT: &str = "\u{EAF0}";

pub fn icon(glyph: &'static str, size: f32, color: u32) -> impl IntoElement {
    div()
        .font_family("Phosphor")
        .text_size(px(size))
        .line_height(px(size + 2.0))
        .text_color(rgb(color))
        .child(glyph)
}

pub fn nav_glyph(nav: Nav) -> &'static str {
    match nav {
        Nav::Tracks => PLAYLIST,
        Nav::Recordings => MICROPHONE,
        Nav::Sessions => FOLDER,
        Nav::Effects => SLIDERS,
        Nav::Settings => GEAR,
    }
}
