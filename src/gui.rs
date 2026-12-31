//! Modern GPU-accelerated `eframe`/`egui` Settings GUI launched via `tinyvoice.exe --settings`.
//! Uses native Windows Segoe UI font, crisp vector icons (zero missing-glyph boxes),
//! responsive full-width tables, and exits cleanly on close so idle tray RAM stays minimal.

use crate::audio::{list_input_devices, MicTestMonitor};
use crate::config::{
    clear_all_logs, load_config, load_session_history, save_commands, save_custom_words,
    save_settings, AppConfig, HistoryEntry,
};
use crate::hotkeys::{
    format_hotkey, is_modifier_token, normalize_hotkey_spec, vk_to_token, HOTKEY_PRESETS,
};
use crate::injector::open_path;
use crate::models::{find_pack_by_id, find_pack_for_model_path, DownloadPhase, ModelDownloader, MODEL_PACKS};
use crate::startup::{detect_windows_dark_mode, is_startup_enabled, set_startup_enabled};

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, ScrollArea, Sense, Stroke, Vec2};
use regex::Regex;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetAsyncKeyState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    CustomWords,
    Commands,
    Settings,
    RecentLog,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CmdSection {
    Sites,
    SearchEngines,
    CustomActions,
    Snippets,
    Apps,
}

#[derive(Clone, Copy)]
struct Palette {
    is_dark: bool,
    bg: Color32,
    surface: Color32,
    surface_alt: Color32,
    input_bg: Color32,
    border: Color32,
    fg: Color32,
    muted: Color32,
    accent: Color32,
    accent_fg: Color32,
    success: Color32,
    danger: Color32,
    toggle_off: Color32,
}

fn palette_for(mode: &str) -> Palette {
    let dark = match mode {
        "light" => false,
        "dark" => true,
        _ => detect_windows_dark_mode(),
    };
    if !dark {
        return Palette {
            is_dark: false,
            bg: Color32::from_rgb(241, 245, 249),
            surface: Color32::from_rgb(255, 255, 255),
            surface_alt: Color32::from_rgb(232, 238, 245),
            input_bg: Color32::from_rgb(248, 250, 252),
            border: Color32::from_rgb(203, 213, 225),
            fg: Color32::from_rgb(15, 23, 42),
            muted: Color32::from_rgb(100, 116, 139),
            accent: Color32::from_rgb(37, 99, 235),
            accent_fg: Color32::WHITE,
            success: Color32::from_rgb(22, 163, 74),
            danger: Color32::from_rgb(220, 38, 38),
            toggle_off: Color32::from_rgb(203, 213, 225),
        };
    }

    // OLED Monochrome — pure black canvas, carbon surfaces, crisp white active accents
    Palette {
        is_dark: true,
        bg: Color32::from_rgb(0, 0, 0),
        surface: Color32::from_rgb(16, 16, 18),
        surface_alt: Color32::from_rgb(28, 28, 31),
        input_bg: Color32::from_rgb(9, 9, 11),
        border: Color32::from_rgb(41, 41, 46),
        fg: Color32::from_rgb(250, 250, 250),
        muted: Color32::from_rgb(161, 161, 170),
        accent: Color32::from_rgb(244, 244, 245),
        accent_fg: Color32::from_rgb(9, 9, 11),
        success: Color32::from_rgb(34, 197, 94),
        danger: Color32::from_rgb(239, 68, 68),
        toggle_off: Color32::from_rgb(52, 52, 58),
    }
}

/// Load native Windows Segoe UI (+ Segoe UI Symbol fallback) so text looks native and never shows tofu boxes.
fn configure_windows_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let segoe_candidates = [
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("segoe_sym", r"C:\Windows\Fonts\seguisym.ttf"),
    ];
    let mut loaded = Vec::new();
    for (name, path) in segoe_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), egui::FontData::from_owned(bytes).into());
            loaded.push(name.to_string());
        }
    }
    if !loaded.is_empty() {
        if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            for (i, name) in loaded.iter().enumerate() {
                prop.insert(i, name.clone());
            }
        }
        if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            for name in &loaded {
                mono.push(name.clone());
            }
        }
        ctx.set_fonts(fonts);
    }
}

/// Generate a crisp 32x32 RGBA window icon matching the circular green TinyVoice mic tray icon.
fn make_window_icon() -> egui::IconData {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    let cx = 15.5f32;
    let cy = 15.5f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;
            if dist <= 14.8 {
                let (r, g, b, a) = if dist >= 13.4 {
                    (255, 255, 255, 255)
                } else {
                    let in_capsule = ((13..=18).contains(&x) && (7..=17).contains(&y))
                        || ((dx * dx + (y as f32 - 17.0).powi(2)) <= 9.0 && y >= 15)
                        || ((dx * dx + (y as f32 - 8.5).powi(2)) <= 9.0 && y <= 10);
                    let arc_r = (dx * dx + (y as f32 - 16.5).powi(2)).sqrt();
                    let in_arc = y >= 16 && (arc_r - 5.5).abs() <= 0.9;
                    let in_stem = (x == 15 || x == 16) && (22..=25).contains(&y);
                    let in_base = (12..=19).contains(&x) && y == 25;
                    if in_capsule || in_arc || in_stem || in_base {
                        (255, 255, 255, 255)
                    } else {
                        (22, 163, 74, 255)
                    }
                };
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

fn apply_dwm_titlebar(is_dark: bool) {
    unsafe {
        let hwnd = GetActiveWindow();
        if hwnd.is_null() {
            return;
        }
        let val: i32 = if is_dark { 1 } else { 0 };
        for attr in [20u32, 19u32] {
            DwmSetWindowAttribute(
                hwnd,
                attr,
                (&val as *const i32) as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
}

fn configure_egui_visuals(ctx: &egui::Context, p: Palette) {
    let mut v = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.input_bg;
    v.faint_bg_color = p.surface_alt;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.fg);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.bg_fill = p.surface_alt;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.fg);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.bg_fill = p.surface_alt;
    v.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, p.accent);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.active.bg_fill = p.accent;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.accent_fg);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent_fg);
    ctx.set_visuals(v);
}

pub fn run_settings_gui(root_dir: PathBuf, start_on_settings_tab: bool) -> Result<(), String> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TinyVoice")
            .with_icon(std::sync::Arc::new(make_window_icon()))
            .with_inner_size([960.0, 650.0])
            .with_min_inner_size([840.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TinyVoice",
        native_options,
        Box::new(move |cc| Ok(Box::new(TinyVoiceGui::new(cc, root_dir, start_on_settings_tab)))),
    )
    .map_err(|e| format!("GUI error: {e}"))
}

struct TinyVoiceGui {
    root_dir: PathBuf,
    cfg: AppConfig,
    tab: Tab,
    cmd_section: CmdSection,
    status_msg: Option<(String, Color32, Instant)>,
    last_theme_dark: Option<bool>,

    // Custom words tab state
    word_search: String,
    word_sort_asc: bool,
    new_word: String,
    selected_word: Option<String>,
    editing_word: Option<(String, String)>,

    repl_search: String,
    repl_sort_col: usize,
    repl_sort_asc: bool,
    new_repl_heard: String,
    new_repl_target: String,
    selected_repl: Option<String>,
    editing_repl: Option<(String, usize, String)>,

    // Commands tab state
    cmd_search: String,
    cmd_sort_col: usize,
    cmd_sort_asc: bool,
    new_cmd_key: String,
    new_cmd_val: String,
    selected_cmd: Option<String>,
    editing_cmd: Option<(String, usize, String)>,
    prefixes_text: String,

    // Settings tab state
    mic_devices: Vec<(String, String)>,
    startup_enabled: bool,
    advanced_open: bool,
    selected_pack_id: String,
    downloader: ModelDownloader,
    settings_dirty_at: Option<Instant>,
    idle_str: String,
    threads_str: String,
    beam_str: String,
    min_sec_str: String,
    max_sec_str: String,
    mic_test: MicTestMonitor,
    mic_test_started: Option<Instant>,
    mic_test_peak_seen: bool,
    recording_hotkey: bool,
    rec_held_mods: Vec<String>,
    rec_prev_down: Vec<u32>,

    // Recent log tab state
    history: Vec<HistoryEntry>,
    log_search: String,
    log_sort_col: Option<usize>,
    log_sort_asc: bool,
    selected_log_idx: Option<usize>,
    show_clear_confirm: bool,
}

impl TinyVoiceGui {
    fn new(cc: &eframe::CreationContext<'_>, root_dir: PathBuf, start_on_settings_tab: bool) -> Self {
        configure_windows_fonts(&cc.egui_ctx);
        let cfg = load_config(&root_dir);
        let p = palette_for(&cfg.settings.theme);
        configure_egui_visuals(&cc.egui_ctx, p);

        let prefixes_text = cfg.commands.open_prefixes.join(", ");
        let selected_pack_id = find_pack_for_model_path(&cfg.settings.model_path)
            .map(|p| p.id.to_string())
            .unwrap_or_else(|| "en-ru-uk".to_string());
        let idle_str = cfg.settings.idle_unload_minutes.to_string();
        let threads_str = cfg.settings.threads.to_string();
        let beam_str = cfg.settings.beam.to_string();
        let min_sec_str = format!("{}", cfg.settings.min_record_seconds);
        let max_sec_str = format!("{}", cfg.settings.max_record_seconds);
        let history = load_session_history();

        let status_msg = if start_on_settings_tab {
            Some(("Welcome! Click Download next to Speech Pack to get started".into(), p.accent, Instant::now()))
        } else {
            None
        };

        Self {
            root_dir,
            cfg,
            tab: if start_on_settings_tab { Tab::Settings } else { Tab::CustomWords },
            cmd_section: CmdSection::Sites,
            status_msg,
            last_theme_dark: None,

            word_search: String::new(),
            word_sort_asc: true,
            new_word: String::new(),
            selected_word: None,
            editing_word: None,

            repl_search: String::new(),
            repl_sort_col: 0,
            repl_sort_asc: true,
            new_repl_heard: String::new(),
            new_repl_target: String::new(),
            selected_repl: None,
            editing_repl: None,

            cmd_search: String::new(),
            cmd_sort_col: 0,
            cmd_sort_asc: true,
            new_cmd_key: String::new(),
            new_cmd_val: String::new(),
            selected_cmd: None,
            editing_cmd: None,
            prefixes_text,

            mic_devices: list_input_devices(),
            startup_enabled: is_startup_enabled(),
            advanced_open: false,
            selected_pack_id,
            downloader: ModelDownloader::new(),
            settings_dirty_at: None,
            idle_str,
            threads_str,
            beam_str,
            min_sec_str,
            max_sec_str,
            mic_test: MicTestMonitor::new(),
            mic_test_started: None,
            mic_test_peak_seen: false,
            recording_hotkey: false,
            rec_held_mods: Vec::new(),
            rec_prev_down: Vec::new(),

            history,
            log_search: String::new(),
            log_sort_col: None,
            log_sort_asc: false,
            selected_log_idx: None,
            show_clear_confirm: false,
        }
    }

