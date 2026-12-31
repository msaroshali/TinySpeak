//! Pure Win32 system tray icon, popup menu, global keyboard/mouse hooks, Esc cancel,
//! idle RAM auto-unload, config hot-reload, and TinyASR background transcription worker.

use crate::asr::TinyAsrEngine;
use crate::audio::AudioRecorder;
use crate::config::{
    append_log_line, get_config_mtimes, load_config, save_session_history, save_settings,
    session_history_path, AppConfig, HistoryEntry,
};
use crate::custom_words::CustomWordProcessor;
use crate::hotkeys::{format_hotkey, is_mouse_hotkey, vk_to_token, HotkeyMatcher};
use crate::injector::{
    beep_async, get_foreground_hwnd, inject_text, launch_app, open_path, open_url,
    should_prepend_space,
};
use crate::overlay::StatusOverlay;
use crate::router::{CommandRouter, RouteKind};

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetMenuDefaultItem, SetTimer, SetWindowsHookExW, TrackPopupMenu, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, HICON, ICONINFO, KBDLLHOOKSTRUCT, MF_SEPARATOR, MF_STRING, MSG,
    MSLLHOOKSTRUCT, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP,
    WM_COMMAND, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
};

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_HOOK_DOWN: u32 = WM_APP + 2;
const WM_HOOK_UP: u32 = WM_APP + 3;
const WM_HOOK_CANCEL: u32 = WM_APP + 4;
const WM_TRAY_STATE: u32 = WM_APP + 5;

const TIMER_WATCHDOG: usize = 10;

const CMD_OPEN_SETTINGS: usize = 1001;
const CMD_TOGGLE_MODE: usize = 1002;
const CMD_TOGGLE_CMDS: usize = 1003;
const CMD_RELOAD_CFG: usize = 1004;
const CMD_UNLOAD_RAM: usize = 1005;
const CMD_OPEN_LOG: usize = 1006;
const CMD_QUIT: usize = 1007;

const STATE_READY: usize = 0;
const STATE_LISTENING: usize = 1;
const STATE_THINKING: usize = 2;
const STATE_UNLOADED: usize = 3;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Render a clean 32x32 antialiased-style circular mic HICON in memory (zero external .ico files).
unsafe fn create_mic_icon(r: u8, g: u8, b: u8) -> HICON {
    const SIZE: i32 = 32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [std::mem::zeroed()],
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbm_color = CreateDIBSection(
        std::ptr::null_mut(),
        &bmi,
        DIB_RGB_COLORS,
        &mut bits,
        std::ptr::null_mut(),
        0,
    );
    if !bits.is_null() {
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize);
        let cx = 15.5f32;
        let cy = 15.5f32;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let mut col: u32 = 0x0000_0000;
                if dist <= 14.5 {
                    if dist >= 13.0 {
                        col = 0xFFFF_FFFF; // crisp white ring
                    } else {
                        col = (0xFFu32 << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                    }
                    // Draw minimalist white mic glyph in center
                    let in_capsule = (x >= 13 && x <= 18 && y >= 7 && y <= 17)
                        || ((dx * dx + (y as f32 - 17.0).powi(2)) <= 9.0 && y >= 15)
                        || ((dx * dx + (y as f32 - 8.5).powi(2)) <= 9.0 && y <= 10);
                    let arc_r = (dx * dx + (y as f32 - 16.5).powi(2)).sqrt();
                    let in_arc = y >= 16 && (arc_r - 5.5).abs() <= 0.9;
                    let in_stem = (x == 15 || x == 16) && (22..=25).contains(&y);
                    let in_base = (12..=19).contains(&x) && y == 25;
                    if in_capsule || in_arc || in_stem || in_base {
                        col = 0xFFFF_FFFF;
                    }
                }
                px[(y * SIZE + x) as usize] = col;
            }
        }
    }
    let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, std::ptr::null());
    let ii = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&ii);
    DeleteObject(hbm_color);
    DeleteObject(hbm_mask);
    hicon
}

