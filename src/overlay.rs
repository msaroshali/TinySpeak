//! Pure Win32 non-focus-stealing rounded floating status pill with live pulsing mic-level dot.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, Ellipse, EndPaint, GetDC, InvalidateRect, ReleaseDC, RoundRect, SelectObject,
    SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_LEFT, DT_SINGLELINE, DT_VCENTER, FW_BOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, KillTimer, PostMessageW, RegisterClassW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, HWND_TOPMOST, LWA_ALPHA, MSG,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_DESTROY,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_PILL_UPDATE: u32 = WM_APP + 10;
const WM_PILL_QUIT: u32 = WM_APP + 11;
const TIMER_HIDE: usize = 1;
const TIMER_PULSE: usize = 2;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone)]
struct PillPayload {
    visible: bool,
    message: String,
    bg_color: u32,
    auto_hide_ms: u32,
    listening: bool,
}

static PILL_STATE: Mutex<Option<PillPayload>> = Mutex::new(None);
static PILL_LEVEL: Mutex<Option<Arc<AtomicU32>>> = Mutex::new(None);

pub struct StatusOverlay {
    enabled: Arc<AtomicBool>,
    hwnd: Arc<Mutex<isize>>,
}

impl StatusOverlay {
    pub fn new(enabled: bool, level_bits: Arc<AtomicU32>) -> Self {
        let enabled_arc = Arc::new(AtomicBool::new(enabled));
        let hwnd_arc = Arc::new(Mutex::new(0isize));

        if let Ok(mut g) = PILL_LEVEL.lock() {
            *g = Some(level_bits);
        }

        let hwnd_clone = Arc::clone(&hwnd_arc);
        thread::Builder::new()
            .name("TinyVoicePill".into())
            .spawn(move || run_pill_thread(hwnd_clone))
            .ok();

        Self {
            enabled: enabled_arc,
            hwnd: hwnd_arc,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.hide();
        }
    }

    pub fn show(&self, message: &str, rgb_hex: u32, auto_hide_ms: u32, listening: bool) {
        if !self.enabled.load(Ordering::Relaxed) {
            return;
        }
        let r = ((rgb_hex >> 16) & 0xFF) as u8;
        let g = ((rgb_hex >> 8) & 0xFF) as u8;
        let b = (rgb_hex & 0xFF) as u8;
        if let Ok(mut st) = PILL_STATE.lock() {
            *st = Some(PillPayload {
                visible: true,
                message: message.to_string(),
                bg_color: rgb(r, g, b),
                auto_hide_ms,
                listening,
            });
        }
        self.post(WM_PILL_UPDATE);
    }

    pub fn hide(&self) {
        if let Ok(mut st) = PILL_STATE.lock() {
            *st = Some(PillPayload {
                visible: false,
                message: String::new(),
                bg_color: rgb(30, 41, 59),
                auto_hide_ms: 0,
                listening: false,
            });
        }
        self.post(WM_PILL_UPDATE);
    }

    pub fn close(&self) {
        self.post(WM_PILL_QUIT);
    }

    fn post(&self, msg: u32) {
        if let Ok(h) = self.hwnd.lock() {
            if *h != 0 {
                unsafe {
                    PostMessageW(*h as HWND, msg, 0, 0);
                }
            }
        }
    }
}