    fn flash(&mut self, msg: impl Into<String>, color: Color32) {
        self.status_msg = Some((msg.into(), color, Instant::now()));
    }

    fn save_cw(&mut self, p: Palette) {
        if let Err(e) = save_custom_words(&self.root_dir, &self.cfg.custom_words) {
            self.flash(format!("Save error: {e}"), p.danger);
        } else {
            self.flash("Custom words saved & active", p.success);
        }
    }

    fn save_cmds(&mut self, p: Palette) {
        if let Err(e) = save_commands(&self.root_dir, &self.cfg.commands) {
            self.flash(format!("Save error: {e}"), p.danger);
        } else {
            self.flash("Commands saved & active", p.success);
        }
    }

    fn save_st(&mut self, p: Palette, msg: &str) {
        if let Err(e) = save_settings(&self.root_dir, &self.cfg.settings) {
            self.flash(format!("Save error: {e}"), p.danger);
        } else {
            self.flash(msg, p.success);
        }
    }

    fn activate_pack(&mut self, pack_id: &str, p: Palette, verb: &str) {
        if let Some(pack) = find_pack_by_id(pack_id) {
            self.selected_pack_id = pack.id.to_string();
            self.cfg.settings.model_path = pack.rel_model_path();
            if !pack.supports_lang(&self.cfg.settings.language) {
                self.cfg.settings.language = pack.default_lang().to_string();
            }
            let lang = self.cfg.settings.language.clone();
            self.save_st(p, &format!("{verb}: {} ({lang})", pack.id));
        }
    }

    fn try_autosave_text_settings(&mut self, p: Palette, show_err: bool) {
        let parsed = (
            self.idle_str.trim().parse::<u64>(),
            self.threads_str.trim().parse::<usize>(),
            self.beam_str.trim().parse::<usize>(),
            self.min_sec_str.trim().parse::<f64>(),
            self.max_sec_str.trim().parse::<f64>(),
        );
        match parsed {
            (Ok(idle), Ok(th), Ok(bm), Ok(min_s), Ok(max_s)) => {
                self.cfg.settings.idle_unload_minutes = idle;
                self.cfg.settings.threads = th.max(1);
                self.cfg.settings.beam = bm.clamp(1, 8);
                self.cfg.settings.min_record_seconds = min_s.max(0.05);
                self.cfg.settings.max_record_seconds = max_s.max(2.0);
                if let Some(pack) = find_pack_for_model_path(&self.cfg.settings.model_path) {
                    self.selected_pack_id = pack.id.to_string();
                }
                self.settings_dirty_at = None;
                self.save_st(p, "Settings auto-saved");
            }
            _ => {
                if show_err {
                    self.flash("Numeric fields must contain valid numbers", p.danger);
                }
            }
        }
    }

    fn poll_hotkey_recorder(&mut self, p: Palette) {
        if !self.recording_hotkey {
            return;
        }
        unsafe {
            if (GetAsyncKeyState(0x1B) as u16) & 0x8000 != 0 {
                self.recording_hotkey = false;
                self.rec_held_mods.clear();
                self.flash("Hotkey capture cancelled", p.muted);
                return;
            }
            if (GetAsyncKeyState(0x05) as u16) & 0x8000 != 0 {
                self.cfg.settings.hotkey = "mouse_x1".into();
                self.recording_hotkey = false;
                self.save_st(p, "Hotkey saved: Mouse4 (Back)");
                return;
            }
            if (GetAsyncKeyState(0x06) as u16) & 0x8000 != 0 {
                self.cfg.settings.hotkey = "mouse_x2".into();
                self.recording_hotkey = false;
                self.save_st(p, "Hotkey saved: Mouse5 (Forward)");
                return;
            }

            let mut cur_down: Vec<u32> = Vec::new();
            let candidate_vks: Vec<u32> = [
                0x08, 0x09, 0x0D, 0x13, 0x14, 0x20, 0x2D, 0x5B, 0x5C, 0x91, 0xA0, 0xA1, 0xA2, 0xA3,
                0xA4, 0xA5,
            ]
            .into_iter()
            .chain(0x30..=0x39)
            .chain(0x41..=0x5A)
            .chain(0x70..=0x7B)
            .collect();

            for vk in candidate_vks {
                if (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 {
                    cur_down.push(vk);
                }
            }

            for &vk in &cur_down {
                if !self.rec_prev_down.contains(&vk) {
                    if let Some(tok) = vk_to_token(vk) {
                        if is_modifier_token(&tok) {
                            if !self.rec_held_mods.contains(&tok) {
                                self.rec_held_mods.push(tok);
                            }
                        } else {
                            let spec = if self.rec_held_mods.is_empty() {
                                tok
                            } else {
                                format!("{}+{}", self.rec_held_mods.join("+"), tok)
                            };
                            self.cfg.settings.hotkey = normalize_hotkey_spec(&spec);
                            self.recording_hotkey = false;
                            self.rec_held_mods.clear();
                            let lbl = format_hotkey(&self.cfg.settings.hotkey);
                            self.save_st(p, &format!("Hotkey saved: {lbl}"));
                            return;
                        }
                    }
                }
            }

            for &vk in &self.rec_prev_down {
                if !cur_down.contains(&vk) {
                    if let Some(tok) = vk_to_token(vk) {
                        if is_modifier_token(&tok) && self.rec_held_mods.len() == 1 && self.rec_held_mods[0] == tok {
                            self.cfg.settings.hotkey = normalize_hotkey_spec(&tok);
                            self.recording_hotkey = false;
                            self.rec_held_mods.clear();
                            let lbl = format_hotkey(&self.cfg.settings.hotkey);
                            self.save_st(p, &format!("Hotkey saved: {lbl}"));
                            return;
                        }
                    }
                }
            }
            self.rec_prev_down = cur_down;
        }
    }
}

impl eframe::App for TinyVoiceGui {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings_dirty_at.is_some() {
            let p = palette_for(&self.cfg.settings.theme);
            self.try_autosave_text_settings(p, false);
        }
        self.mic_test.stop();
        self.downloader.cancel();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let p = palette_for(&self.cfg.settings.theme);
        if self.last_theme_dark != Some(p.is_dark) {
            configure_egui_visuals(ctx, p);
            apply_dwm_titlebar(p.is_dark);
            self.last_theme_dark = Some(p.is_dark);
        }

        // Poll background model pack downloads
        match self.downloader.snapshot() {
            DownloadPhase::Downloading { .. } => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            DownloadPhase::Completed { pack_id } => {
                self.downloader.reset_idle();
                self.activate_pack(&pack_id, p, "Downloaded & active");
            }
            DownloadPhase::Failed { pack_id, error } => {
                self.downloader.reset_idle();
                self.flash(format!("Download failed ({pack_id}): {error}"), p.danger);
            }
            DownloadPhase::Idle => {}
        }

        // Debounced auto-save for numeric/text settings fields
        if let Some(dirty_at) = self.settings_dirty_at {
            if dirty_at.elapsed().as_millis() >= 450 {
                self.try_autosave_text_settings(p, false);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }

        if let Some(started) = self.mic_test_started {
            if started.elapsed().as_secs() >= 6 {
                self.mic_test.stop();
                self.mic_test_started = None;
            } else {
                if self.mic_test.level() > 0.08 {
                    self.mic_test_peak_seen = true;
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
            }
        }
        if self.recording_hotkey {
            self.poll_hotkey_recorder(p);
            ctx.request_repaint_after(std::time::Duration::from_millis(25));
        }

        if let Some((_, _, at)) = &self.status_msg {
            if at.elapsed().as_secs_f32() > 2.6 {
                self.status_msg = None;
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                // Header: Brand + Flash status + Segmented Theme Pill
                ui.horizontal(|ui| {
                    ui.label(RichText::new("TinyVoice").size(20.0).strong().color(p.fg));
                    if let Some((msg, col, _)) = &self.status_msg {
                        ui.label(RichText::new(format!("  |  {msg}")).size(12.0).color(*col));
                    } else {
                        ui.label(
                            RichText::new("  |  Offline Voice Commands & Dictation")
                                .size(12.0)
                                .color(p.muted),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(4, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    for (lbl, code) in [("Light", "light"), ("Dark", "dark"), ("System", "system")] {
                                        let active = self.cfg.settings.theme.eq_ignore_ascii_case(code);
                                        if pill_button(ui, lbl, active, p, 8, 10.0, 22.0)
                                            .on_hover_text(format!("Switch GUI theme to {lbl} mode."))
                                            .clicked()
                                        {
                                            self.cfg.settings.theme = code.to_string();
                                            let np = palette_for(code);
                                            configure_egui_visuals(ctx, np);
                                            apply_dwm_titlebar(np.is_dark);
                                            self.last_theme_dark = Some(np.is_dark);
                                            self.save_st(np, &format!("Theme: {lbl}"));
                                        }
                                    }
                                });
                            });
                    });
                });

                ui.add_space(10.0);

                // Rounded Segmented Tab Bar
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(6, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (t, label) in [
                                (Tab::CustomWords, "Custom Words"),
                                (Tab::Commands, "Commands & Sites"),
                                (Tab::Settings, "Settings"),
                                (Tab::RecentLog, "Recent Log"),
                            ] {
                                if pill_button(ui, label, self.tab == t, p, 9, 14.0, 28.0).clicked() {
                                    if self.tab == Tab::Settings && t != Tab::Settings && self.settings_dirty_at.is_some() {
                                        self.try_autosave_text_settings(p, false);
                                    }
                                    if t != Tab::Settings && self.mic_test.is_running() {
                                        self.mic_test.stop();
                                        self.mic_test_started = None;
                                    }
                                    if t == Tab::RecentLog {
                                        self.history = load_session_history();
                                    }
                                    self.tab = t;
                                }
                            }
                        });
                    });

                ui.add_space(12.0);

                match self.tab {
                    Tab::CustomWords => self.ui_custom_words(ui, p),
                    Tab::Commands => self.ui_commands(ui, p),
                    Tab::Settings => self.ui_settings(ui, p),
                    Tab::RecentLog => self.ui_recent_log(ui, p),
                }
            });

        // Modal confirmation dialog for Clear Logs
        if self.show_clear_confirm {
            egui::Window::new("Clear Voice Logs?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.2_f32, p.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(18)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Clear all recent voice history and reset tinyvoice.log on disk?")
                            .color(p.fg)
                            .size(13.5),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new("This action cannot be undone.").color(p.muted).size(12.0));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if styled_button(ui, "Cancel", p.surface_alt, p.fg, p.border).clicked() {
                            self.show_clear_confirm = false;
                        }
                        if styled_button(ui, "Yes, Clear Logs", p.danger, Color32::WHITE, p.danger).clicked() {
                            clear_all_logs(&self.root_dir);
                            self.history.clear();
                            self.selected_log_idx = None;
                            self.show_clear_confirm = false;
                            self.flash("All logs cleared", p.success);
                        }
                    });
                });
        }
    }
}

