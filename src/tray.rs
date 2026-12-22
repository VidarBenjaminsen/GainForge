//! Notification-area icon using the same waveform as the title bar.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, ICONINFO, HICON};

pub struct TrayLogo {
    hwnd: HWND,
}

impl TrayLogo {
    pub fn install(frame: &eframe::Frame, rgba: &[u8], width: u32, height: u32) -> Option<Self> {
        let hwnd = hwnd_of(frame)?;
        let icon = hicon(rgba, width, height)?;
        let mut data = blank(hwnd);
        data.uFlags = NIF_ICON | NIF_TIP;
        data.hIcon = icon;
        data.szTip = tip();
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
        unsafe {
            let _ = DestroyIcon(icon);
        }
        if !added.as_bool() {
            return None;
        }
        Some(Self { hwnd })
    }

    pub fn set_icon(&self, rgba: &[u8], width: u32, height: u32) {
        let Some(icon) = hicon(rgba, width, height) else {
            return;
        };
        let mut data = blank(self.hwnd);
        data.uFlags = NIF_ICON;
        data.hIcon = icon;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            let _ = DestroyIcon(icon);
        }
    }
}

impl Drop for TrayLogo {
    fn drop(&mut self) {
        let data = blank(self.hwnd);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}

fn hwnd_of(frame: &eframe::Frame) -> Option<HWND> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(window) => Some(HWND(window.hwnd.get() as *mut std::ffi::c_void)),
        _ => None,
    }
}

fn blank(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn tip() -> [u16; 128] {
    let mut tip = [0u16; 128];
    for (index, unit) in "GainForge".encode_utf16().enumerate() {
        tip[index] = unit;
    }
    tip
}

fn hicon(rgba: &[u8], width: u32, height: u32) -> Option<HICON> {
    if rgba.len() < (width * height * 4) as usize || width == 0 || height == 0 {
        return None;
    }
    let screen = unsafe { GetDC(None) };
    if screen.0.is_null() {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut color_bits = std::ptr::null_mut();
    let color = unsafe { CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut color_bits, None, 0) }.ok();
    unsafe {
        ReleaseDC(None, screen);
    }
    let Some(color) = color else {
        return None;
    };
    if color_bits.is_null() {
        unsafe {
            let _ = DeleteObject(color.into());
        }
        return None;
    }
    let stride = ((width + 15) / 16 * 2) * height;
    let mask_bits = vec![0xFFu8; stride as usize];
    let mask = unsafe {
        CreateBitmap(
            width as i32,
            height as i32,
            1,
            1,
            Some(mask_bits.as_ptr() as *const std::ffi::c_void),
        )
    };
    if mask.0.is_null() {
        unsafe {
            let _ = DeleteObject(color.into());
        }
        return None;
    }
    let pixels = (width * height) as usize;
    unsafe {
        let dest = color_bits as *mut u8;
        for i in 0..pixels {
            let a = rgba[i * 4 + 3] as u32;
            let r = rgba[i * 4] as u32 * a / 255;
            let g = rgba[i * 4 + 1] as u32 * a / 255;
            let b = rgba[i * 4 + 2] as u32 * a / 255;
            *dest.add(i * 4) = b as u8;
            *dest.add(i * 4 + 1) = g as u8;
            *dest.add(i * 4 + 2) = r as u8;
            *dest.add(i * 4 + 3) = a as u8;
        }
    }
    let icon_info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = unsafe { CreateIconIndirect(&icon_info) }.ok();
    unsafe {
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
    }
    icon
}