fn run_pill_thread(hwnd_slot: Arc<Mutex<isize>>) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let cls_name = to_wide("TinyVoicePillClass");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(pill_wnd_proc),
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
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            cls_name.as_ptr(),
            to_wide("TinyVoiceStatus").as_ptr(),
            WS_POPUP,
            0,
            0,
            220,
            40,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        SetLayeredWindowAttributes(hwnd, 0, 240, LWA_ALPHA);
        if let Ok(mut slot) = hwnd_slot.lock() {
            *slot = hwnd as isize;
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe fn create_pill_font() -> *mut core::ffi::c_void {
    let face = to_wide("Segoe UI");
    CreateFontW(
        -15,
        0,
        0,
        0,
        FW_BOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        0,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        face.as_ptr(),
    )
}

unsafe fn measure_text_width(hwnd: HWND, text: &str) -> i32 {
    let hdc = GetDC(hwnd);
    if hdc.is_null() {
        return (text.len() as i32) * 8;
    }
    let font = create_pill_font();
    let old = SelectObject(hdc, font);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let wide = to_wide(text);
    DrawTextW(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut rc, 0x0400 | DT_SINGLELINE); // DT_CALCRECT
    SelectObject(hdc, old);
    DeleteObject(font);
    ReleaseDC(hwnd, hdc);
    rc.right - rc.left
}

unsafe extern "system" fn pill_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PILL_QUIT => {
            KillTimer(hwnd, TIMER_HIDE);
            KillTimer(hwnd, TIMER_PULSE);
            DestroyWindow(hwnd);
            0
        }
        WM_PILL_UPDATE => {
            KillTimer(hwnd, TIMER_HIDE);
            KillTimer(hwnd, TIMER_PULSE);
            let payload = PILL_STATE.lock().ok().and_then(|g| g.clone());
            if let Some(p) = payload {
                if !p.visible {
                    ShowWindow(hwnd, SW_HIDE);
                } else {
                    let text_w = measure_text_width(hwnd, &p.message);
                    let h = 40;
                    let left_pad = if p.listening { 38 } else { 20 };
                    let right_pad = 20;
                    let w = (text_w + left_pad + right_pad).max(130);
                    let sw = GetSystemMetrics(SM_CXSCREEN);
                    let sh = GetSystemMetrics(SM_CYSCREEN);
                    let x = (sw - w) / 2;
                    let y = sh - h - 72;

                    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h);
                    SetWindowRgn(hwnd, rgn, 1);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    InvalidateRect(hwnd, std::ptr::null(), 1);

                    if p.listening {
                        SetTimer(hwnd, TIMER_PULSE, 45, None);
                    }
                    if p.auto_hide_ms > 0 {
                        SetTimer(hwnd, TIMER_HIDE, p.auto_hide_ms, None);
                    }
                }
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_HIDE {
                KillTimer(hwnd, TIMER_HIDE);
                KillTimer(hwnd, TIMER_PULSE);
                ShowWindow(hwnd, SW_HIDE);
            } else if wparam == TIMER_PULSE {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(p) = PILL_STATE.lock().ok().and_then(|g| g.clone()) {
                let mut rc: RECT = std::mem::zeroed();
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;

                let brush = CreateSolidBrush(p.bg_color);
                let pen = CreatePen(PS_SOLID, 1, rgb(255, 255, 255));
                let old_b = SelectObject(hdc, brush);
                let old_p = SelectObject(hdc, pen);
                RoundRect(hdc, 0, 0, w, h, h, h);
                SelectObject(hdc, old_b);
                SelectObject(hdc, old_p);
                DeleteObject(brush);
                DeleteObject(pen);

                if p.listening {
                    let lvl = PILL_LEVEL
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|a| f32::from_bits(a.load(Ordering::Relaxed))))
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0);
                    let cx = 21;
                    let cy = h / 2;
                    let halo_r = (5.0 + lvl * 6.5).round() as i32;
                    let halo_col = if lvl > 0.25 { rgb(254, 240, 138) } else { rgb(252, 165, 165) };
                    let hb = CreateSolidBrush(halo_col);
                    let hp = CreatePen(PS_SOLID, 1, halo_col);
                    let ob = SelectObject(hdc, hb);
                    let op = SelectObject(hdc, hp);
                    Ellipse(hdc, cx - halo_r, cy - halo_r, cx + halo_r, cy + halo_r);
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    DeleteObject(hb);
                    DeleteObject(hp);

                    let wb = CreateSolidBrush(rgb(255, 255, 255));
                    let wp = CreatePen(PS_SOLID, 1, rgb(255, 255, 255));
                    let ob2 = SelectObject(hdc, wb);
                    let op2 = SelectObject(hdc, wp);
                    Ellipse(hdc, cx - 4, cy - 4, cx + 4, cy + 4);
                    SelectObject(hdc, ob2);
                    SelectObject(hdc, op2);
                    DeleteObject(wb);
                    DeleteObject(wp);
                }

                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, rgb(255, 255, 255));
                let font = create_pill_font();
                let old_f = SelectObject(hdc, font);
                let mut text_rc = RECT {
                    left: if p.listening { 38 } else { 20 },
                    top: 0,
                    right: w - 16,
                    bottom: h,
                };
                let wide = to_wide(&p.message);
                DrawTextW(
                    hdc,
                    wide.as_ptr(),
                    (wide.len() - 1) as i32,
                    &mut text_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                SelectObject(hdc, old_f);
                DeleteObject(font);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => {
            windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
