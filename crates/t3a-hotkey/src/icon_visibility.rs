//! Is the Type3arabi switch icon kept visible on the taskbar? Read-only.
//!
//! Windows records each notification icon the user can show or hide under
//! `HKCU\Control Panel\NotifyIconSettings\<id>`: `ExecutablePath` (a known-folder GUID + the rest
//! of the path for Program Files) and `IsPromoted` = 1 once the user switched it on in Taskbar
//! settings → Other system tray icons. Only the user may change it (Microsoft's notification-area
//! guidance), so this module never writes; the Settings app only reads it to say "done" (docs/05
//! §6.2).
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

/// Does a recorded `ExecutablePath` belong to the installed companion (`…\Type3arabi\t3a-hotkey.exe`)?
/// Development builds (`…\target\release\t3a-hotkey.exe`) do not count.
pub fn is_installed_companion(path: &str) -> bool {
    path.to_ascii_lowercase()
        .replace('/', "\\")
        .ends_with("\\type3arabi\\t3a-hotkey.exe")
}

/// `Some(true)` when the installed companion's icon is kept visible, `Some(false)` when Windows
/// knows the icon but keeps it behind ^, `None` when Windows has not recorded it yet.
pub fn installed_icon_promoted() -> Option<bool> {
    let mut found = None;
    // SAFETY: read-only keys opened and closed here; every buffer and size pair matches.
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\NotifyIconSettings"),
            None,
            KEY_READ,
            &mut root,
        )
        .is_err()
        {
            return None;
        }
        for i in 0..4096u32 {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(
                root,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            let sub = PCWSTR(name.as_ptr());
            let mut path = [0u16; 1024];
            let mut size = (path.len() * 2) as u32;
            if RegGetValueW(
                root,
                sub,
                w!("ExecutablePath"),
                RRF_RT_REG_SZ,
                None,
                Some(path.as_mut_ptr().cast()),
                Some(&mut size),
            )
            .is_err()
            {
                continue;
            }
            let n = (size as usize / 2).saturating_sub(1);
            if !is_installed_companion(&String::from_utf16_lossy(&path[..n])) {
                continue;
            }
            let mut promoted = 0u32;
            let mut size = 4u32;
            let ok = RegGetValueW(
                root,
                sub,
                w!("IsPromoted"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut promoted as *mut u32).cast()),
                Some(&mut size),
            )
            .is_ok();
            found = Some(ok && promoted == 1);
            break;
        }
        let _ = RegCloseKey(root);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::is_installed_companion;

    #[test]
    fn only_the_installed_companion_counts() {
        assert!(is_installed_companion(
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Type3arabi\t3a-hotkey.exe"
        ));
        assert!(is_installed_companion(r"D:\Apps\TYPE3ARABI\T3A-HOTKEY.EXE"));
        assert!(!is_installed_companion(
            r"C:\Dev\type3arabi\target\release\t3a-hotkey.exe"
        ));
    }
}