// ------------------------------------------------------------------ Tab Implementations
impl TinyVoiceGui {
    fn ui_custom_words(&mut self, ui: &mut egui::Ui, p: Palette) {
        let total_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 12.0;
        let left_w = ((total_w - gap) * 0.40).clamp(290.0, 380.0);
        let right_w = (total_w - gap - left_w).max(340.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left card: Vocabulary Words + Full-Width Sliders & Toggle
            ui.allocate_ui_with_layout(Vec2::new(left_w, avail_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                card_frame(p).show(ui, |ui| {
                    let inner_w = ui.available_width();
                    let card_inner_h = (avail_h - 30.0).max(380.0);
                    ui.set_min_size(Vec2::new(inner_w, card_inner_h));

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Vocabulary Words").size(14.5).strong().color(p.fg));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            info_badge(
                                ui,
                                p,
                                "Words, names, usernames, or technical terms you want TinyASR to recognize better.\n\n\
                                 Passed directly into TinyASR's decoder (context biasing) AND checked by fuzzy matching afterward.",
                            );
                        });
                    });
                    ui.add_space(6.0);

                    // Search + A-Z / Z-A sort toggle (clean vector arrow, zero tofu boxes!)
                    ui.horizontal(|ui| {
                        let sw = (inner_w - 78.0).max(110.0);
                        search_input(ui, &mut self.word_search, "Search words...", p, sw);
                        let lbl = if self.word_sort_asc { "A-Z" } else { "Z-A" };
                        if sort_pill_button(ui, lbl, self.word_sort_asc, p)
                            .on_hover_text("Toggle A-Z (ascending) / Z-A (descending) sorting")
                            .clicked()
                        {
                            self.word_sort_asc = !self.word_sort_asc;
                        }
                    });
                    ui.add_space(6.0);

                    let q = self.word_search.trim().to_lowercase();
                    let mut words: Vec<String> = self
                        .cfg
                        .custom_words
                        .words
                        .iter()
                        .filter(|w| q.is_empty() || w.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    words.sort_by(|a, b| {
                        let ord = a.to_lowercase().cmp(&b.to_lowercase());
                        if self.word_sort_asc { ord } else { ord.reverse() }
                    });

                    let list_h = (card_inner_h - 275.0).max(110.0);
                    let mut commit_word: Option<(String, String)> = None;
                    let mut cancel_word = false;

                    egui::Frame::new()
                        .fill(p.input_bg)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_size(Vec2::new((inner_w - 14.0).max(120.0), list_h));
                            ScrollArea::vertical()
                                .id_salt("words_scroll")
                                .auto_shrink([false, false])
                                .max_height(list_h)
                                .show(ui, |ui| {
                                    let row_w = ui.available_width();
                                    for w in &words {
                                        if let Some((orig, draft)) = &mut self.editing_word {
                                            if orig == w {
                                                let resp = text_input_with_menu(ui, draft, "", p, row_w);
                                                resp.request_focus();
                                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                    commit_word = Some((orig.clone(), draft.clone()));
                                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                    cancel_word = true;
                                                }
                                                continue;
                                            }
                                        }
                                        let selected = self.selected_word.as_deref() == Some(w.as_str());
                                        let r = full_width_selectable(ui, selected, w, p, row_w);
                                        if r.double_clicked() || (r.clicked() && selected) {
                                            self.editing_word = Some((w.clone(), w.clone()));
                                        } else if r.clicked() {
                                            self.selected_word = Some(w.clone());
                                        }
                                    }
                                });
                        });

                    if cancel_word {
                        self.editing_word = None;
                    } else if let Some((orig, draft)) = commit_word {
                        self.editing_word = None;
                        let nv = draft.trim().to_string();
                        if !nv.is_empty() && nv != orig {
                            if let Some(pos) = self.cfg.custom_words.words.iter().position(|x| x == &orig) {
                                self.cfg.custom_words.words[pos] = nv.clone();
                            }
                            self.selected_word = Some(nv);
                            self.save_cw(p);
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let resp = text_input_with_menu(
                            ui,
                            &mut self.new_word,
                            "Add word or handle...",
                            p,
                            (inner_w - 66.0).max(110.0),
                        );
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if styled_button(ui, "Add", p.accent, p.accent_fg, p.accent).clicked() || enter {
                            let w = self.new_word.trim().to_string();
                            if !w.is_empty() && !self.cfg.custom_words.words.contains(&w) {
                                self.cfg.custom_words.words.insert(0, w.clone());
                                self.selected_word = Some(w);
                                self.new_word.clear();
                                self.save_cw(p);
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if styled_button(ui, "Edit", p.surface_alt, p.fg, p.border).clicked() {
                            if let Some(w) = self.selected_word.clone() {
                                self.editing_word = Some((w.clone(), w));
                            }
                        }
                        if styled_button(ui, "Remove", p.surface_alt, p.fg, p.border).clicked() {
                            if let Some(w) = self.selected_word.take() {
                                self.cfg.custom_words.words.retain(|x| x != &w);
                                self.save_cw(p);
                            }
                        }
                    });

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(5.0);

                    let mut bias = ((self.cfg.custom_words.bias_score as f64) * 10.0).round() / 10.0;
                    if modern_slider(
                        ui,
                        "Context Bias",
                        "How strongly TinyASR favors your Vocabulary Words during decoding (default: 2.0).\n\n\
                         - Higher (2.5-4.0): Helps uncommon names/usernames appear more easily.\n\
                         - Too high: May rewrite normal words into your custom words.",
                        &mut bias,
                        0.5..=4.0,
                        0.1,
                        1,
                        p,
                    ) {
                        self.cfg.custom_words.bias_score = ((bias * 10.0).round() / 10.0) as f32;
                        self.save_cw(p);
                    }

                    ui.add_space(5.0);

                    let mut fz = self.cfg.custom_words.fuzzy_matching;
                    if toggle_row(
                        ui,
                        "Fuzzy phonetic matching",
                        "Catches close-sounding mishearings after transcription by comparing spelling and phonetic skeletons.",
                        &mut fz,
                        p,
                    ) {
                        self.cfg.custom_words.fuzzy_matching = fz;
                        self.save_cw(p);
                    }

                    ui.add_space(5.0);

                    let mut thr = (self.cfg.custom_words.fuzzy_threshold * 100.0).round() / 100.0;
                    if modern_slider(
                        ui,
                        "Fuzzy Threshold",
                        "How close a mishearing must sound before fuzzy matching replaces it (default: 0.76).\n\n\
                         - Lower (0.65-0.74): More aggressive.\n\
                         - Higher (0.82-0.92): Stricter and safer.",
                        &mut thr,
                        0.65..=0.92,
                        0.01,
                        2,
                        p,
                    ) {
                        self.cfg.custom_words.fuzzy_threshold = (thr * 100.0).round() / 100.0;
                        self.save_cw(p);
                    }
                });
            });

            // Right card: Auto-Replacements (full-width stretched table, bottom-anchored controls)
            ui.allocate_ui_with_layout(Vec2::new(right_w, avail_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                card_frame(p).show(ui, |ui| {
                    let inner_w = ui.available_width();
                    let card_inner_h = (avail_h - 30.0).max(380.0);
                    ui.set_min_size(Vec2::new(inner_w, card_inner_h));

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Auto-Replacements").size(14.5).strong().color(p.fg));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            info_badge(
                                ui,
                                p,
                                "Exact find-and-replace fixes applied after speech recognition.\n\
                                 Click column headers to sort, click a selected cell to edit inline, or right-click any field.",
                            );
                            search_input(ui, &mut self.repl_search, "Search replacements...", p, 190.0);
                        });
                    });
                    ui.add_space(8.0);

                    let rq = self.repl_search.trim().to_lowercase();
                    let mut rows: Vec<(String, String)> = self
                        .cfg
                        .custom_words
                        .replacements
                        .iter()
                        .filter(|(k, v)| rq.is_empty() || k.to_lowercase().contains(&rq) || v.to_lowercase().contains(&rq))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    rows.sort_by(|a, b| {
                        let ord = if self.repl_sort_col == 0 {
                            a.0.to_lowercase().cmp(&b.0.to_lowercase())
                        } else {
                            a.1.to_lowercase().cmp(&b.1.to_lowercase())
                        };
                        if self.repl_sort_asc { ord } else { ord.reverse() }
                    });

                    let mut commit_repl: Option<(String, usize, String)> = None;
                    let mut cancel_repl = false;
                    let table_h = (card_inner_h - 116.0).max(160.0);
                    let box_w = (inner_w - 14.0).max(200.0);
                    let col0_w = ((box_w - 14.0) * 0.52).max(175.0);
                    let col1_w = ((box_w - 14.0) * 0.48).max(165.0);

                    egui::Frame::new()
                        .fill(p.input_bg)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_size(Vec2::new(box_w, table_h));
                            ScrollArea::both()
                                .id_salt("repl_scroll")
                                .auto_shrink([false, false])
                                .max_height(table_h)
                                .show(ui, |ui| {
                                    egui::Grid::new("repl_grid")
                                        .num_columns(2)
                                        .spacing([10.0, 4.0])
                                        .striped(true)
                                        .show(ui, |ui| {
                                            if sortable_header(ui, "When TinyASR hears", self.repl_sort_col == 0, self.repl_sort_asc, col0_w, p).clicked() {
                                                if self.repl_sort_col == 0 { self.repl_sort_asc = !self.repl_sort_asc; } else { self.repl_sort_col = 0; self.repl_sort_asc = true; }
                                            }
                                            if sortable_header(ui, "Replace with", self.repl_sort_col == 1, self.repl_sort_asc, col1_w, p).clicked() {
                                                if self.repl_sort_col == 1 { self.repl_sort_asc = !self.repl_sort_asc; } else { self.repl_sort_col = 1; self.repl_sort_asc = true; }
                                            }
                                            ui.end_row();

                                            for (k, v) in &rows {
                                                let sel = self.selected_repl.as_deref() == Some(k.as_str());
                                                // Col 0
                                                if let Some((ek, ecol, draft)) = &mut self.editing_repl {
                                                    if ek == k && *ecol == 0 {
                                                        let r = text_input_with_menu(ui, draft, "", p, col0_w);
                                                        r.request_focus();
                                                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                            commit_repl = Some((ek.clone(), 0, draft.clone()));
                                                        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            cancel_repl = true;
                                                        }
                                                    } else {
                                                        let r = full_width_selectable(ui, sel, k, p, col0_w);
                                                        if r.double_clicked() || (r.clicked() && sel) {
                                                            self.editing_repl = Some((k.clone(), 0, k.clone()));
                                                        } else if r.clicked() {
                                                            self.selected_repl = Some(k.clone());
                                                        }
                                                    }
                                                } else {
                                                    let r = full_width_selectable(ui, sel, k, p, col0_w);
                                                    if r.double_clicked() || (r.clicked() && sel) {
                                                        self.editing_repl = Some((k.clone(), 0, k.clone()));
                                                    } else if r.clicked() {
                                                        self.selected_repl = Some(k.clone());
                                                    }
                                                }

                                                // Col 1
                                                if let Some((ek, ecol, draft)) = &mut self.editing_repl {
                                                    if ek == k && *ecol == 1 {
                                                        let r = text_input_with_menu(ui, draft, "", p, col1_w);
                                                        r.request_focus();
                                                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                            commit_repl = Some((ek.clone(), 1, draft.clone()));
                                                        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            cancel_repl = true;
                                                        }
                                                    } else {
                                                        let r = full_width_selectable(ui, sel, v, p, col1_w);
                                                        if r.double_clicked() || (r.clicked() && sel) {
                                                            self.editing_repl = Some((k.clone(), 1, v.clone()));
                                                        } else if r.clicked() {
                                                            self.selected_repl = Some(k.clone());
                                                        }
                                                    }
                                                } else {
                                                    let r = full_width_selectable(ui, sel, v, p, col1_w);
                                                    if r.double_clicked() || (r.clicked() && sel) {
                                                        self.editing_repl = Some((k.clone(), 1, v.clone()));
                                                    } else if r.clicked() {
                                                        self.selected_repl = Some(k.clone());
                                                    }
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                        });

                    if cancel_repl {
                        self.editing_repl = None;
                    } else if let Some((orig_k, col, draft)) = commit_repl {
                        self.editing_repl = None;
                        if col == 0 {
                            let nk = draft.trim().trim_matches(|c: char| ".,!?;:".contains(c)).to_lowercase();
                            if !nk.is_empty() && nk != orig_k {
                                if let Some(val) = self.cfg.custom_words.replacements.remove(&orig_k) {
                                    self.cfg.custom_words.replacements.insert(nk.clone(), val);
                                    self.selected_repl = Some(nk);
                                    self.save_cw(p);
                                }
                            }
                        } else {
                            let nv = draft.trim().to_string();
                            if !nv.is_empty() {
                                self.cfg.custom_words.replacements.insert(orig_k.clone(), nv);
                                self.save_cw(p);
                            }
                        }
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let half = ((inner_w - 112.0) / 2.0).max(95.0);
                        text_input_with_menu(ui, &mut self.new_repl_heard, "When heard...", p, half);
                        draw_right_arrow(ui, p.muted);
                        let r2 = text_input_with_menu(ui, &mut self.new_repl_target, "Replace with...", p, half);
                        let enter = r2.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if styled_button(ui, "Add", p.accent, p.accent_fg, p.accent).clicked() || enter {
                            let h = self.new_repl_heard.trim().trim_matches(|c: char| ".,!?;:".contains(c)).to_lowercase();
                            let t = self.new_repl_target.trim().to_string();
                            if !h.is_empty() && !t.is_empty() {
                                self.cfg.custom_words.replacements.insert(h.clone(), t);
                                self.selected_repl = Some(h);
                                self.new_repl_heard.clear();
                                self.new_repl_target.clear();
                                self.save_cw(p);
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if styled_button(ui, "Edit", p.surface_alt, p.fg, p.border).clicked() {
                            if let Some(k) = self.selected_repl.clone() {
                                if let Some(v) = self.cfg.custom_words.replacements.get(&k).cloned() {
                                    self.editing_repl = Some((k, 1, v));
                                }
                            }
                        }
                        if styled_button(ui, "Remove", p.surface_alt, p.fg, p.border).clicked() {
                            if let Some(k) = self.selected_repl.take() {
                                self.cfg.custom_words.replacements.remove(&k);
                                self.save_cw(p);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("Click cell to edit | Enter saves | Esc cancels").size(11.0).color(p.muted));
                        });
                    });
                });
            });
        });
    }

    fn current_cmd_map(&self) -> &BTreeMap<String, String> {
        match self.cmd_section {
            CmdSection::Sites => &self.cfg.commands.sites,
            CmdSection::SearchEngines => &self.cfg.commands.search_engines,
            CmdSection::CustomActions => &self.cfg.commands.custom_actions,
            CmdSection::Snippets => &self.cfg.commands.snippets,
            CmdSection::Apps => &self.cfg.commands.apps,
        }
    }

    fn current_cmd_map_mut(&mut self) -> &mut BTreeMap<String, String> {
        match self.cmd_section {
            CmdSection::Sites => &mut self.cfg.commands.sites,
            CmdSection::SearchEngines => &mut self.cfg.commands.search_engines,
            CmdSection::CustomActions => &mut self.cfg.commands.custom_actions,
            CmdSection::Snippets => &mut self.cfg.commands.snippets,
            CmdSection::Apps => &mut self.cfg.commands.apps,
        }
    }

    fn ui_commands(&mut self, ui: &mut egui::Ui, p: Palette) {
        let avail_h = ui.available_height();
        card_frame(p).show(ui, |ui| {
            let inner_w = ui.available_width();
            let card_inner_h = (avail_h - 30.0).max(380.0);
            ui.set_min_size(Vec2::new(inner_w, card_inner_h));

            ui.horizontal(|ui| {
                for (sec, lbl, tip) in [
                    (CmdSection::Sites, "Websites", "Say '<prefix> <name>' to open a URL in a new browser tab."),
                    (
                        CmdSection::SearchEngines,
                        "Search Engines",
                        "Works both ways:\n- 'search youtube for rain sounds'\n- 'search rain sounds on youtube'\nUse {query} in the URL template.",
                    ),
                    (
                        CmdSection::CustomActions,
                        "Custom Actions",
                        "Map any exact phrase OR {query} pattern directly to a URL or app (runs first, overriding defaults).",
                    ),
                    (CmdSection::Snippets, "Snippets", "Say the exact phrase alone to type a longer text snippet."),
                    (CmdSection::Apps, "Apps", "Say '<prefix> <name>' to launch a Windows app."),
                ] {
                    if pill_button(ui, lbl, self.cmd_section == sec, p, 8, 11.0, 26.0)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.cmd_section = sec;
                        self.selected_cmd = None;
                        self.editing_cmd = None;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    search_input(ui, &mut self.cmd_search, "Search commands...", p, 200.0);
                });
            });

            ui.add_space(8.0);

            let cq = self.cmd_search.trim().to_lowercase();
            let mut rows: Vec<(String, String)> = self
                .current_cmd_map()
                .iter()
                .filter(|(k, v)| cq.is_empty() || k.to_lowercase().contains(&cq) || v.to_lowercase().contains(&cq))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            rows.sort_by(|a, b| {
                let ord = if self.cmd_sort_col == 0 {
                    a.0.to_lowercase().cmp(&b.0.to_lowercase())
                } else {
                    a.1.to_lowercase().cmp(&b.1.to_lowercase())
                };
                if self.cmd_sort_asc { ord } else { ord.reverse() }
            });

            let (col0_name, col1_name) = match self.cmd_section {
                CmdSection::Sites => ("Site Name", "URL (opens in new tab)"),
                CmdSection::SearchEngines => ("Engine Name", "URL Template ({query})"),
                CmdSection::CustomActions => ("Spoken Phrase / Pattern ({query})", "URL or App to Open"),
                CmdSection::Snippets => ("Spoken Phrase", "Text to Type"),
                CmdSection::Apps => ("App Name", "Executable / Command"),
            };

            let mut commit_cmd: Option<(String, usize, String)> = None;
            let mut cancel_cmd = false;
            // Full-card height & width so zero dead void appears even when a section has 1 row!
            let table_h = (card_inner_h - 168.0).max(180.0);
            let box_w = (inner_w - 14.0).max(300.0);
            let col0_w = ((box_w - 16.0) * 0.30).max(200.0);
            let col1_w = ((box_w - 16.0) * 0.70).max(400.0);

            egui::Frame::new()
                .fill(p.input_bg)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(box_w, table_h));
                    ScrollArea::both()
                        .id_salt("cmd_scroll")
                        .auto_shrink([false, false])
                        .max_height(table_h)
                        .show(ui, |ui| {
                            egui::Grid::new("cmd_grid")
                                .num_columns(2)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    if sortable_header(ui, col0_name, self.cmd_sort_col == 0, self.cmd_sort_asc, col0_w, p).clicked() {
                                        if self.cmd_sort_col == 0 { self.cmd_sort_asc = !self.cmd_sort_asc; } else { self.cmd_sort_col = 0; self.cmd_sort_asc = true; }
                                    }
                                    if sortable_header(ui, col1_name, self.cmd_sort_col == 1, self.cmd_sort_asc, col1_w, p).clicked() {
                                        if self.cmd_sort_col == 1 { self.cmd_sort_asc = !self.cmd_sort_asc; } else { self.cmd_sort_col = 1; self.cmd_sort_asc = true; }
                                    }
                                    ui.end_row();

                                    if rows.is_empty() {
                                        ui.label(RichText::new("No entries yet. Add one below.").color(p.muted).italics());
                                        ui.label("");
                                        ui.end_row();
                                    }

                                    for (k, v) in &rows {
                                        let sel = self.selected_cmd.as_deref() == Some(k.as_str());
                                        if let Some((ek, ecol, draft)) = &mut self.editing_cmd {
                                            if ek == k && *ecol == 0 {
                                                let r = text_input_with_menu(ui, draft, "", p, col0_w);
                                                r.request_focus();
                                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                    commit_cmd = Some((ek.clone(), 0, draft.clone()));
                                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                    cancel_cmd = true;
                                                }
                                            } else {
                                                let r = full_width_selectable(ui, sel, k, p, col0_w);
                                                if r.double_clicked() || (r.clicked() && sel) {
                                                    self.editing_cmd = Some((k.clone(), 0, k.clone()));
                                                } else if r.clicked() {
                                                    self.selected_cmd = Some(k.clone());
                                                }
                                            }
                                        } else {
                                            let r = full_width_selectable(ui, sel, k, p, col0_w);
                                            if r.double_clicked() || (r.clicked() && sel) {
                                                self.editing_cmd = Some((k.clone(), 0, k.clone()));
                                            } else if r.clicked() {
                                                self.selected_cmd = Some(k.clone());
                                            }
                                        }

                                        if let Some((ek, ecol, draft)) = &mut self.editing_cmd {
                                            if ek == k && *ecol == 1 {
                                                let r = text_input_with_menu(ui, draft, "", p, col1_w);
                                                r.request_focus();
                                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                    commit_cmd = Some((ek.clone(), 1, draft.clone()));
                                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                    cancel_cmd = true;
                                                }
                                            } else {
                                                let r = full_width_selectable(ui, sel, v, p, col1_w);
                                                if r.double_clicked() || (r.clicked() && sel) {
                                                    self.editing_cmd = Some((k.clone(), 1, v.clone()));
                                                } else if r.clicked() {
                                                    self.selected_cmd = Some(k.clone());
                                                }
                                            }
                                        } else {
                                            let r = full_width_selectable(ui, sel, v, p, col1_w);
                                            if r.double_clicked() || (r.clicked() && sel) {
                                                self.editing_cmd = Some((k.clone(), 1, v.clone()));
                                            } else if r.clicked() {
                                                self.selected_cmd = Some(k.clone());
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                });

            if cancel_cmd {
                self.editing_cmd = None;
            } else if let Some((orig_k, col, draft)) = commit_cmd {
                self.editing_cmd = None;
                let sec = self.cmd_section;
                if col == 0 {
                    let nk = draft.trim().to_lowercase();
                    if !nk.is_empty() && nk != orig_k {
                        if let Some(val) = self.current_cmd_map_mut().remove(&orig_k) {
                            self.current_cmd_map_mut().insert(nk.clone(), val);
                            self.selected_cmd = Some(nk);
                            self.save_cmds(p);
                        }
                    }
                } else {
                    let nv = normalize_cmd_value(sec, draft.trim());
                    if !nv.is_empty() {
                        self.current_cmd_map_mut().insert(orig_k, nv);
                        self.save_cmds(p);
                    }
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let key_w = (inner_w * 0.28).clamp(160.0, 240.0);
                text_input_with_menu(ui, &mut self.new_cmd_key, "Voice trigger...", p, key_w);
                draw_right_arrow(ui, p.muted);
                let val_w = (inner_w - key_w - 102.0).max(160.0);
                let r2 = text_input_with_menu(ui, &mut self.new_cmd_val, "URL / value...", p, val_w);
                let enter = r2.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if styled_button(ui, "Add", p.accent, p.accent_fg, p.accent).clicked() || enter {
                    let k = self.new_cmd_key.trim().to_lowercase();
                    let v = normalize_cmd_value(self.cmd_section, self.new_cmd_val.trim());
                    if !k.is_empty() && !v.is_empty() {
                        self.current_cmd_map_mut().insert(k.clone(), v);
                        self.selected_cmd = Some(k);
                        self.new_cmd_key.clear();
                        self.new_cmd_val.clear();
                        self.save_cmds(p);
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if styled_button(ui, "Edit", p.surface_alt, p.fg, p.border).clicked() {
                    if let Some(k) = self.selected_cmd.clone() {
                        if let Some(v) = self.current_cmd_map().get(&k).cloned() {
                            self.editing_cmd = Some((k, 1, v));
                        }
                    }
                }
                if styled_button(ui, "Remove", p.surface_alt, p.fg, p.border).clicked() {
                    if let Some(k) = self.selected_cmd.take() {
                        self.current_cmd_map_mut().remove(&k);
                        self.save_cmds(p);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("Click cell to edit | Enter saves | Esc cancels").size(11.0).color(p.muted));
                });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Open Prefixes:").strong().color(p.fg));
                info_badge(
                    ui,
                    p,
                    "Comma-separated command words that trigger Websites and Apps (e.g. 'open, launch, go to').",
                );
                let pw = (inner_w - 235.0).max(160.0);
                let rp = text_input_with_menu(ui, &mut self.prefixes_text, "open, launch, go to", p, pw);
                let enter = rp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if styled_button(ui, "Save Prefixes", p.success, Color32::WHITE, p.success).clicked() || enter {
                    let mut prefs: Vec<String> = self
                        .prefixes_text
                        .split(',')
                        .map(|s| s.trim().to_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if prefs.is_empty() {
                        prefs.push("open".into());
                    }
                    self.prefixes_text = prefs.join(", ");
                    self.cfg.commands.open_prefixes = prefs;
                    self.save_cmds(p);
                }
            });
        });
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui, p: Palette) {
        let total_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 12.0;
        let col_w = ((total_w - gap) / 2.0).max(360.0);
        let cards_h = (avail_h - 46.0).max(350.0);

        let mut immediate_save_msg: Option<String> = None;
        let mut text_changed = false;
        let mut text_committed = false;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left Card: Controls & Behavior
            ui.allocate_ui_with_layout(Vec2::new(col_w, cards_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                card_frame(p).show(ui, |ui| {
                    let inner_w = ui.available_width();
                    let inner_h = (cards_h - 28.0).max(320.0);
                    ui.set_min_size(Vec2::new(inner_w, inner_h));
                    ScrollArea::vertical()
                        .id_salt("settings_left_scroll")
                        .auto_shrink([false, false])
                        .max_height(inner_h)
                        .show(ui, |ui| {
                            let w = (ui.available_width() - 10.0).max(260.0);
                            ui.label(RichText::new("Controls & Behavior").size(14.5).strong().color(p.fg));
                            ui.add_space(10.0);

                            // Hotkey + Record button (auto-saves immediately!)
                            ui.horizontal(|ui| {
                                ui.set_width(w);
                                ui.label(RichText::new("Hotkey").color(p.fg));
                                info_badge(
                                    ui,
                                    p,
                                    "Global trigger from any Windows app. Pick a preset or click 'Record...' to press any key, combo (Ctrl+Space), or Mouse4/Mouse5.",
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let rec_lbl = if self.recording_hotkey { "Press key..." } else { "Record..." };
                                    let rec_bg = if self.recording_hotkey { p.accent } else { p.surface_alt };
                                    let rec_fg = if self.recording_hotkey { p.accent_fg } else { p.fg };
                                    if styled_button(ui, rec_lbl, rec_bg, rec_fg, p.border).clicked() {
                                        self.recording_hotkey = !self.recording_hotkey;
                                        self.rec_held_mods.clear();
                                        self.rec_prev_down.clear();
                                        if self.recording_hotkey {
                                            self.flash("Press any key, combo, or Mouse4/Mouse5 (Esc cancels)", p.accent);
                                        }
                                    }

                                    let cur_lbl = format_hotkey(&self.cfg.settings.hotkey);
                                    let cb_w = (w - 205.0).clamp(115.0, 165.0);
                                    egui::ComboBox::from_id_salt("hk_combo")
                                        .width(cb_w)
                                        .truncate()
                                        .selected_text(cur_lbl)
                                        .show_ui(ui, |ui| {
                                            for (lbl, code) in HOTKEY_PRESETS {
                                                if ui.selectable_label(self.cfg.settings.hotkey == *code, *lbl).clicked() {
                                                    if self.cfg.settings.hotkey != *code {
                                                        self.cfg.settings.hotkey = (*code).to_string();
                                                        immediate_save_msg = Some(format!("Hotkey saved: {lbl}"));
                                                    }
                                                }
                                            }
                                        });
                                });
                            });
                            ui.add_space(7.0);

                            // Trigger Mode (auto-saves immediately!)
                            ui.horizontal(|ui| {
                                ui.set_width(w);
                                ui.label(RichText::new("Trigger Mode").color(p.fg));
                                info_badge(
                                    ui,
                                    p,
                                    "- hold: Hold the hotkey while speaking, release to transcribe (Esc cancels).\n- toggle: Tap once to start, tap again to stop.",
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let prev = self.cfg.settings.trigger_mode.clone();
                                    egui::ComboBox::from_id_salt("mode_combo")
                                        .width(150.0)
                                        .selected_text(&self.cfg.settings.trigger_mode)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut self.cfg.settings.trigger_mode, "hold".into(), "hold");
                                            ui.selectable_value(&mut self.cfg.settings.trigger_mode, "toggle".into(), "toggle");
                                        });
                                    if self.cfg.settings.trigger_mode != prev {
                                        immediate_save_msg = Some(format!("Trigger mode: {}", self.cfg.settings.trigger_mode));
                                    }
                                });
                            });
                            ui.add_space(7.0);

                            // Text Injection (auto-saves immediately!)
                            ui.horizontal(|ui| {
                                ui.set_width(w);
                                ui.label(RichText::new("Text Injection").color(p.fg));
                                info_badge(
                                    ui,
                                    p,
                                    "- auto: Direct keystrokes for short text/URLs (never touches clipboard), clipboard paste (with restore) for long text.\n- sendinput: Always keystrokes.\n- clipboard: Always Ctrl+V.",
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let prev = self.cfg.settings.injection_method.clone();
                                    egui::ComboBox::from_id_salt("inj_combo")
                                        .width(150.0)
                                        .selected_text(&self.cfg.settings.injection_method)
                                        .show_ui(ui, |ui| {
                                            for m in ["auto", "sendinput", "clipboard"] {
                                                ui.selectable_value(&mut self.cfg.settings.injection_method, m.into(), m);
                                            }
                                        });
                                    if self.cfg.settings.injection_method != prev {
                                        immediate_save_msg = Some(format!("Text injection: {}", self.cfg.settings.injection_method));
                                    }
                                });
                            });

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(10.0);

                            if toggle_row_w(
                                ui,
                                w,
                                "Voice commands ('open github', 'search ...')",
                                "Executes standalone commands. Full sentences mentioning 'open github' are typed safely as prose.",
                                &mut self.cfg.settings.command_mode_enabled,
                                p,
                            ) {
                                immediate_save_msg = Some("Voice commands updated".into());
                            }
                            ui.add_space(8.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Smart URL & /slash formatting",
                                "Formats spoken domains ('linkedin dot com' -> 'linkedin.com') and URL paths ('slash settings' -> '/settings').",
                                &mut self.cfg.settings.url_normalization_enabled,
                                p,
                            ) {
                                immediate_save_msg = Some("Smart URL formatting updated".into());
                            }
                            ui.add_space(8.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Smart spacing between sentences",
                                "Auto-inserts a single space between continuous sentences dictated into the same window (never on URLs or /paths).",
                                &mut self.cfg.settings.smart_leading_space,
                                p,
                            ) {
                                immediate_save_msg = Some("Smart spacing updated".into());
                            }
                            ui.add_space(8.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Auto-press Enter after URL / path",
                                "Automatically presses Enter right after typing a URL or /path.",
                                &mut self.cfg.settings.auto_press_enter_on_url,
                                p,
                            ) {
                                immediate_save_msg = Some("Auto-Enter setting updated".into());
                            }
                            ui.add_space(8.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Show floating status pill",
                                "Displays a rounded non-focus-stealing badge at the bottom of your screen with a live mic level dot.",
                                &mut self.cfg.settings.show_overlay,
                                p,
                            ) {
                                immediate_save_msg = Some("Floating pill setting updated".into());
                            }
                            ui.add_space(8.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Subtle beep on start/stop recording",
                                "Plays a brief tone when recording starts, stops, or is cancelled.",
                                &mut self.cfg.settings.sound_feedback,
                                p,
                            ) {
                                immediate_save_msg = Some("Sound feedback updated".into());
                            }
                        });
                });
            });

            // Right Card: Audio, Privacy, Speech Model Pack & Engine (auto-saves everything!)
            ui.allocate_ui_with_layout(Vec2::new(col_w, cards_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                card_frame(p).show(ui, |ui| {
                    let inner_w = ui.available_width();
                    let inner_h = (cards_h - 28.0).max(320.0);
                    ui.set_min_size(Vec2::new(inner_w, inner_h));
                    ScrollArea::vertical()
                        .id_salt("settings_right_scroll")
                        .auto_shrink([false, false])
                        .max_height(inner_h)
                        .show(ui, |ui| {
                            let w = (ui.available_width() - 10.0).max(260.0);
                            ui.label(RichText::new("Audio, Speech Pack & Engine").size(14.5).strong().color(p.fg));
                            ui.add_space(8.0);

                            // Microphone selector + Test button (auto-saves immediately!)
                            ui.horizontal(|ui| {
                                ui.set_width(w);
                                ui.label(RichText::new("Microphone").color(p.fg));
                                info_badge(
                                    ui,
                                    p,
                                    "Select which Windows microphone TinyVoice records from. Changes save immediately; click 'Test' to check live volume.",
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let testing = self.mic_test.is_running();
                                    let tlbl = if testing { "Stop" } else { "Test" };
                                    let tbg = if testing { p.accent } else { p.surface_alt };
                                    let tfg = if testing { p.accent_fg } else { p.fg };
                                    if styled_button(ui, tlbl, tbg, tfg, p.border)
                                        .on_hover_text("Start/stop a 6-second live volume meter on the selected microphone.")
                                        .clicked()
                                    {
                                        if testing {
                                            self.mic_test.stop();
                                            self.mic_test_started = None;
                                        } else {
                                            self.mic_test_peak_seen = false;
                                            match self.mic_test.start(&self.cfg.settings.input_device) {
                                                Ok(()) => self.mic_test_started = Some(Instant::now()),
                                                Err(err) => self.flash(format!("Mic test failed: {err}"), p.danger),
                                            }
                                        }
                                    }

                                    let sel_lbl = self
                                        .mic_devices
                                        .iter()
                                        .find(|(_, v)| v == &self.cfg.settings.input_device)
                                        .map(|(l, _)| l.as_str())
                                        .unwrap_or("System Default");
                                    let prev_dev = self.cfg.settings.input_device.clone();
                                    let mic_cb_w = (w - 195.0).clamp(115.0, 180.0);
                                    egui::ComboBox::from_id_salt("mic_combo")
                                        .width(mic_cb_w)
                                        .truncate()
                                        .selected_text(truncate_label(sel_lbl, 24))
                                        .show_ui(ui, |ui| {
                                            for (lbl, val) in &self.mic_devices {
                                                ui.selectable_value(&mut self.cfg.settings.input_device, val.clone(), lbl);
                                            }
                                        });
                                    if self.cfg.settings.input_device != prev_dev {
                                        immediate_save_msg = Some("Microphone saved".into());
                                        if self.mic_test.is_running() {
                                            let _ = self.mic_test.start(&self.cfg.settings.input_device);
                                            self.mic_test_started = Some(Instant::now());
                                            self.mic_test_peak_seen = false;
                                        }
                                    }
                                });
                            });

                            if self.mic_test.is_running() {
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.set_width(w);
                                    let (lbl, col) = if self.mic_test_peak_seen {
                                        ("Mic active (OK)", p.success)
                                    } else {
                                        ("Speak now...", p.muted)
                                    };
                                    ui.label(RichText::new(lbl).size(11.5).strong().color(col));
                                    let lvl = self.mic_test.level().clamp(0.0, 1.0);
                                    let bar_col = if lvl > 0.85 {
                                        p.danger
                                    } else if lvl > 0.45 {
                                        p.accent
                                    } else {
                                        p.success
                                    };
                                    let bar_w = (ui.available_width() - 4.0).max(80.0);
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 10.0), Sense::hover());
                                    ui.painter().rect_filled(rect, CornerRadius::same(5), p.toggle_off);
                                    let mut fill = rect;
                                    fill.set_width((rect.width() * lvl).max(4.0));
                                    ui.painter().rect_filled(fill, CornerRadius::same(5), bar_col);
                                });
                            }

                            ui.add_space(5.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Launch on Windows startup",
                                "Automatically starts TinyVoice quietly in your system tray when you sign in to Windows.",
                                &mut self.startup_enabled,
                                p,
                            ) {
                                if set_startup_enabled(self.startup_enabled) {
                                    self.flash(
                                        if self.startup_enabled { "Windows startup enabled" } else { "Windows startup disabled" },
                                        p.success,
                                    );
                                } else {
                                    self.startup_enabled = is_startup_enabled();
                                    self.flash("Could not update startup registry", p.danger);
                                }
                            }

                            ui.add_space(5.0);
                            if toggle_row_w(
                                ui,
                                w,
                                "Save transcripts to disk log",
                                "When OFF (recommended), spoken words are never written to tinyvoice.log - Recent Log stays in session RAM only.",
                                &mut self.cfg.settings.log_transcripts_to_disk,
                                p,
                            ) {
                                immediate_save_msg = Some("Privacy log setting saved".into());
                            }

                            ui.add_space(7.0);
                            ui.separator();
                            ui.add_space(6.0);

                            // Speech Pack Picker (all 38 official TinyASR packs + 1-click download & switch!)
                            let dl_snap = self.downloader.snapshot();
                            let is_downloading = matches!(dl_snap, DownloadPhase::Downloading { .. });
                            let cur_pack = find_pack_by_id(&self.selected_pack_id);
                            let sel_installed = cur_pack.map(|pk| pk.is_installed(&self.root_dir)).unwrap_or(false);
                            let mut activate_pack_now: Option<String> = None;

                            ui.horizontal(|ui| {
                                ui.set_width(w);
                                ui.label(RichText::new("Speech Pack").color(p.fg));
                                info_badge(
                                    ui,
                                    p,
                                    "Choose from all 38 official TinyASR INT4 packs (75 languages, ~29-38 MB each).\n\n\
                                     - [Installed] packs switch immediately & hot-reload in the tray.\n\
                                     - Other packs download directly from Hugging Face with one click.",
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let show_action_btn = is_downloading || !sel_installed;
                                    if is_downloading {
                                        if styled_button(ui, "Cancel", p.surface_alt, p.danger, p.border)
                                            .on_hover_text("Cancel the current model download.")
                                            .clicked()
                                        {
                                            self.downloader.cancel();
                                            self.flash("Download cancelled", p.muted);
                                        }
                                    } else if !sel_installed {
                                        if styled_button(ui, "Download", p.accent, p.accent_fg, p.accent)
                                            .on_hover_text("Download and automatically activate this TinyASR language pack.")
                                            .clicked()
                                        {
                                            self.downloader
                                                .start_download(self.root_dir.clone(), self.selected_pack_id.clone());
                                        }
                                    }

                                    let pack_cb_w = if show_action_btn {
                                        (w - 210.0).clamp(115.0, 175.0)
                                    } else {
                                        (w - 132.0).clamp(160.0, 255.0)
                                    };
                                    let cur_text = cur_pack
                                        .map(|pk| format!("{} ({})", pk.id, pk.label))
                                        .unwrap_or_else(|| self.selected_pack_id.clone());
                                    egui::ComboBox::from_id_salt("pack_combo")
                                        .width(pack_cb_w)
                                        .height(260.0)
                                        .truncate()
                                        .selected_text(truncate_label(&cur_text, 28))
                                        .show_ui(ui, |ui| {
                                            for pk in MODEL_PACKS {
                                                let inst = pk.is_installed(&self.root_dir);
                                                let tag = if inst {
                                                    "[Installed]".to_string()
                                                } else {
                                                    format!("[{:.1} MB]", pk.size_mb)
                                                };
                                                let row_lbl = format!("{tag}  {}", pk.label);
                                                let is_sel = self.selected_pack_id.eq_ignore_ascii_case(pk.id);
                                                if ui.selectable_label(is_sel, row_lbl).clicked() {
                                                    self.selected_pack_id = pk.id.to_string();
                                                    if inst {
                                                        activate_pack_now = Some(pk.id.to_string());
                                                    } else {
                                                        self.flash(
                                                            format!("Click Download to install {} ({:.1} MB)", pk.id, pk.size_mb),
                                                            p.accent,
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                });
                            });

                            if let Some(pid) = activate_pack_now {
                                self.activate_pack(&pid, p, "Switched pack");
                            }

                            // Inline live download progress bar
                            if let DownloadPhase::Downloading { stage, downloaded, total, .. } = &dl_snap {
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.set_width(w);
                                    let (frac, pct_txt) = if *total > 1 {
                                        let f = (*downloaded as f32 / *total as f32).clamp(0.0, 1.0);
                                        let d_mb = *downloaded as f64 / (1024.0 * 1024.0);
                                        let t_mb = *total as f64 / (1024.0 * 1024.0);
                                        (f, format!("{stage}  ({d_mb:.1} / {t_mb:.1} MB · {:.0}%)", f * 100.0))
                                    } else if *total == 1 {
                                        (1.0, stage.clone())
                                    } else {
                                        (0.08, stage.clone())
                                    };
                                    ui.label(RichText::new(pct_txt).size(11.0).color(p.accent));
                                    ui.add_space(2.0);
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 7.0), Sense::hover());
                                    ui.painter().rect_filled(rect, CornerRadius::same(4), p.toggle_off);
                                    let mut fill = rect;
                                    fill.set_width((rect.width() * frac).max(6.0));
                                    ui.painter().rect_filled(fill, CornerRadius::same(4), p.accent);
                                });
                            }

                            ui.add_space(4.0);

                            // Smart Language Picker (dropdown of exact languages in active pack, or fallback text input)
                            let field_w = (w - 190.0).clamp(115.0, 175.0);
                            if let Some(active_pack) = find_pack_for_model_path(&self.cfg.settings.model_path) {
                                ui.horizontal(|ui| {
                                    ui.set_width(w);
                                    ui.label(RichText::new("Language").color(p.fg));
                                    info_badge(
                                        ui,
                                        p,
                                        "Active recognition language from your selected Speech Pack. Switches immediately on selection.",
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let cur_lang_lbl = active_pack
                                            .langs
                                            .iter()
                                            .find(|(c, _)| c.eq_ignore_ascii_case(&self.cfg.settings.language))
                                            .map(|(c, name)| format!("{name} ({c})"))
                                            .unwrap_or_else(|| self.cfg.settings.language.clone());
                                        egui::ComboBox::from_id_salt("lang_combo")
                                            .width(field_w)
                                            .truncate()
                                            .selected_text(cur_lang_lbl)
                                            .show_ui(ui, |ui| {
                                                for (code, name) in active_pack.langs {
                                                    let lbl = format!("{name} ({code})");
                                                    let sel = self.cfg.settings.language.eq_ignore_ascii_case(code);
                                                    if ui.selectable_label(sel, lbl).clicked() {
                                                        if !sel {
                                                            self.cfg.settings.language = (*code).to_string();
                                                            immediate_save_msg = Some(format!("Language switched to {name} ({code})"));
                                                        }
                                                    }
                                                }
                                            });
                                    });
                                });
                                ui.add_space(3.5);
                            } else {
                                let (ch, cm) = setting_text_row(
                                    ui,
                                    w,
                                    "Language Code",
                                    "ISO language code supported by your custom .tzf file (e.g. 'en', 'ru', 'ur').",
                                    &mut self.cfg.settings.language,
                                    field_w,
                                    p,
                                );
                                text_changed |= ch;
                                text_committed |= cm;
                            }

                            let (ch, cm) = setting_text_row(
                                ui,
                                w,
                                "Idle Unload (min)",
                                "Unloads TinyASR from RAM (~50 MB) after this many idle minutes. Set to 0 to keep loaded always.",
                                &mut self.idle_str,
                                field_w,
                                p,
                            );
                            text_changed |= ch;
                            text_committed |= cm;

                            let (ch, cm) = setting_text_row(
                                ui,
                                w,
                                "CPU Threads",
                                "Number of CPU threads TinyASR uses. Match your physical core count (e.g. 4) for best speed.",
                                &mut self.threads_str,
                                field_w,
                                p,
                            );
                            text_changed |= ch;
                            text_committed |= cm;

                            let (ch, cm) = setting_text_row(
                                ui,
                                w,
                                "Beam Width (1-4)",
                                "4 = best accuracy; 1 = fastest greedy decoding on low-end CPUs.",
                                &mut self.beam_str,
                                field_w,
                                p,
                            );
                            text_changed |= ch;
                            text_committed |= cm;

                            ui.add_space(4.0);
                            if expander_header(ui, "Advanced (Recording & Paths)", self.advanced_open, p).clicked() {
                                self.advanced_open = !self.advanced_open;
                            }
                            if self.advanced_open {
                                ui.add_space(4.0);
                                for (lbl, tip, field) in [
                                    ("Min Record (sec)", "Recordings shorter than this are ignored as accidental taps.", &mut self.min_sec_str),
                                    ("Max Record (sec)", "Maximum duration (seconds) for one continuous recording.", &mut self.max_sec_str),
                                    ("Model Path", "Path to uncompressed INT4 TinyASR .tzf file.", &mut self.cfg.settings.model_path),
                                    ("VAD Path", "Path to silero_vad.onnx.", &mut self.cfg.settings.vad_path),
                                ] {
                                    let (ch, cm) = setting_text_row(ui, w, lbl, tip, field, field_w, p);
                                    text_changed |= ch;
                                    text_committed |= cm;
                                }
                            }
                        });
                });
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            // Subtle auto-save status indicator (no manual Save button needed!)
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
            let dot_col = if self.settings_dirty_at.is_some() { p.accent } else { p.success };
            ui.painter().circle_filled(dot_rect.center(), 3.8, dot_col);
            let status_txt = if self.settings_dirty_at.is_some() {
                "Saving changes..."
            } else {
                "All changes auto-save & apply live"
            };
            ui.label(RichText::new(status_txt).size(11.5).color(p.muted));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if styled_button(ui, "Open Config Folder", p.surface_alt, p.fg, p.border).clicked() {
                    open_path(&self.cfg.config_dir());
                }
                if styled_button(ui, "Open Models Folder", p.surface_alt, p.fg, p.border).clicked() {
                    open_path(&self.root_dir.join("models"));
                }
            });
        });

        if text_changed {
            self.settings_dirty_at = Some(Instant::now());
        }
        if text_committed && self.settings_dirty_at.is_some() {
            self.try_autosave_text_settings(p, true);
        } else if let Some(msg) = immediate_save_msg {
            self.save_st(p, &msg);
        }
    }

    fn ui_recent_log(&mut self, ui: &mut egui::Ui, p: Palette) {
        let avail_h = ui.available_height();
        card_frame(p).show(ui, |ui| {
            let inner_w = ui.available_width();
            let card_inner_h = (avail_h - 30.0).max(380.0);
            ui.set_min_size(Vec2::new(inner_w, card_inner_h));

            ui.horizontal(|ui| {
                ui.label(RichText::new("Recent Voice History").size(14.5).strong().color(p.fg));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    info_badge(
                        ui,
                        p,
                        "Shows the last 40 local voice utterances.\nSelect any row and click 'Fix as Replacement' or 'Edit Action / URL'.",
                    );
                    search_input(ui, &mut self.log_search, "Search history...", p, 220.0);
                });
            });
            ui.add_space(8.0);

            let lq = self.log_search.trim().to_lowercase();
            let mut entries: Vec<(usize, &HistoryEntry)> = self
                .history
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, e)| {
                    lq.is_empty()
                        || e.raw.to_lowercase().contains(&lq)
                        || e.corrected.to_lowercase().contains(&lq)
                        || e.action.to_lowercase().contains(&lq)
                })
                .collect();

            if let Some(col) = self.log_sort_col {
                entries.sort_by(|(_, a), (_, b)| {
                    let ord = match col {
                        0 => a.raw.to_lowercase().cmp(&b.raw.to_lowercase()),
                        1 => a.corrected.to_lowercase().cmp(&b.corrected.to_lowercase()),
                        _ => a.action.to_lowercase().cmp(&b.action.to_lowercase()),
                    };
                    if self.log_sort_asc { ord } else { ord.reverse() }
                });
            }

            // Full-height, full-width table box with bottom-anchored action buttons!
            let table_h = (card_inner_h - 86.0).max(200.0);
            let box_w = (inner_w - 14.0).max(300.0);
            let c0_w = ((box_w - 28.0) * 0.28).max(190.0);
            let c1_w = ((box_w - 28.0) * 0.28).max(190.0);
            let c2_w = ((box_w - 28.0) * 0.44).max(280.0);

            egui::Frame::new()
                .fill(p.input_bg)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(box_w, table_h));
                    ScrollArea::both()
                        .id_salt("log_scroll")
                        .auto_shrink([false, false])
                        .max_height(table_h)
                        .show(ui, |ui| {
                            egui::Grid::new("log_grid")
                                .num_columns(3)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for (c, name, cw) in [
                                        (0, "TinyASR Heard", c0_w),
                                        (1, "Corrected Output", c1_w),
                                        (2, "Action", c2_w),
                                    ] {
                                        if sortable_header(ui, name, self.log_sort_col == Some(c), self.log_sort_asc, cw, p).clicked() {
                                            if self.log_sort_col == Some(c) {
                                                self.log_sort_asc = !self.log_sort_asc;
                                            } else {
                                                self.log_sort_col = Some(c);
                                                self.log_sort_asc = true;
                                            }
                                        }
                                    }
                                    ui.end_row();

                                    if entries.is_empty() {
                                        ui.label(RichText::new("No voice history yet. Hold your hotkey and speak!").color(p.muted).italics());
                                        ui.label("");
                                        ui.label("");
                                        ui.end_row();
                                    }

                                    for (orig_idx, entry) in &entries {
                                        let sel = self.selected_log_idx == Some(*orig_idx);
                                        for (val, cw) in [(&entry.raw, c0_w), (&entry.corrected, c1_w), (&entry.action, c2_w)] {
                                            if full_width_selectable(ui, sel, val, p, cw).clicked() {
                                                self.selected_log_idx = Some(*orig_idx);
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if styled_button(ui, "Fix as Replacement", p.accent, p.accent_fg, p.accent)
                    .on_hover_text("Prefills Custom Words -> Auto-Replacements with the misheard phrase.")
                    .clicked()
                {
                    if let Some(idx) = self.selected_log_idx {
                        if let Some(entry) = self.history.get(idx) {
                            let heard = entry.raw.trim().trim_matches(|c: char| ".,!?;:".contains(c)).to_lowercase();
                            if !heard.is_empty() {
                                self.new_repl_heard = heard.clone();
                                self.new_repl_target.clear();
                                self.tab = Tab::CustomWords;
                                self.flash(format!("Type what '{heard}' should become -> click Add"), p.accent);
                            }
                        }
                    }
                }

                if styled_button(ui, "Edit Action / URL", p.success, Color32::WHITE, p.success)
                    .on_hover_text("Prefills Commands & Sites -> Custom Actions with both the spoken phrase and its current URL.")
                    .clicked()
                {
                    if let Some(idx) = self.selected_log_idx {
                        if let Some(entry) = self.history.get(idx).cloned() {
                            let phrase = (if entry.corrected.is_empty() { &entry.raw } else { &entry.corrected })
                                .trim()
                                .trim_matches(|c: char| "\"'.,!?;:…".contains(c))
                                .to_lowercase();
                            let re = Regex::new(r"^(?:open_url|launch_app)\('(.*)'\)$").unwrap();
                            let extracted = re
                                .captures(&entry.action)
                                .map(|c| c[1].to_string())
                                .unwrap_or_default();
                            if !phrase.is_empty() {
                                self.new_cmd_key = phrase.clone();
                                self.new_cmd_val = extracted;
                                self.tab = Tab::Commands;
                                self.cmd_section = CmdSection::CustomActions;
                                self.flash(format!("Edit URL/action for '{phrase}' (or use {{query}}) -> click Add"), p.success);
                            }
                        }
                    }
                }

                if styled_button(ui, "Refresh", p.surface_alt, p.fg, p.border).clicked() {
                    self.history = load_session_history();
                }
                if styled_button(ui, "Newest First", p.surface_alt, p.fg, p.border).clicked() {
                    self.log_sort_col = None;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(ui, "Clear Logs", p.surface_alt, p.danger, p.border)
                        .on_hover_text("Clears Recent Voice History and resets tinyvoice.log on disk (asks for confirmation first).")
                        .clicked()
                    {
                        self.show_clear_confirm = true;
                    }
                });
            });
        });
    }
}

