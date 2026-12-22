//! The title-bar waveform, painted into an icon for the taskbar and the tray.
//!
//! The mark is the Phosphor waveform already drawn beside GainForge. This
//! rasterizes that same glyph in the accent color.

use egui_phosphor::Variant;

const GLYPH: u16 = 0xE802;

pub fn waveform(accent: [u8; 3]) -> (Vec<u8>, u32, u32) {
    const SIZE: u32 = 64;
    #[cfg(windows)]
    if let Some(rgba) = raster_phosphor(accent, SIZE) {
        return (rgba, SIZE, SIZE);
    }
    (draw_bars(accent, SIZE), SIZE, SIZE)
}

#[cfg(windows)]
fn raster_phosphor(accent: [u8; 3], size: u32) -> Option<Vec<u8>> {
    use std::ffi::c_void;

    use windows::Win32::Graphics::Gdi::{AddFontMemResourceEx, RemoveFontMemResourceEx};

    let bytes = Variant::Regular.font_bytes();
    let count = 0u32;
    let font_res = unsafe {
        AddFontMemResourceEx(
            bytes.as_ptr() as *const c_void,
            bytes.len() as u32,
            None,
            &count,
        )
    };
    if font_res.is_invalid() {
        return None;
    }

    let painted = unsafe { paint_glyph(size) };
    unsafe {
        let _ = RemoveFontMemResourceEx(font_res);
    }
    let bgra = painted?;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for (pixel, chunk) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        let coverage = pixel[0].max(pixel[1]).max(pixel[2]);
        if coverage < 8 {
            continue;
        }
        chunk[0] = accent[0];
        chunk[1] = accent[1];
        chunk[2] = accent[2];
        chunk[3] = coverage;
    }
    if rgba.iter().all(|byte| *byte == 0) {
        return None;
    }
    Some(rgba)
}

#[cfg(windows)]
unsafe fn paint_glyph(size: u32) -> Option<Vec<u8>> {
    use std::ffi::c_void;

    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GetDC,
        GetTextExtentPoint32W, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
        DIB_RGB_COLORS, OUT_DEFAULT_PRECIS, TRANSPARENT,
    };
    use windows::core::w;

    let screen = unsafe { GetDC(None) };
    if screen.0.is_null() {
        return None;
    }
    let mem = unsafe { CreateCompatibleDC(Some(screen)) };
    if mem.0.is_null() {
        unsafe {
            ReleaseDC(None, screen);
        }
        return None;
    }

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) };
    let Ok(bitmap) = bitmap else {
        unsafe {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
        }
        return None;
    };
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
        }
        return None;
    }
    unsafe {
        std::ptr::write_bytes(bits, 0, (size * size * 4) as usize);
    }

    let face = w!("Phosphor");
    let font = unsafe {
        CreateFontW(
            -((size as i32) * 3 / 4),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            face,
        )
    };
    if font.0.is_null() {
        unsafe {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
        }
        return None;
    }

    let old_bitmap = unsafe { SelectObject(mem, bitmap.into()) };
    let old_font = unsafe { SelectObject(mem, font.into()) };
    unsafe {
        SetBkMode(mem, TRANSPARENT);
        SetTextColor(mem, COLORREF(0x00FF_FFFF));
    }
    let glyph = [GLYPH];
    let mut extent = windows::Win32::Foundation::SIZE::default();
    let measured = unsafe { GetTextExtentPoint32W(mem, &glyph, &mut extent) };
    if measured.as_bool() && extent.cx > 0 && extent.cy > 0 {
        let x = (size as i32 - extent.cx) / 2;
        let y = (size as i32 - extent.cy) / 2;
        let _ = unsafe { TextOutW(mem, x, y, &glyph) };
    }
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    unsafe {
        std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), bgra.len());
        SelectObject(mem, old_font);
        SelectObject(mem, old_bitmap);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
    Some(bgra)
}

fn draw_bars(accent: [u8; 3], size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let heights = [0.42, 0.72, 1.0, 0.58, 0.86];
    let span = size as f32 * 0.72;
    let left = (size as f32 - span) * 0.5;
    let bar = span / (heights.len() as f32 * 2.0 - 1.0);
    let max_h = size as f32 * 0.62;
    for (index, height) in heights.iter().enumerate() {
        let x0 = left + index as f32 * bar * 2.0;
        let h = max_h * height;
        let y0 = (size as f32 - h) * 0.5;
        fill_capsule(&mut rgba, size, x0, y0, bar * 0.92, h, accent);
    }
    rgba
}

fn fill_capsule(rgba: &mut [u8], size: u32, x: f32, y: f32, w: f32, h: f32, accent: [u8; 3]) {
    let radius = w * 0.5;
    let x1 = x + w;
    let y1 = y + h;
    for py in 0..size {
        for px in 0..size {
            let cx = px as f32 + 0.5;
            let cy = py as f32 + 0.5;
            if cx < x || cx > x1 || cy < y || cy > y1 {
                continue;
            }
            let cap_top = y + radius;
            let cap_bottom = y1 - radius;
            let inside = if cy < cap_top {
                let dx = cx - (x + radius);
                let dy = cy - cap_top;
                dx * dx + dy * dy <= radius * radius
            } else if cy > cap_bottom {
                let dx = cx - (x + radius);
                let dy = cy - cap_bottom;
                dx * dx + dy * dy <= radius * radius
            } else {
                true
            };
            if inside {
                let i = ((py * size + px) * 4) as usize;
                rgba[i] = accent[0];
                rgba[i + 1] = accent[1];
                rgba[i + 2] = accent[2];
                rgba[i + 3] = 255;
            }
        }
    }
}
