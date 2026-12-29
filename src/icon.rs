//! The tray icon, drawn at runtime so it needs no image file: the logo of `docs/brand/`, a
//! pointer inside four corners, in one colour that says what Wayfinder is doing. Windows use the
//! program's own icon, the logo in full that `build.rs` puts into it.

use anyhow::{Context, Result};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Transform};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON,
    SM_CXSMICON,
};
use windows::core::PCWSTR;

pub const IDLE: [u8; 4] = [255, 61, 127, 255];
pub const LISTENING: [u8; 4] = [255, 77, 77, 255];
pub const THINKING: [u8; 4] = [255, 176, 32, 255];
pub const DOING: [u8; 4] = [64, 200, 170, 255];

/// The size Windows uses for small icons at the system's scale.
pub fn small_icon_size() -> u32 {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    if size > 0 { size as u32 } else { 16 }
}

/// The program's own icon (id 1, put into it by `build.rs`) at the size Windows uses for a
/// window (`big`) or for its title bar and taskbar button; `None` in a build without it.
pub fn program(big: bool) -> Option<HICON> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let metric = if big { SM_CXICON } else { SM_CXSMICON };
        let size = GetSystemMetricsForDpi(metric, GetDpiForSystem());
        let id = PCWSTR(std::ptr::without_provenance(1)); // MAKEINTRESOURCEW(1)
        let handle = LoadImageW(
            Some(instance.into()),
            id,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(HICON(handle.0))
    }
}

/// The logo's square inside its 240-unit drawing: from the outside of one corner to the other.
const LOGO: (f32, f32) = (22.0, 218.0);

/// The logo's pointer (`docs/brand/wayfinder_logo_solid.svg`).
const POINTER: [(f32, f32); 7] = [
    (82.92, 47.12),
    (82.92, 179.6),
    (113.16, 149.36),
    (134.76, 196.88),
    (154.92, 188.24),
    (133.32, 140.72),
    (175.08, 140.72),
];

/// From this size on the pointer has its eye; in a smaller icon it would be a smudge.
const EYE_FROM: u32 = 32;

/// The logo in its own units, to fill with the even-odd rule: the eye is a hole in the pointer
/// and its pupil is solid again.
fn logo(eye: bool) -> Option<Path> {
    let mut path = PathBuilder::new();
    let mut polygon = |points: &[(f32, f32)]| {
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
        path.close();
    };
    let corner = [
        (22.0, 22.0),
        (67.0, 22.0),
        (67.0, 32.0),
        (32.0, 32.0),
        (32.0, 67.0),
        (22.0, 67.0),
    ];
    for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
        let flip = |v: f32, other: bool| if other { 240.0 - v } else { v };
        polygon(&corner.map(|(x, y)| (flip(x, right), flip(y, bottom))));
    }
    polygon(&POINTER);
    if eye {
        // Lower and simpler than the logo's, so that it stays inside the pointer when small.
        path.move_to(92.7, 112.0);
        path.quad_to(111.7, 90.0, 130.7, 112.0);
        path.quad_to(111.7, 134.0, 92.7, 112.0);
        path.close();
        path.push_circle(111.7, 112.0, 5.5);
    }
    path.finish()
}

/// The icon's pixels: straight (not premultiplied) RGBA, row by row.
pub fn draw(rgba: [u8; 4], size: u32) -> Vec<u8> {
    let mut pixmap = Pixmap::new(size, size).expect("icon size is not zero");
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    let scale = size as f32 / (LOGO.1 - LOGO.0);
    let place = Transform::from_translate(-LOGO.0, -LOGO.0).post_scale(scale, scale);
    if let Some(logo) = logo(size >= EYE_FROM) {
        pixmap.fill_path(&logo, &paint, FillRule::EvenOdd, place, None);
    }
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

pub fn make(rgba: [u8; 4]) -> Result<HICON> {
    let size = small_icon_size();
    let pixels = draw(rgba, size);
    unsafe {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32), // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let screen = GetDC(None);
        let color = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        ReleaseDC(None, screen);
        let color = color.context("creating the icon bitmap")?;
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, pixels.len());
        for (dst, src) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            *dst = [src[2], src[1], src[0], src[3]]; // BGRA
        }
        // The alpha channel does the masking; the mask only has to exist.
        let mask_bits = vec![0u8; size.div_ceil(16) as usize * 2 * size as usize];
        let mask = CreateBitmap(
            size as i32,
            size as i32,
            1,
            1,
            Some(mask_bits.as_ptr() as *const _),
        );
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.context("creating the tray icon")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The alpha of the pixel at a point of the logo's drawing.
    fn alpha(px: &[u8], size: usize, (x, y): (f32, f32)) -> u8 {
        let at = |v: f32| ((v - LOGO.0) / (LOGO.1 - LOGO.0) * size as f32) as usize;
        px[(at(y) * size + at(x)) * 4 + 3]
    }

    #[test]
    fn the_icon_is_the_logo_in_one_colour() {
        for size in [16, 20, 24, 32, 48] {
            let px = draw(IDLE, size);
            let alpha = |point| alpha(&px, size as usize, point);
            for corner in [(25.0, 25.0), (215.0, 25.0), (25.0, 215.0), (215.0, 215.0)] {
                assert!(alpha(corner) > 150, "corner {corner:?} at {size}");
            }
            assert_eq!(alpha((104.0, 142.0)), 255, "the pointer at {size}");
            assert_eq!(alpha((120.0, 25.0)), 0, "between two corners at {size}");
            assert_eq!(alpha((190.0, 100.0)), 0, "beside the pointer at {size}");
            assert!(
                px.as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] == 255)
                    .all(|p| *p == IDLE),
                "one colour at {size}"
            );
        }
    }

    #[test]
    fn a_small_icon_has_no_eye() {
        let eye = (100.0, 112.0);
        assert_eq!(alpha(&draw(IDLE, 24), 24, eye), 255);
        assert!(alpha(&draw(IDLE, 48), 48, eye) < 60);
    }
}
