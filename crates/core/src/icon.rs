//! A program's own icon, for games without any art.

use std::path::Path;
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BI_RGB, DIB_RGB_COLORS};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

/// Plain (not premultiplied) RGBA, square.
pub fn extract(exe: &Path, size: i32) -> Option<image::RgbaImage> {
    let w = arcglow_sys::wide(exe);
    if w.len() > 260 {
        return None;
    }
    let mut path = [0u16; 260];
    path[..w.len()].copy_from_slice(&w);
    unsafe {
        let mut icon: HICON = std::ptr::null_mut();
        let n = PrivateExtractIconsW(path.as_ptr(), 0, size, size, &mut icon, std::ptr::null_mut(), 1, 0);
        if n == 0 || n == u32::MAX || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(icon, &mut info);
        DestroyIcon(icon);
        if ok == 0 {
            return None;
        }
        let img = pixels(info.hbmColor);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        img
    }
}

unsafe fn pixels(bmp: *mut core::ffi::c_void) -> Option<image::RgbaImage> {
    let mut b: BITMAP = std::mem::zeroed();
    if bmp.is_null() || GetObjectW(bmp, std::mem::size_of::<BITMAP>() as i32, &mut b as *mut _ as _) == 0 {
        return None;
    }
    let (w, h) = (b.bmWidth, b.bmHeight);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of_val(&bi.bmiHeader) as u32;
    (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount, bi.bmiHeader.biCompression) = (w, -h, 1, 32, BI_RGB);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(std::ptr::null_mut());
    let lines = GetDIBits(dc, bmp, 0, h as u32, buf.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
    ReleaseDC(std::ptr::null_mut(), dc);
    if lines == 0 {
        return None;
    }
    // Very old icons carry no transparency at all.
    let opaque = buf.chunks_exact(4).all(|p| p[3] == 0);
    for p in buf.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, buf)
}