// ------------------------------------------------------------------ Crisp Vector Widgets & Helpers
fn card_frame(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let t: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{t}...")
    }
}

/// Crisp painted vector triangle (up / down / right) — guaranteed sharp, zero font tofu boxes!
fn paint_triangle(painter: &egui::Painter, center: egui::Pos2, r: f32, dir: &str, color: Color32) {
    let pts = match dir {
        "up" => vec![
            egui::pos2(center.x, center.y - r * 0.75),
            egui::pos2(center.x - r, center.y + r * 0.75),
            egui::pos2(center.x + r, center.y + r * 0.75),
        ],
        "down" => vec![
            egui::pos2(center.x - r, center.y - r * 0.75),
            egui::pos2(center.x + r, center.y - r * 0.75),
            egui::pos2(center.x, center.y + r * 0.75),
        ],
        _ => vec![
            egui::pos2(center.x - r * 0.65, center.y - r),
            egui::pos2(center.x + r * 0.85, center.y),
            egui::pos2(center.x - r * 0.65, center.y + r),
        ],
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Crisp painted vector right-arrow between "From" and "To" input boxes.
fn draw_right_arrow(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 20.0), Sense::hover());
    let cy = rect.center().y;
    let p = ui.painter();
    p.line_segment(
        [egui::pos2(rect.left() + 2.0, cy), egui::pos2(rect.right() - 4.0, cy)],
        Stroke::new(1.5_f32, color),
    );
    paint_triangle(p, egui::pos2(rect.right() - 4.0, cy), 3.6, "right", color);
}