struct SharedState {
    root_dir: PathBuf,
    cfg: AppConfig,
    mtimes: (u64, u64, u64),
    engine: TinyAsrEngine,
    custom_words: CustomWordProcessor,
    router: CommandRouter,
    recorder: AudioRecorder,
    overlay: StatusOverlay,
    history: VecDeque<HistoryEntry>,
    busy: bool,
    cancelled_hold: bool,
    last_activity: Instant,
    last_typed_time: Instant,
    last_typed_hwnd: isize,
    last_typed_text: String,
    hwnd: isize,
    icons: [isize; 4],
    mouse_hook: isize,
}

static APP_STATE: Mutex<Option<Arc<Mutex<SharedState>>>> = Mutex::new(None);
static HOOK_MATCHER: Mutex<Option<HotkeyMatcher>> = Mutex::new(None);
static HOOK_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static HOOK_RECORDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn get_app() -> Option<Arc<Mutex<SharedState>>> {
    APP_STATE.lock().ok().and_then(|g| g.clone())
}

fn spawn_settings_window() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg("--settings").spawn();
    }
}

fn spawn_settings_window_on_packs() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).args(["--settings", "--tab=settings"]).spawn();
    }
}

pub fn run_tray_app(root_dir: PathBuf) {
    let cfg = load_config(&root_dir);
    let mtimes = get_config_mtimes(&root_dir);
    let engine = TinyAsrEngine::new(
        cfg.resolve_path(&cfg.settings.model_path),
        cfg.resolve_path(&cfg.settings.vad_path),
        cfg.settings.language.clone(),
        cfg.settings.threads,
        cfg.settings.beam,
    );
    let custom_words = CustomWordProcessor::new(&cfg.custom_words, &cfg.commands);
    let router = CommandRouter::new(&cfg.commands, &cfg.settings, &cfg.custom_words);
    let recorder = AudioRecorder::new();
    let overlay = StatusOverlay::new(cfg.settings.show_overlay, recorder.level_handle());

    if let Ok(mut hm) = HOOK_MATCHER.lock() {
        *hm = Some(HotkeyMatcher::new(&cfg.settings.hotkey));
    }

    let icons = unsafe {
        [
            create_mic_icon(22, 163, 74) as isize,   // ready (green)
            create_mic_icon(220, 38, 38) as isize,   // listening (red)
            create_mic_icon(217, 119, 6) as isize,   // thinking (amber)
            create_mic_icon(100, 116, 139) as isize, // unloaded (slate)
        ]
    };

    let state = Arc::new(Mutex::new(SharedState {
        root_dir: root_dir.clone(),
        cfg: cfg.clone(),
        mtimes,
        engine,
        custom_words,
        router,
        recorder,
        overlay,
        history: VecDeque::with_capacity(40),
        busy: false,
        cancelled_hold: false,
        last_activity: Instant::now(),
        last_typed_time: Instant::now(),
        last_typed_hwnd: 0,
        last_typed_text: String::new(),
        hwnd: 0,
        icons,
        mouse_hook: 0,
    }));

    if let Ok(mut g) = APP_STATE.lock() {
        *g = Some(Arc::clone(&state));
    }

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(std::ptr::null());
        let cls_name = to_wide("TinySpeakTrayHiddenWnd");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            to_wide("TinySpeak").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        HOOK_HWND.store(hwnd as isize, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut st) = state.lock() {
            st.hwnd = hwnd as isize;
        }

        // Add system tray icon
        add_tray_icon(hwnd, icons[STATE_UNLOADED] as HICON, "TinySpeak - Loading...");

        // Install low-level keyboard hook (and mouse hook only if mouse hotkey is active)
        let kb_hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), hinst, 0);
        sync_mouse_hook(&state, hinst);

        // 2-second watchdog timer (fast config/model hot-reload + idle RAM auto-unload)
        SetTimer(hwnd, TIMER_WATCHDOG, 2000, None);

        // Warm-load TinyASR in background so tray appears instantaneously
        let warm_state = Arc::clone(&state);
        thread::spawn(move || {
            let missing_models = {
                if let Ok(st) = warm_state.lock() {
                    !st.engine.model_path.exists() || !st.engine.vad_path.exists()
                } else {
                    false
                }
            };
            if missing_models {
                if let Ok(st) = warm_state.lock() {
                    append_log_line(
                        &st.root_dir,
                        "[INFO] First launch: no TinyASR pack found yet — opening Settings to download one.",
                    );
                    st.overlay.show("Welcome! Download a Speech Pack in Settings", 0x15803D, 3500, false);
                }
                spawn_settings_window_on_packs();
                return;
            }

            let t0 = Instant::now();
            let res = {
                if let Ok(mut st) = warm_state.lock() {
                    st.engine.load()
                } else {
                    Err("State lock error".into())
                }
            };
            if let Ok(st) = warm_state.lock() {
                match res {
                    Ok(()) => {
                        let ms = t0.elapsed().as_millis();
                        let hk = format_hotkey(&st.cfg.settings.hotkey);
                        append_log_line(
                            &st.root_dir,
                            &format!(
                                "[INFO] TinyASR loaded in {ms} ms (v{}, hotkey={})",
                                TinyAsrEngine::version(),
                                st.cfg.settings.hotkey
                            ),
                        );
                        st.overlay.show(&format!("TinySpeak Ready ({hk})"), 0x15803D, 2000, false);
                        PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, STATE_READY, 0);
                    }
                    Err(err) => {
                        append_log_line(&st.root_dir, &format!("[ERROR] {err}"));
                        st.overlay.show(&format!("Load error: {err}"), 0x991B1B, 4000, false);
                    }
                }
            }
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean shutdown
        KillTimer(hwnd, TIMER_WATCHDOG);
        if !kb_hook.is_null() {
            UnhookWindowsHookEx(kb_hook);
        }
        if let Ok(mut st) = state.lock() {
            if st.mouse_hook != 0 {
                UnhookWindowsHookEx(st.mouse_hook as HHOOK);
                st.mouse_hook = 0;
            }
            st.recorder.cancel();
            st.engine.unload();
            st.overlay.close();
            for ic in st.icons {
                if ic != 0 {
                    DestroyIcon(ic as HICON);
                }
            }
        }
        remove_tray_icon(hwnd);
        let _ = std::fs::remove_file(session_history_path());
    }
}

