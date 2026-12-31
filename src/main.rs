#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod asr;
mod audio;
mod config;
mod custom_words;
mod gui;
mod hotkeys;
mod injector;
mod models;
mod overlay;
mod router;
mod startup;
mod tray;

#[cfg(test)]
mod tests;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwareness, PROCESS_SYSTEM_DPI_AWARE};
use windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware;

fn enable_dpi_awareness() {
    unsafe {
        if SetProcessDpiAwareness(PROCESS_SYSTEM_DPI_AWARE) != 0 {
            SetProcessDPIAware();
        }
    }
}

fn acquire_single_instance(name: &str) -> Option<*mut core::ffi::c_void> {
    let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return None;
        }
        Some(h)
    }
}

fn main() {
    enable_dpi_awareness();
    let args: Vec<String> = std::env::args().collect();
    let root_dir = config::resolve_root_dir();

    if args.iter().any(|a| a == "--settings") {
        let _guard = match acquire_single_instance("Local\\TinyVoiceSettingsMutex") {
            Some(h) => h,
            None => return,
        };
        let open_settings_tab = args.iter().any(|a| a == "--tab=settings");
        if let Err(e) = gui::run_settings_gui(root_dir, open_settings_tab) {
            eprintln!("{e}");
        }
        return;
    }

    if args.iter().any(|a| a == "--bench") {
        run_bench(&root_dir);
        return;
    }

    let _guard = match acquire_single_instance("Local\\TinyVoiceRustTrayMutex") {
        Some(h) => h,
        None => return,
    };
    tray::run_tray_app(root_dir);
}

/// Optional CLI benchmark mode (`tinyvoice.exe --bench`) to measure exact RAM and TinyASR load speed.
fn run_bench(root_dir: &std::path::Path) {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let rss_mb = || -> f64 {
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb);
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
        }
    };

    let cfg = config::load_config(root_dir);
    let before = rss_mb();
    let mut eng = asr::TinyAsrEngine::new(
        cfg.resolve_path(&cfg.settings.model_path),
        cfg.resolve_path(&cfg.settings.vad_path),
        cfg.settings.language.clone(),
        cfg.settings.threads,
        cfg.settings.beam,
    );
    let t0 = std::time::Instant::now();
    eng.load().expect("TinyASR load failed");
    let load_ms = t0.elapsed().as_millis();
    let after = rss_mb();
    eng.unload();
    let unloaded = rss_mb();
    println!(
        "Rust TinyVoice RAM: base={before:.1} MB | loaded={after:.1} MB (+{:.1} MB) | unloaded={unloaded:.1} MB | load_time={load_ms} ms",
        after - before
    );
}
