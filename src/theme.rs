use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(6, 13, 21);
pub const PANEL: Color32 = Color32::from_rgb(12, 19, 29);
pub const PANEL_HI: Color32 = Color32::from_rgb(20, 28, 40);
pub const STROKE: Color32 = Color32::from_rgb(38, 48, 64);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 240);
pub const MUTED: Color32 = Color32::from_rgb(154, 161, 173);
pub const DIM: Color32 = Color32::from_rgb(104, 112, 126);
pub const GREEN: Color32 = Color32::from_rgb(72, 186, 96);
pub const RED: Color32 = Color32::from_rgb(230, 48, 54);
pub const AMBER: Color32 = Color32::from_rgb(224, 176, 64);
pub const WAVE_FUTURE: Color32 = Color32::from_rgb(186, 188, 198);
pub const GRID: Color32 = Color32::from_rgb(36, 48, 64);

pub const DEFAULT_ACCENT: [u8; 3] = [126, 85, 191];

pub const PRESETS: &[(&str, [u8; 3])] = &[
    ("Purple", [126, 85, 191]),
    ("Violet", [139, 92, 246]),
    ("Blue", [88, 148, 242]),
    ("Teal", [45, 180, 170]),
    ("Green", [70, 180, 110]),
    ("Amber", [214, 160, 60]),
    ("Orange", [230, 120, 60]),
    ("Rose", [220, 90, 130]),
];

static BOLD_OK: AtomicBool = AtomicBool::new(false);

pub fn accent(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

pub fn with_alpha(rgb: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a)
}

pub fn font(size: f32, bold: bool) -> FontId {
    let family = if bold && BOLD_OK.load(Ordering::Relaxed) {
        FontFamily::Name("Bold".into())
    } else {
        FontFamily::Proportional
    };
    FontId::new(size, family)
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "Segoe".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "Segoe".to_owned());
        }
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf") {
        fonts.font_data.insert(
            "SegoeBold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        fonts
            .families
            .insert(FontFamily::Name("Bold".into()), vec!["SegoeBold".to_owned()]);
        BOLD_OK.store(true, Ordering::Relaxed);
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
}

pub fn install_visuals(ctx: &Context, accent_rgb: [u8; 3]) {
    let accent = accent(accent_rgb);
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL_HI;
    v.extreme_bg_color = BG;
    v.faint_bg_color = PANEL_HI;
    v.override_text_color = Some(TEXT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.inactive.bg_fill = PANEL_HI;
    v.widgets.inactive.weak_bg_fill = PANEL_HI;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = Color32::from_rgb(32, 42, 58);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(32, 42, 58);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.bg_fill = with_alpha(accent_rgb, 70);
    v.widgets.active.weak_bg_fill = with_alpha(accent_rgb, 50);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    v.selection.bg_fill = with_alpha(accent_rgb, 80);
    v.selection.stroke = Stroke::new(1.0, accent);
    ctx.set_visuals(v);
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}

pub fn rgb_hue(rgb: [u8; 3]) -> f32 {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d < 1.0e-5 {
        return 0.75;
    }
    let h = if (max - r).abs() < 1.0e-5 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() < 1.0e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0).rem_euclid(1.0)
}

pub fn clear_rgba() -> [f32; 4] {
    BG.to_normalized_gamma_f32()
}
