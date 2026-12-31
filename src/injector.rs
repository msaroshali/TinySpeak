//! Native Win32 text injection (SendInput Unicode + Clipboard paste with save/restore),
//! browser/app launching, smart leading-space detection, and audio feedback beeps.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::Debug::Beep;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_MENU, VK_RCONTROL, VK_RETURN,
    VK_RMENU, VK_SHIFT, VK_V,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_SHOWNORMAL};

const CF_UNICODETEXT: u32 = 13;
const LEADING_SPACE_WINDOW_SEC: f64 = 45.0;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn get_foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

pub fn should_prepend_space(
    new_text: &str,
    is_url_text: bool,
    smart_space_enabled: bool,
    same_window: bool,
    seconds_since_last: f64,
    last_text: &str,
) -> bool {
    if !smart_space_enabled || is_url_text || !same_window {
        return false;
    }
    if seconds_since_last > LEADING_SPACE_WINDOW_SEC || last_text.is_empty() {
        return false;
    }
    let last_ch = match last_text.chars().last() {
        Some(c) => c,
        None => return false,
    };
    if last_ch.is_whitespace() || matches!(last_ch, '/' | '\\' | '(' | '[' | '{' | '"' | '\'') {
        return false;
    }
    let first_ch = match new_text.chars().next() {
        Some(c) => c,
        None => return false,
    };
    if first_ch.is_whitespace() || "/.,!?;:)]}'\"".contains(first_ch) {
        return false;
    }
    true
}

fn send_vk(vk: u16, key_up: bool) {
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32);
    }
}

fn release_modifiers() {
    for vk in [
        VK_RMENU,
        VK_LMENU,
        VK_MENU,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_CONTROL,
        VK_SHIFT,
    ] {
        unsafe {
            if (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 {
                send_vk(vk, true);
            }
        }
    }
}

fn get_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return None;
        }
        let res = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            GlobalUnlock(handle);
            Some(text)
        })();
        CloseClipboard();
        res
    }
}

fn set_clipboard_text(text: &str) -> bool {
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return false;
        }
        let ok = (|| {
            EmptyClipboard();
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = wide.len() * 2;
            let h_mem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if h_mem.is_null() {
                return false;
            }
            let ptr = GlobalLock(h_mem) as *mut u16;
            if ptr.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            GlobalUnlock(h_mem);
            !SetClipboardData(CF_UNICODETEXT, h_mem).is_null()
        })();
        CloseClipboard();
        ok
    }
}

pub fn type_via_sendinput(text: &str) {
    if text.is_empty() {
        return;
    }
    release_modifiers();
    let mut inputs: Vec<INPUT> = Vec::with_capacity(text.len() * 2);
    for code_unit in text.encode_utf16() {
        if code_unit == 0x000A {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_RETURN,
                        wScan: 0,
                        dwFlags: 0,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_RETURN,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            continue;
        }
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: code_unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: code_unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    if !inputs.is_empty() {
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }
}

pub fn type_via_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    release_modifiers();
    let prev = get_clipboard_text();
    if !set_clipboard_text(text) {
        type_via_sendinput(text);
        return;
    }
    thread::sleep(Duration::from_millis(20));
    send_vk(VK_CONTROL, false);
    send_vk(VK_V, false);
    send_vk(VK_V, true);
    send_vk(VK_CONTROL, true);

    if let Some(old) = prev {
        thread::sleep(Duration::from_millis(140));
        set_clipboard_text(&old);
    }
}

pub fn press_enter() {
    send_vk(VK_RETURN, false);
    send_vk(VK_RETURN, true);
}

pub fn inject_text(text: &str, method: &str, press_enter_after: bool) {
    if text.is_empty() {
        return;
    }
    match method {
        "clipboard" => type_via_clipboard(text),
        "sendinput" => type_via_sendinput(text),
        _ => {
            if text.chars().count() <= 60 && !text.contains('\n') {
                type_via_sendinput(text);
            } else {
                type_via_clipboard(text);
            }
        }
    }
    if press_enter_after {
        thread::sleep(Duration::from_millis(30));
        press_enter();
    }
}

pub fn open_url(url: &str) {
    unsafe {
        let op = to_wide("open");
        let target = to_wide(url);
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_path(path: &Path) {
    let s = path.to_string_lossy();
    open_url(&s);
}

pub fn launch_app(command: &str) {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return;
    }
    let parts = split_windows_cmd(trimmed);
    if parts.is_empty() {
        return;
    }
    let _ = Command::new(&parts[0]).args(&parts[1..]).spawn();
}

fn split_windows_cmd(cmd: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in cmd.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

pub fn beep_async(enabled: bool, freq: u32, duration_ms: u32) {
    if !enabled {
        return;
    }
    thread::spawn(move || unsafe {
        Beep(freq, duration_ms);
    });
}
