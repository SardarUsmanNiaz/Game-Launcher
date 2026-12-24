//! Windows power plans.

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS};
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme};

pub const HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

pub fn format_guid(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

pub fn parse_guid(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)
}

pub fn same(a: &GUID, b: &GUID) -> bool {
    format_guid(a) == format_guid(b)
}

pub fn active() -> Option<GUID> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(std::ptr::null_mut(), &mut p) != ERROR_SUCCESS || p.is_null() {
            return None;
        }
        let g = *p;
        LocalFree(p as _);
        Some(g)
    }
}

pub fn set_active(g: &GUID) -> bool {
    unsafe { PowerSetActiveScheme(std::ptr::null_mut(), g) == ERROR_SUCCESS }
}

pub fn name(g: &GUID) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 256];
        let mut size = (buf.len() * 2) as u32;
        let r = PowerReadFriendlyName(
            std::ptr::null_mut(), g, std::ptr::null(), std::ptr::null(), buf.as_mut_ptr() as _, &mut size,
        );
        (r == ERROR_SUCCESS).then(|| crate::from_wide(&buf))
    }
}

/// Laptops with modern standby often have no High Performance plan at all.
pub fn exists(g: &GUID) -> bool {
    name(g).is_some_and(|n| !n.is_empty())
}

/// Ryzen chips with 3D V-Cache on only one of two core groups need Windows to
/// park the other group while gaming. The High Performance plan stops that.
pub fn high_performance_hurts(cpu_name: &str) -> bool {
    let n = cpu_name.to_ascii_uppercase();
    n.contains("X3D") && ["7900", "7950", "9900", "9950"].iter().any(|m| n.contains(m))
}

pub fn cpu_name() -> String {
    crate::proc::reg_string(
        windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .unwrap_or_default()
    .trim()
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_round_trip() {
        let s = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
        assert_eq!(format_guid(&parse_guid(s).unwrap()), s);
        assert!(parse_guid("nope").is_none());
    }

    #[test]
    fn only_dual_group_x3d_chips_are_flagged() {
        assert!(high_performance_hurts("AMD Ryzen 9 7950X3D 16-Core Processor"));
        assert!(high_performance_hurts("AMD Ryzen 9 9900X3D 12-Core Processor"));
        assert!(!high_performance_hurts("AMD Ryzen 7 9800X3D 8-Core Processor"));
        assert!(!high_performance_hurts("AMD Ryzen 5 5600X 6-Core Processor"));
    }
}