/// Sortable column header button with crisp vector ▲/▼ arrow, bottom divider, and full column width.
fn sortable_header(
    ui: &mut egui::Ui,
    title: &str,
    active: bool,
    asc: bool,
    width: f32,
    p: Palette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let col = if resp.hovered() || active { p.fg } else { p.muted };
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_string(), egui::FontId::proportional(12.0), col);
    let text_pos = egui::pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0 - 1.0);
    let text_end_x = text_pos.x + galley.size().x;
    ui.painter().galley(text_pos, galley, col);
    if active {
        paint_triangle(
            ui.painter(),
            egui::pos2(text_end_x + 9.0, rect.center().y - 1.0),
            3.5,
            if asc { "up" } else { "down" },
            p.accent,
        );
    }
    ui.painter().line_segment(
        [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
        Stroke::new(1.0_f32, p.border),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Compact A-Z / Z-A sort pill with crisp vector triangle.
fn sort_pill_button(ui: &mut egui::Ui, text: &str, asc: bool, p: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(66.0, 26.0), Sense::click());
    let fill = if resp.hovered() { p.surface_alt } else { p.surface_alt };
    let stroke = if resp.hovered() { Stroke::new(1.2_f32, p.accent) } else { Stroke::new(1.0_f32, p.border) };
    ui.painter().rect(rect, CornerRadius::same(8), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(11.5),
        p.fg,
    );
    paint_triangle(
        ui.painter(),
        egui::pos2(rect.right() - 13.0, rect.center().y),
        3.5,
        if asc { "up" } else { "down" },
        p.accent,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Collapsible section header with crisp vector ▶ / ▼ triangle.
fn expander_header(ui: &mut egui::Ui, title: &str, open: bool, p: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    let col = if resp.hovered() { p.fg } else { p.muted };
    paint_triangle(
        ui.painter(),
        egui::pos2(rect.left() + 6.0, rect.center().y),
        3.8,
        if open { "down" } else { "right" },
        if open { p.accent } else { col },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 17.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.0),
        col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Full-width selectable table cell so rows fill 100% of column width cleanly.
fn full_width_selectable(
    ui: &mut egui::Ui,
    selected: bool,
    text: &str,
    p: Palette,
    min_width: f32,
) -> egui::Response {
    let text_col = if selected { p.accent_fg } else { p.fg };
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(12.5),
        text_col,
    );
    let w = min_width.max(galley.size().x + 12.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(5), p.accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), p.surface_alt);
    }
    let pos = egui::pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, text_col);
    resp
}

