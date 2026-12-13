//! Tray icon drawn at runtime from the Windows icon font, so it matches the system tray
//! style, follows the taskbar theme and stays sharp at any DPI with zero image assets.

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateBitmap,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FF_DONTCARE,
    FW_NORMAL, GdiFlush, GetTextFaceW, HDC, HFONT, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY,
    MonitorFromPoint, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO, SM_CXSMICON};
use windows::core::w;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Speaker,
    Headphone,
    /// Default is some other output (monitor, virtual device…).
    Other,
    /// No output / audio service unavailable.
    Missing,
}

impl Glyph {
    fn code(self) -> u16 {
        match self {
            Glyph::Speaker => 0xE7F5,   // Speakers
            Glyph::Headphone => 0xE7F6, // Headphone
            Glyph::Other => 0xE767,     // Volume
            Glyph::Missing => 0xE74F,   // Mute
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub glyph: Glyph,
    pub size: i32,
    pub light: bool,
}

/// Taskbar theme: `SystemUsesLightTheme` (missing → dark, the Windows 11 default).
pub fn taskbar_is_light() -> bool {
    let mut v: u32 = 0;
    let mut cb = size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut cb),
        )
    };
    r.is_ok() && v != 0
}

/// Small-icon size at the primary monitor's DPI (where the taskbar's tray lives by default).
pub fn tray_icon_size() -> i32 {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() {
            dx = 96;
        }
        GetSystemMetricsForDpi(SM_CXSMICON, dx).clamp(16, 64)
    }
}

fn select_icon_font(dc: HDC, size: i32) -> Option<HFONT> {
    for face in [w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")] {
        let font = unsafe {
            CreateFontW(
                -size,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                FF_DONTCARE.0 as u32,
                face,
            )
        };
        if font.is_invalid() {
            continue;
        }
        unsafe { SelectObject(dc, HGDIOBJ(font.0)) };
        let mut got = [0u16; 64];
        let n = unsafe { GetTextFaceW(dc, Some(&mut got)) }.max(0) as usize;
        let want = unsafe { face.as_wide() };
        if got[..n.min(64)]
            .strip_suffix(&[0])
            .unwrap_or(&got[..n.min(64)])
            == want
        {
            return Some(font);
        }
        unsafe {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    None
}

/// Renders the glyph as a premultiplied-alpha 32-bit icon.
pub fn create(look: Look) -> Option<HICON> {
    let size = look.size;
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let Ok(color) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(color.0));
        let px = core::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        px.fill(0);

        let font = select_icon_font(dc, size);
        if font.is_some() {
            SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00FF_FFFF));
            SetBkMode(dc, TRANSPARENT);
            let mut text = [look.glyph.code()];
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: size,
                bottom: size,
            };
            DrawTextW(
                dc,
                &mut text,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            let _ = GdiFlush();
        } else {
            // No icon font (very unusual): draw a plain dot so the icon is never invisible.
            let r = size as f32 * 0.32;
            let c = (size as f32 - 1.0) / 2.0;
            for (i, p) in px.iter_mut().enumerate() {
                let (x, y) = ((i as i32 % size) as f32, (i as i32 / size) as f32);
                let d = ((x - c).powi(2) + (y - c).powi(2)).sqrt();
                let a = ((r - d + 0.5).clamp(0.0, 1.0) * 255.0) as u32;
                *p = a << 8;
            }
        }

        // GDI wrote white-on-black coverage into RGB; turn it into tinted alpha.
        let fg: u32 = if look.light { 0x1A } else { 0xFF };
        for p in px.iter_mut() {
            let a = (*p >> 8) & 0xFF;
            let c = fg * a / 255;
            *p = (a << 24) | (c << 16) | (c << 8) | c;
        }

        SelectObject(dc, old);
        if let Some(f) = font {
            let _ = DeleteObject(HGDIOBJ(f.0));
        }
        let mask = CreateBitmap(size, size, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteDC(dc);
        icon
    }
}