unsafe fn sync_mouse_hook(state: &Arc<Mutex<SharedState>>, hinst: HINSTANCE) {
    if let Ok(mut st) = state.lock() {
        let want = is_mouse_hotkey(&st.cfg.settings.hotkey);
        if want && st.mouse_hook == 0 {
            let h = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hinst, 0);
            st.mouse_hook = h as isize;
        } else if !want && st.mouse_hook != 0 {
            UnhookWindowsHookEx(st.mouse_hook as HHOOK);
            st.mouse_hook = 0;
        }
    }
}

unsafe fn build_nid(hwnd: HWND, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY_ICON;
    nid.hIcon = icon;
    let wide = to_wide(tip);
    let max_len = nid.szTip.len().min(wide.len());
    nid.szTip[..max_len].copy_from_slice(&wide[..max_len]);
    nid
}

unsafe fn add_tray_icon(hwnd: HWND, icon: HICON, tip: &str) {
    let nid = build_nid(hwnd, icon, tip);
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_icon(hwnd: HWND, icon: HICON, tip: &str) {
    let nid = build_nid(hwnd, icon, tip);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe extern "system" fn kb_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        let wp = wparam as u32;
        let is_down = wp == WM_KEYDOWN || wp == WM_SYSKEYDOWN;
        let is_up = wp == WM_KEYUP || wp == WM_SYSKEYUP;

        if is_down && kb.vkCode == 0x1B && HOOK_RECORDING.load(std::sync::atomic::Ordering::Relaxed) {
            let hwnd = HOOK_HWND.load(std::sync::atomic::Ordering::Relaxed);
            if hwnd != 0 {
                PostMessageW(hwnd as HWND, WM_HOOK_CANCEL, 0, 0);
            }
            return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
        }

        if let Some(tok) = vk_to_token(kb.vkCode) {
            if let Ok(mut guard) = HOOK_MATCHER.lock() {
                if let Some(m) = guard.as_mut() {
                    let hwnd = HOOK_HWND.load(std::sync::atomic::Ordering::Relaxed);
                    if is_down && m.on_key_press(&tok) && hwnd != 0 {
                        PostMessageW(hwnd as HWND, WM_HOOK_DOWN, 0, 0);
                    } else if is_up && m.on_key_release(&tok) && hwnd != 0 {
                        PostMessageW(hwnd as HWND, WM_HOOK_UP, 0, 0);
                    }
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let wp = wparam as u32;
        if wp == WM_XBUTTONDOWN || wp == WM_XBUTTONUP {
            let ms = &*(lparam as *const MSLLHOOKSTRUCT);
            let xbtn = (ms.mouseData >> 16) & 0xFFFF;
            let tok = match xbtn {
                1 => Some("mouse_x1"),
                2 => Some("mouse_x2"),
                _ => None,
            };
            if let Some(t) = tok {
                let pressed = wp == WM_XBUTTONDOWN;
                if let Ok(mut guard) = HOOK_MATCHER.lock() {
                    if let Some(m) = guard.as_mut() {
                        let (act, deact) = m.on_mouse_button(t, pressed);
                        let hwnd = HOOK_HWND.load(std::sync::atomic::Ordering::Relaxed);
                        if act && hwnd != 0 {
                            PostMessageW(hwnd as HWND, WM_HOOK_DOWN, 0, 0);
                        } else if deact && hwnd != 0 {
                            PostMessageW(hwnd as HWND, WM_HOOK_UP, 0, 0);
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

fn reload_config_locked(st: &mut SharedState, silent: bool) -> bool {
    let old_paths = (st.cfg.settings.model_path.clone(), st.cfg.settings.vad_path.clone());
    st.cfg = load_config(&st.root_dir);
    st.mtimes = get_config_mtimes(&st.root_dir);
    st.custom_words = CustomWordProcessor::new(&st.cfg.custom_words, &st.cfg.commands);
    st.router = CommandRouter::new(&st.cfg.commands, &st.cfg.settings, &st.cfg.custom_words);
    st.overlay.set_enabled(st.cfg.settings.show_overlay);

    if let Ok(mut hm) = HOOK_MATCHER.lock() {
        if let Some(m) = hm.as_mut() {
            m.set_spec(&st.cfg.settings.hotkey);
        }
    }

    let new_paths = (st.cfg.settings.model_path.clone(), st.cfg.settings.vad_path.clone());
    let newly_available = !st.engine.is_loaded()
        && st.cfg.resolve_path(&new_paths.0).exists()
        && st.cfg.resolve_path(&new_paths.1).exists();
    let model_changed = new_paths != old_paths || newly_available;
    if model_changed {
        st.engine.unload();
        st.engine = TinyAsrEngine::new(
            st.cfg.resolve_path(&st.cfg.settings.model_path),
            st.cfg.resolve_path(&st.cfg.settings.vad_path),
            st.cfg.settings.language.clone(),
            st.cfg.settings.threads,
            st.cfg.settings.beam,
        );
        unsafe {
            PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, STATE_UNLOADED, 0);
        }
    } else {
        st.engine.language = st.cfg.settings.language.clone();
        st.engine.beam = st.cfg.settings.beam.max(1);
        st.engine.set_threads(st.cfg.settings.threads);
    }

    if !silent && !model_changed {
        st.overlay.show("Config reloaded", 0x15803D, 1400, false);
    }
    model_changed
}

fn warm_load_model_async(state: &Arc<Mutex<SharedState>>) {
    let warm_state = Arc::clone(state);
    thread::spawn(move || {
        let t0 = Instant::now();
        let res = {
            if let Ok(mut st) = warm_state.lock() {
                if st.busy || st.recorder.is_recording() {
                    return;
                }
                st.engine.load()
            } else {
                Err("State lock error".into())
            }
        };
        if let Ok(st) = warm_state.lock() {
            match res {
                Ok(()) => {
                    let ms = t0.elapsed().as_millis();
                    let pack_name = std::path::Path::new(&st.cfg.settings.model_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("model");
                    let lang = &st.cfg.settings.language;
                    append_log_line(
                        &st.root_dir,
                        &format!("[INFO] Switched to {pack_name} ({lang}) in {ms} ms"),
                    );
                    st.overlay.show(&format!("Model ready: {pack_name} ({lang})"), 0x15803D, 2000, false);
                    unsafe {
                        PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, STATE_READY, 0);
                    }
                }
                Err(err) => {
                    append_log_line(&st.root_dir, &format!("[ERROR] Model switch failed: {err}"));
                    st.overlay.show(&format!("Model error: {err}"), 0x991B1B, 3500, false);
                }
            }
        }
    });
}

fn maybe_hot_reload(state: &Arc<Mutex<SharedState>>) {
    let (changed, model_changed) = if let Ok(mut st) = state.lock() {
        let cur = get_config_mtimes(&st.root_dir);
        if cur != st.mtimes {
            let mc = reload_config_locked(&mut st, true);
            (true, mc)
        } else {
            (false, false)
        }
    } else {
        (false, false)
    };
    if changed {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            sync_mouse_hook(state, hinst);
        }
        if model_changed {
            warm_load_model_async(state);
        }
    }
}

fn handle_hotkey_down(state: &Arc<Mutex<SharedState>>) {
    maybe_hot_reload(state);
    let mut stop_now = false;
    if let Ok(mut st) = state.lock() {
        if st.busy {
            return;
        }
        st.cancelled_hold = false;
        let is_hold = st.cfg.settings.trigger_mode.eq_ignore_ascii_case("hold");
        if is_hold {
            if !st.recorder.is_recording() {
                start_recording_locked(&mut st);
            }
        } else if st.recorder.is_recording() {
            stop_now = true;
        } else {
            start_recording_locked(&mut st);
        }
    }
    if stop_now {
        stop_and_process(state);
    }
}

fn handle_hotkey_up(state: &Arc<Mutex<SharedState>>) {
    let should_stop = if let Ok(mut st) = state.lock() {
        if st.cancelled_hold {
            st.cancelled_hold = false;
            false
        } else {
            st.cfg.settings.trigger_mode.eq_ignore_ascii_case("hold") && st.recorder.is_recording()
        }
    } else {
        false
    };
    if should_stop {
        stop_and_process(state);
    }
}

fn handle_cancel(state: &Arc<Mutex<SharedState>>) {
    if let Ok(mut st) = state.lock() {
        if !st.recorder.is_recording() {
            return;
        }
        st.recorder.cancel();
        HOOK_RECORDING.store(false, std::sync::atomic::Ordering::SeqCst);
        st.cancelled_hold = true;
        beep_async(st.cfg.settings.sound_feedback, 420, 60);
        st.overlay.show("Cancelled", 0x475569, 900, false);
        let next_st = if st.engine.is_loaded() { STATE_READY } else { STATE_UNLOADED };
        unsafe {
            PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, next_st, 0);
        }
    }
}

fn start_recording_locked(st: &mut SharedState) {
    let dev = st.cfg.settings.input_device.clone();
    let max_s = st.cfg.settings.max_record_seconds;
    match st.recorder.start(&dev, max_s) {
        Ok(()) => {
            HOOK_RECORDING.store(true, std::sync::atomic::Ordering::SeqCst);
            st.last_activity = Instant::now();
            beep_async(st.cfg.settings.sound_feedback, 880, 45);
            st.overlay.show("Listening... (Esc to cancel)", 0xB91C1C, 0, true);
            unsafe {
                PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, STATE_LISTENING, 0);
            }
        }
        Err(err) => {
            append_log_line(&st.root_dir, &format!("[ERROR] Mic error: {err}"));
            st.overlay.show(&format!("Mic error: {err}"), 0x991B1B, 2500, false);
        }
    }
}

fn stop_and_process(state: &Arc<Mutex<SharedState>>) {
    let captured = if let Ok(mut st) = state.lock() {
        HOOK_RECORDING.store(false, std::sync::atomic::Ordering::SeqCst);
        let (pcm, dur) = st.recorder.stop();
        beep_async(st.cfg.settings.sound_feedback, 620, 45);
        if dur < st.cfg.settings.min_record_seconds || pcm.is_empty() {
            st.overlay.hide();
            let next_st = if st.engine.is_loaded() { STATE_READY } else { STATE_UNLOADED };
            unsafe {
                PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, next_st, 0);
            }
            return;
        }
        st.busy = true;
        st.overlay.show("Transcribing...", 0xB45309, 0, false);
        unsafe {
            PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, STATE_THINKING, 0);
        }
        Some((pcm, dur))
    } else {
        None
    };

    if let Some((pcm, dur)) = captured {
        let worker_state = Arc::clone(state);
        thread::spawn(move || process_audio_worker(worker_state, pcm, dur));
    }
}

fn process_audio_worker(state: Arc<Mutex<SharedState>>, pcm: Vec<f32>, dur: f64) {
    let t0 = Instant::now();
    let result = {
        if let Ok(mut st) = state.lock() {
            let bias = st.custom_words.build_context_bias();
            let raw_res = st.engine.transcribe(&pcm, Some(&bias));
            st.last_activity = Instant::now();
            raw_res.map(|raw| {
                let corrected = st.custom_words.apply(&raw);
                let decision = st.router.route(&corrected);
                let action_str = decision.action_string();
                if !raw.is_empty() {
                    if st.history.len() >= 40 {
                        st.history.pop_front();
                    }
                    st.history.push_back(HistoryEntry {
                        raw: raw.clone(),
                        corrected: corrected.clone(),
                        action: action_str.clone(),
                    });
                    let hist_vec: Vec<HistoryEntry> = st.history.iter().cloned().collect();
                    save_session_history(&hist_vec);
                }
                let elapsed = t0.elapsed().as_millis();
                if !raw.is_empty() {
                    if st.cfg.settings.log_transcripts_to_disk {
                        append_log_line(
                            &st.root_dir,
                            &format!("[{dur:.2}s -> {elapsed}ms] raw='{raw}' | corrected='{corrected}' | action={action_str}"),
                        );
                    } else {
                        append_log_line(
                            &st.root_dir,
                            &format!("[{dur:.2}s -> {elapsed}ms] action={:?} (transcript logging off)", decision.kind),
                        );
                    }
                }
                (raw, decision, st.cfg.settings.clone())
            })
        } else {
            Err("Lock error".into())
        }
    };

    match result {
        Ok((raw, decision, settings)) => {
            if raw.is_empty() {
                if let Ok(st) = state.lock() {
                    st.overlay.hide();
                }
            } else {
                match decision.kind {
                    RouteKind::OpenUrl => {
                        if let Ok(mut st) = state.lock() {
                            st.last_typed_text.clear();
                            st.overlay.show(&format!("Opened: {}", decision.label), 0x15803D, 1500, false);
                        }
                        open_url(&decision.value);
                    }
                    RouteKind::LaunchApp => {
                        if let Ok(mut st) = state.lock() {
                            st.last_typed_text.clear();
                            st.overlay.show(&format!("Launched: {}", decision.label), 0x15803D, 1500, false);
                        }
                        launch_app(&decision.value);
                    }
                    RouteKind::TypeText => {
                        let cur_hwnd = get_foreground_hwnd();
                        let now = Instant::now();
                        let mut text_to_type = decision.value.clone();
                        if let Ok(st) = state.lock() {
                            let same = cur_hwnd != 0 && cur_hwnd == st.last_typed_hwnd;
                            let secs = now.saturating_duration_since(st.last_typed_time).as_secs_f64();
                            if should_prepend_space(
                                &text_to_type,
                                decision.is_url_text,
                                settings.smart_leading_space,
                                same,
                                secs,
                                &st.last_typed_text,
                            ) {
                                text_to_type.insert(0, ' ');
                            }
                        }

                        let press_enter = decision.is_url_text && settings.auto_press_enter_on_url;
                        inject_text(&text_to_type, &settings.injection_method, press_enter);

                        if let Ok(mut st) = state.lock() {
                            if press_enter || decision.is_url_text {
                                st.last_typed_text.clear();
                            } else {
                                st.last_typed_text = decision.value.clone();
                                st.last_typed_time = now;
                                st.last_typed_hwnd = cur_hwnd;
                            }
                            let preview = if decision.value.chars().count() <= 36 {
                                decision.value.clone()
                            } else {
                                let p: String = decision.value.chars().take(33).collect();
                                format!("{p}...")
                            };
                            st.overlay.show(&format!("Typed: {preview}"), 0x1E3A8A, 1400, false);
                        }
                    }
                    RouteKind::Noop => {
                        if let Ok(st) = state.lock() {
                            st.overlay.hide();
                        }
                    }
                }
            }
        }
        Err(err) => {
            if let Ok(st) = state.lock() {
                append_log_line(&st.root_dir, &format!("[ERROR] {err}"));
                st.overlay.show(&format!("Error: {err}"), 0x991B1B, 2500, false);
            }
        }
    }

    if let Ok(mut st) = state.lock() {
        st.busy = false;
        let next_st = if st.engine.is_loaded() { STATE_READY } else { STATE_UNLOADED };
        unsafe {
            PostMessageW(st.hwnd as HWND, WM_TRAY_STATE, next_st, 0);
        }
    }
}

unsafe fn show_tray_menu(hwnd: HWND, state: &Arc<Mutex<SharedState>>) {
    let (mode_label, cmds_label) = if let Ok(st) = state.lock() {
        let mode = st.cfg.settings.trigger_mode.to_uppercase();
        let cmds = if st.router.command_mode_enabled { "ON" } else { "OFF" };
        (
            format!("Mode: {mode}-to-talk (Switch)"),
            format!("Voice Commands: {cmds}"),
        )
    } else {
        ("Mode: Switch".into(), "Voice Commands".into())
    };

    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }
    let add = |id: usize, txt: &str| {
        let w = to_wide(txt);
        AppendMenuW(hmenu, MF_STRING, id, w.as_ptr());
    };
    add(CMD_OPEN_SETTINGS, "Settings & Custom Words...");
    SetMenuDefaultItem(hmenu, CMD_OPEN_SETTINGS as u32, 0);
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    add(CMD_TOGGLE_MODE, &mode_label);
    add(CMD_TOGGLE_CMDS, &cmds_label);
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    add(CMD_RELOAD_CFG, "Reload Config");
    add(CMD_UNLOAD_RAM, "Unload Model (Free RAM)");
    add(CMD_OPEN_LOG, "Open Log");
    add(CMD_QUIT, "Quit");

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(hmenu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, std::ptr::null());
    DestroyMenu(hmenu);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY_ICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                spawn_settings_window();
            } else if ev == WM_RBUTTONUP {
                if let Some(app) = get_app() {
                    show_tray_menu(hwnd, &app);
                }
            }
            0
        }
        WM_HOOK_DOWN => {
            if let Some(app) = get_app() {
                handle_hotkey_down(&app);
            }
            0
        }
        WM_HOOK_UP => {
            if let Some(app) = get_app() {
                handle_hotkey_up(&app);
            }
            0
        }
        WM_HOOK_CANCEL => {
            if let Some(app) = get_app() {
                handle_cancel(&app);
            }
            0
        }
        WM_TRAY_STATE => {
            if let Some(app) = get_app() {
                if let Ok(st) = app.lock() {
                    let idx = wparam.min(3);
                    let tip = match idx {
                        STATE_READY => format!("TinySpeak - Ready ({})", format_hotkey(&st.cfg.settings.hotkey)),
                        STATE_LISTENING => "TinySpeak - Listening (Esc to cancel)".into(),
                        STATE_THINKING => "TinySpeak - Transcribing...".into(),
                        _ => "TinySpeak - Idle (RAM freed)".into(),
                    };
                    update_tray_icon(hwnd, st.icons[idx] as HICON, &tip);
                }
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_WATCHDOG {
                if let Some(app) = get_app() {
                    maybe_hot_reload(&app);
                    if let Ok(mut st) = app.lock() {
                        let mins = st.cfg.settings.idle_unload_minutes;
                        if mins > 0
                            && st.engine.is_loaded()
                            && !st.busy
                            && !st.recorder.is_recording()
                            && st.last_activity.elapsed().as_secs() >= mins * 60
                        {
                            st.engine.unload();
                            append_log_line(&st.root_dir, &format!("[INFO] Idle for {mins} min — unloaded TinyASR to free RAM"));
                            PostMessageW(hwnd, WM_TRAY_STATE, STATE_UNLOADED, 0);
                        }
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            if let Some(app) = get_app() {
                match cmd {
                    CMD_OPEN_SETTINGS => spawn_settings_window(),
                    CMD_TOGGLE_MODE => {
                        if let Ok(mut st) = app.lock() {
                            let nxt = if st.cfg.settings.trigger_mode.eq_ignore_ascii_case("hold") {
                                "toggle"
                            } else {
                                "hold"
                            };
                            st.cfg.settings.trigger_mode = nxt.to_string();
                            let _ = save_settings(&st.root_dir, &st.cfg.settings);
                            st.mtimes = get_config_mtimes(&st.root_dir);
                            st.overlay.show(&format!("Mode: {}-to-talk", nxt.to_uppercase()), 0x1E3A8A, 1500, false);
                        }
                    }
                    CMD_TOGGLE_CMDS => {
                        if let Ok(mut st) = app.lock() {
                            let nxt = !st.router.command_mode_enabled;
                            st.router.command_mode_enabled = nxt;
                            st.cfg.settings.command_mode_enabled = nxt;
                            let _ = save_settings(&st.root_dir, &st.cfg.settings);
                            st.mtimes = get_config_mtimes(&st.root_dir);
                            let s = if nxt { "ON" } else { "OFF (typing only)" };
                            st.overlay.show(&format!("Voice commands: {s}"), 0x1E3A8A, 1500, false);
                        }
                    }
                    CMD_RELOAD_CFG => {
                        let mc = if let Ok(mut st) = app.lock() {
                            reload_config_locked(&mut st, false)
                        } else {
                            false
                        };
                        sync_mouse_hook(&app, GetModuleHandleW(std::ptr::null()));
                        if mc {
                            warm_load_model_async(&app);
                        }
                    }
                    CMD_UNLOAD_RAM => {
                        if let Ok(mut st) = app.lock() {
                            if !st.busy {
                                st.engine.unload();
                                st.overlay.show("Model unloaded (RAM freed)", 0x334155, 1400, false);
                                PostMessageW(hwnd, WM_TRAY_STATE, STATE_UNLOADED, 0);
                            }
                        }
                    }
                    CMD_OPEN_LOG => {
                        if let Ok(st) = app.lock() {
                            open_path(&st.root_dir.join("tinyspeak.log"));
                        }
                    }
                    CMD_QUIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