fn normalize_cmd_value(sec: CmdSection, raw: &str) -> String {
    let v = raw.trim();
    if v.is_empty() {
        return String::new();
    }
    let has_scheme = v.starts_with("http://") || v.starts_with("https://");
    match sec {
        CmdSection::Sites | CmdSection::SearchEngines if !has_scheme => format!("https://{v}"),
        CmdSection::CustomActions if !has_scheme && !v.to_lowercase().ends_with(".exe") => {
            let re = Regex::new(r"(?i)^[a-z0-9\-]+\.[a-z]{2,}(?:/|$)").unwrap();
            if re.is_match(v) {
                format!("https://{v}")
            } else {
                v.to_string()
            }
        }
        _ => v.to_string(),
    }
}

fn pill_button(
    ui: &mut egui::Ui,
    text: &str,
    active: bool,
    p: Palette,
    radius: u8,
    padx: f32,
    height: f32,
) -> egui::Response {
    let fill = if active { p.accent } else { Color32::TRANSPARENT };
    let fg = if active { p.accent_fg } else { p.muted };
    let btn = egui::Button::new(RichText::new(text).strong().size(12.5).color(fg))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(radius))
        .min_size(Vec2::new(padx * 2.0 + 30.0, height));
    ui.add(btn)
}

fn styled_button(
    ui: &mut egui::Ui,
    text: &str,
    fill: Color32,
    fg: Color32,
    border: Color32,
) -> egui::Response {
    let btn = egui::Button::new(RichText::new(text).size(12.0).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(54.0, 26.0));
    ui.add(btn)
}

