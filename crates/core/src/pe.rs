//! Facts read straight from a program file.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

/// `Some(true)` for a windowed program, `Some(false)` for a console one, `None` if it isn't a program.
pub fn is_windowed(path: &Path) -> Option<bool> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 64];
    f.read_exact(&mut head).ok()?;
    if &head[..2] != b"MZ" {
        return None;
    }
    let at = u32::from_le_bytes(head[60..64].try_into().unwrap());
    f.seek(SeekFrom::Start(at as u64)).ok()?;
    let mut nt = [0u8; 96];
    f.read_exact(&mut nt).ok()?;
    if &nt[..4] != b"PE\0\0" {
        return None;
    }
    // Same offset in 32 and 64-bit headers.
    Some(u16::from_le_bytes(nt[92..94].try_into().unwrap()) == 2)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Version {
    pub product: String,
    pub description: String,
    pub company: String,
}

pub fn version(path: &Path) -> Version {
    let w = marquee_sys::wide(path);
    let mut v = Version::default();
    unsafe {
        let size = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 4 << 20 {
            return v;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as _) == 0 {
            return v;
        }
        let ask = |name: &str| -> Option<(*const u16, u32)> {
            let n = marquee_sys::wide(name);
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            (VerQueryValueW(buf.as_ptr() as _, n.as_ptr(), &mut p, &mut len) != 0 && len > 0 && !p.is_null()).then_some((p as *const u16, len))
        };
        let Some((langs, bytes)) = ask(r"\VarFileInfo\Translation") else { return v };
        let langs = std::slice::from_raw_parts(langs, (bytes / 2) as usize);
        for l in langs.chunks_exact(2) {
            let get = |field: &str| {
                ask(&format!(r"\StringFileInfo\{:04x}{:04x}\{field}", l[0], l[1]))
                    .map(|(p, n)| marquee_sys::from_wide(std::slice::from_raw_parts(p, n as usize)).trim().to_string())
                    .unwrap_or_default()
            };
            v = Version { product: get("ProductName"), description: get("FileDescription"), company: get("CompanyName") };
            if !v.product.is_empty() {
                break;
            }
        }
    }
    v
}
