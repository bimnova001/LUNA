//! HKCU Run entry so the agent starts with Windows.

use std::path::Path;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "BIMWallpaper";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Write or remove the Run entry. `enabled = true` stores `"<exe>"`.
pub fn set_enabled(exe: &Path, enabled: bool) -> std::io::Result<()> {
    let subkey = wide(RUN_KEY);
    let mut key = HKEY::default();
    // SAFETY: `subkey` is NUL-terminated and `key` is valid storage.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status.is_err() {
        return Err(std::io::Error::other(format!(
            "cannot open HKCU\\{RUN_KEY}: {status:?}"
        )));
    }

    let value = wide(VALUE);
    let result = if enabled {
        let command = format!("\"{}\"", exe.display());
        let data = wide(&command);
        // SAFETY: key is open for writing; `data` outlives the call.
        unsafe {
            RegSetValueExW(
                key,
                PCWSTR(value.as_ptr()),
                None,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    data.as_ptr().cast::<u8>(),
                    data.len() * 2,
                )),
            )
        }
    } else {
        // SAFETY: key is open for writing; deleting a missing value is fine.
        let status = unsafe { RegDeleteValueW(key, PCWSTR(value.as_ptr())) };
        if status == ERROR_FILE_NOT_FOUND {
            // SAFETY: the handle is closed exactly once, here.
            unsafe {
                let _ = RegCloseKey(key);
            };
            return Ok(());
        }
        status
    };
    // SAFETY: the key handle was opened above and is closed exactly once.
    unsafe {
        let _ = RegCloseKey(key);
    };

    if result.is_err() {
        return Err(std::io::Error::other(format!(
            "cannot write HKCU\\{RUN_KEY}\\{VALUE}: {result:?}"
        )));
    }
    Ok(())
}

pub fn is_enabled() -> bool {
    let subkey = wide(RUN_KEY);
    let mut key = HKEY::default();
    // SAFETY: `subkey` is NUL-terminated and `key` is valid storage.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status.is_err() {
        return false;
    }
    let value = wide(VALUE);
    // SAFETY: key is open; a null data pointer asks only for existence.
    let status = unsafe { RegQueryValueExW(key, PCWSTR(value.as_ptr()), None, None, None, None) };
    // SAFETY: the handle is closed exactly once.
    unsafe {
        let _ = RegCloseKey(key);
    };
    status.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn enabling_and_disabling_roundtrips() {
        let was_enabled = is_enabled();
        let exe = std::env::current_exe().expect("current exe");

        set_enabled(&exe, true).expect("enable");
        assert!(is_enabled());
        set_enabled(&exe, false).expect("disable");
        assert!(!is_enabled());
        // Disabling twice must stay quiet.
        set_enabled(&exe, false).expect("disable again");

        if was_enabled {
            set_enabled(&exe, true).expect("restore");
        }
    }
}