fn info_badge(ui: &mut egui::Ui, p: Palette, tooltip: &str) -> egui::Response {
    let size = Vec2::splat(16.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let bg = if resp.hovered() { p.accent } else { p.surface_alt };
    let fg = if resp.hovered() { p.accent_fg } else { p.muted };
    ui.painter().circle_filled(rect.center(), 8.0, bg);
    ui.painter().circle_stroke(rect.center(), 8.0, Stroke::new(1.0_f32, p.border));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        egui::FontId::proportional(10.0),
        fg,
    );
    resp.on_hover_text(tooltip)
}

fn toggle_row(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    value: &mut bool,
    p: Palette,
) -> bool {
    let w = ui.available_width();
    toggle_row_w(ui, w, label, tip, value, p)
}

fn toggle_row_w(
    ui: &mut egui::Ui,
    w: f32,
    label: &str,
    tip: &str,
    value: &mut bool,
    p: Palette,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_width(w);
        ui.label(RichText::new(label).size(12.5).color(p.fg)).on_hover_text(tip);
        info_badge(ui, p, tip);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let desired = Vec2::new(38.0, 20.0);
            let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
            if resp.clicked() {
                *value = !*value;
                resp.mark_changed();
                changed = true;
            }
            let anim = ui.ctx().animate_bool_responsive(resp.id, *value);
            let bg = if *value { p.accent } else { p.toggle_off };
            ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
            let cx = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), anim);
            let knob_col = if *value { p.accent_fg } else { Color32::WHITE };
            ui.painter().circle_filled(egui::pos2(cx, rect.center().y), 7.0, knob_col);
            resp.on_hover_text(tip);
        });
    });
    changed
}

