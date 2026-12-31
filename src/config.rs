//! JSON configuration loading, saving, atomic writes, hot-reload mtime tracking, and session history.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub engine: String,
    pub theme: String,
    pub language: String,
    pub input_device: String,
    pub model_path: String,
    pub vad_path: String,
    pub threads: usize,
    pub beam: usize,
    pub hotkey: String,
    pub trigger_mode: String,
    pub min_record_seconds: f64,
    pub max_record_seconds: f64,
    pub idle_unload_minutes: u64,
    pub injection_method: String,
    pub show_overlay: bool,
    pub sound_feedback: bool,
    pub auto_press_enter_on_url: bool,
    pub smart_leading_space: bool,
    pub log_transcripts_to_disk: bool,
    pub command_mode_enabled: bool,
    pub url_normalization_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: "tinyasr".into(),
            theme: "system".into(),
            language: "en".into(),
            input_device: String::new(),
            model_path: "models/en-ru-uk.tzf".into(),
            vad_path: "models/silero_vad.onnx".into(),
            threads: 4,
            beam: 4,
            hotkey: "alt_r".into(),
            trigger_mode: "hold".into(),
            min_record_seconds: 0.25,
            max_record_seconds: 30.0,
            idle_unload_minutes: 10,
            injection_method: "auto".into(),
            show_overlay: true,
            sound_feedback: false,
            auto_press_enter_on_url: false,
            smart_leading_space: true,
            log_transcripts_to_disk: false,
            command_mode_enabled: true,
            url_normalization_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandsConfig {
    pub sites: BTreeMap<String, String>,
    pub apps: BTreeMap<String, String>,
    pub snippets: BTreeMap<String, String>,
    pub custom_actions: BTreeMap<String, String>,
    pub open_prefixes: Vec<String>,
    pub search_engines: BTreeMap<String, String>,
}

impl Default for CommandsConfig {
    fn default() -> Self {
        let mut search_engines = BTreeMap::new();
        search_engines.insert("google".into(), "https://www.google.com/search?q={query}".into());
        search_engines.insert("youtube".into(), "https://www.youtube.com/results?search_query={query}".into());
        Self {
            sites: BTreeMap::new(),
            apps: BTreeMap::new(),
            snippets: BTreeMap::new(),
            custom_actions: BTreeMap::new(),
            open_prefixes: vec!["open".into(), "launch".into(), "go to".into()],
            search_engines,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomWordsConfig {
    pub bias_score: f32,
    pub words: Vec<String>,
    pub replacements: BTreeMap<String, String>,
    pub fuzzy_matching: bool,
    pub fuzzy_threshold: f64,
}

impl Default for CustomWordsConfig {
    fn default() -> Self {
        Self {
            bias_score: 2.0,
            words: Vec::new(),
            replacements: BTreeMap::new(),
            fuzzy_matching: true,
            fuzzy_threshold: 0.76,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AppConfig {
    pub root_dir: PathBuf,
    pub settings: Settings,
    pub commands: CommandsConfig,
    pub custom_words: CustomWordsConfig,
}

impl AppConfig {
    pub fn config_dir(&self) -> PathBuf {
        self.root_dir.join("config")
    }

    pub fn resolve_path(&self, raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            p
        } else {
            self.root_dir.join(p)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub raw: String,
    pub corrected: String,
    pub action: String,
}

/// Resolve TinySpeak root directory (next to executable, or parent if running from target/release or target/debug).
pub fn resolve_root_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("config").exists() || dir.join("models").exists() {
                return dir.to_path_buf();
            }
            // Running via `cargo run` / `target/release/tinyspeak.exe`
            if let Some(p1) = dir.parent() {
                if let Some(p2) = p1.parent() {
                    if p2.join("config").exists() || p2.join("models").exists() {
                        return p2.to_path_buf();
                    }
                }
            }
            return dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

const EMBEDDED_SETTINGS_EXAMPLE: &str = include_str!("../config/settings.example.json");
const EMBEDDED_COMMANDS_EXAMPLE: &str = include_str!("../config/commands.example.json");
const EMBEDDED_CUSTOM_WORDS_EXAMPLE: &str = include_str!("../config/custom_words.example.json");

fn ensure_from_example(path: &Path) {
    if path.exists() {
        return;
    }
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let example = path.with_file_name(format!("{stem}.example.json"));
        if example.exists() {
            let _ = fs::copy(&example, path);
            return;
        }
        let embedded = match stem {
            "settings" => Some(EMBEDDED_SETTINGS_EXAMPLE),
            "commands" => Some(EMBEDDED_COMMANDS_EXAMPLE),
            "custom_words" => Some(EMBEDDED_CUSTOM_WORDS_EXAMPLE),
            _ => None,
        };
        if let Some(content) = embedded {
            let _ = fs::write(path, content);
        }
    }
}

fn read_json_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    ensure_from_example(path);
    match fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => T::default(),
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, data: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut text = serde_json::to_string_pretty(data)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    text.push('\n');
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_config(root_dir: &Path) -> AppConfig {
    let cdir = root_dir.join("config");
    AppConfig {
        root_dir: root_dir.to_path_buf(),
        settings: read_json_or_default(&cdir.join("settings.json")),
        commands: read_json_or_default(&cdir.join("commands.json")),
        custom_words: read_json_or_default(&cdir.join("custom_words.json")),
    }
}

pub fn save_settings(root_dir: &Path, data: &Settings) -> std::io::Result<()> {
    write_json_atomic(&root_dir.join("config").join("settings.json"), data)
}

pub fn save_commands(root_dir: &Path, data: &CommandsConfig) -> std::io::Result<()> {
    write_json_atomic(&root_dir.join("config").join("commands.json"), data)
}

pub fn save_custom_words(root_dir: &Path, data: &CustomWordsConfig) -> std::io::Result<()> {
    write_json_atomic(&root_dir.join("config").join("custom_words.json"), data)
}

pub fn get_config_mtimes(root_dir: &Path) -> (u64, u64, u64) {
    let cdir = root_dir.join("config");
    let mtime = |name: &str| -> u64 {
        fs::metadata(cdir.join(name))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
    };
    (
        mtime("settings.json"),
        mtime("commands.json"),
        mtime("custom_words.json"),
    )
}

/// Runtime session history file shared between tray process and `--settings` GUI process.
/// Cleaned up on exit and on Clear Logs so privacy is preserved when `log_transcripts_to_disk` is off.
pub fn session_history_path() -> PathBuf {
    std::env::temp_dir().join("tinyspeak_session_history.json")
}

pub fn load_session_history() -> Vec<HistoryEntry> {
    let p = session_history_path();
    fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_session_history(entries: &[HistoryEntry]) {
    let p = session_history_path();
    if let Ok(json) = serde_json::to_string(entries) {
        let _ = fs::write(&p, json);
    }
}

pub fn clear_all_logs(root_dir: &Path) {
    let _ = fs::remove_file(session_history_path());
    let log_path = root_dir.join("tinyspeak.log");
    let _ = fs::write(&log_path, "");
    let _ = fs::remove_file(root_dir.join("tinyspeak.log.1"));
}

/// Capped rotating log writer (max 512 KB, 1 backup) matching Python RotatingFileHandler.
pub fn append_log_line(root_dir: &Path, line: &str) {
    use std::io::Write;
    let log_path = root_dir.join("tinyspeak.log");
    const MAX_BYTES: u64 = 512 * 1024;
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() >= MAX_BYTES {
            let backup = root_dir.join("tinyspeak.log.1");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(&log_path, &backup);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = writeln!(f, "{line}");
    }
}
