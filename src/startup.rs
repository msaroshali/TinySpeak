//! Windows HKCU Run registry helper (Launch on Windows Startup) + Windows system theme detection.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ,
};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "TinySpeak";

pub fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub = to_wide(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let val_name = to_wide(VALUE_NAME);
        let mut data_len: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut data_len,
        );
        RegCloseKey(hkey);
        status == ERROR_SUCCESS && data_len > 2
    }
}

pub fn set_startup_enabled(enabled: bool) -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let cmd = format!("\"{}\"", exe.display());
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub = to_wide(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let val_name = to_wide(VALUE_NAME);
        let ok = if enabled {
            let wide_cmd = to_wide(&cmd);
            let bytes_len = (wide_cmd.len() * 2) as u32;
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide_cmd.as_ptr() as *const u8,
                bytes_len,
            ) == ERROR_SUCCESS
        } else {
            let st = RegDeleteValueW(hkey, val_name.as_ptr());
            st == ERROR_SUCCESS || st == 2 // ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(hkey);
        ok
    }
}

/// Detect Windows 10/11 system dark mode (true = dark, false = light).
pub fn detect_windows_dark_mode() -> bool {
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return true;
        }
        let val_name = to_wide("AppsUseLightTheme");
        let mut reg_type: u32 = 0;
        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            (&mut data as *mut u32) as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        if status == ERROR_SUCCESS && reg_type == REG_DWORD {
            data == 0
        } else {
            true
        }
    }
}
