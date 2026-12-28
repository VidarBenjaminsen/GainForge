//! Colors and accent helpers shared by the GPUI views.

pub const BG: u32 = 0x060d15;
pub const PANEL: u32 = 0x0c131d;
pub const PANEL_HI: u32 = 0x141c28;
pub const STROKE: u32 = 0x263040;
pub const TEXT: u32 = 0xe8eaf0;
pub const MUTED: u32 = 0x9aa1ad;
pub const DIM: u32 = 0x68707e;
pub const GREEN: u32 = 0x48ba60;
pub const RED: u32 = 0xe63036;
pub const AMBER: u32 = 0xe0b040;
pub const WAVE_FUTURE: u32 = 0xbabcc6;
pub const GRID: u32 = 0x243040;
pub const ROW: u32 = 0x080e16;
pub const HOVER: u32 = 0x16202c;
pub const SELECTED: u32 = 0x221e38;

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

pub fn accent_u32(rgb: [u8; 3]) -> u32 {
    ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | rgb[2] as u32
}

/// Soft pulse used by placeholder bars while a recording is being added.
pub fn skeleton(time: f64) -> u32 {
    let wave = ((time * 2.4).sin() * 0.5 + 0.5) as f32;
    let value = (0x16 as f32 + (0x2c - 0x16) as f32 * wave).round() as u32;
    (value << 16) | ((value + 4) << 8) | (value + 10)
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