fn modern_slider(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    val: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    decimals: usize,
    p: Palette,
) -> bool {
    let mut changed = false;
    let before = *val;
    let w = ui.available_width();
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.horizontal(|ui| {
            ui.set_width(w);
            ui.label(RichText::new(label).size(12.0).strong().color(p.fg)).on_hover_text(tip);
            info_badge(ui, p, tip);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::Frame::new()
                    .fill(p.surface_alt)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(7, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{:.prec$}", *val, prec = decimals))
                                .size(11.5)
                                .strong()
                                .color(p.accent),
                        );
                    });
            });
        });
        ui.add_space(3.0);
        // Stretch slider cleanly across the entire card width!
        ui.spacing_mut().slider_width = (w - 10.0).max(120.0);
        let resp = ui.add(
            egui::Slider::new(val, range)
                .step_by(step)
                .show_value(false)
                .trailing_fill(true),
        );
        if resp.drag_stopped() || (resp.changed() && !resp.dragged() && (*val - before).abs() > 1e-4) {
            changed = true;
        }
        resp.on_hover_text(tip);
    });
    changed
}

fn setting_text_row(
    ui: &mut egui::Ui,
    w: f32,
    label: &str,
    tip: &str,
    val: &mut String,
    field_width: f32,
    p: Palette,
) -> (bool, bool) {
    let mut changed = false;
    let mut committed = false;
    ui.horizontal(|ui| {
        ui.set_width(w);
        ui.label(RichText::new(label).color(p.fg)).on_hover_text(tip);
        info_badge(ui, p, tip);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let resp = text_input_with_menu(ui, val, "", p, field_width).on_hover_text(tip);
            if resp.changed() {
                changed = true;
            }
            if resp.lost_focus() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                committed = true;
            }
        });
    });
    ui.add_space(3.5);
    (changed, committed)
}

fn search_input(ui: &mut egui::Ui, query: &mut String, hint: &str, p: Palette, width: f32) {
    ui.horizontal(|ui| {
        let w = if query.is_empty() { width } else { (width - 24.0).max(60.0) };
        text_input_with_menu(ui, query, hint, p, w);
        if !query.is_empty() {
            if ui.add(egui::Button::new(RichText::new("x").size(11.5).strong().color(p.muted)).frame(false)).clicked() {
                query.clear();
            }
        }
    });
}

fn text_input_with_menu(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    _p: Palette,
    width: f32,
) -> egui::Response {
    let resp = ui.add_sized(
        [width, 26.0],
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .margin(Margin::symmetric(8, 4)),
    );
    resp.context_menu(|ui| {
        if ui.button("Cut          Ctrl+X").clicked() {
            ui.ctx().copy_text(text.clone());
            text.clear();
            ui.close_menu();
        }
        if ui.button("Copy        Ctrl+C").clicked() {
            ui.ctx().copy_text(text.clone());
            ui.close_menu();
        }
        if ui.button("Paste       Ctrl+V").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Clear").clicked() {
            text.clear();
            ui.close_menu();
        }
    });
    resp
}
