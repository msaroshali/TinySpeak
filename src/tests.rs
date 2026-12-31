//! Unit & live TinyASR integration tests for Pure Rust TinyVoice.

use crate::asr::TinyAsrEngine;
use crate::audio::list_input_devices;
use crate::config::{CommandsConfig, CustomWordsConfig, Settings};
use crate::custom_words::CustomWordProcessor;
use crate::hotkeys::{format_hotkey, is_mouse_hotkey, normalize_hotkey_spec, HotkeyMatcher};
use crate::injector::should_prepend_space;
use crate::router::{CommandRouter, RouteKind};
use crate::startup::is_startup_enabled;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

fn sample_configs() -> (Settings, CommandsConfig, CustomWordsConfig) {
    let settings = Settings::default();

    let mut sites = BTreeMap::new();
    sites.insert("github".into(), "https://github.com".into());
    sites.insert("instagram".into(), "https://www.instagram.com".into());
    sites.insert("linkedin".into(), "https://www.linkedin.com".into());
    sites.insert("facebook".into(), "https://www.facebook.com".into());
    sites.insert("gemini".into(), "https://gemini.google.com".into());

    let mut apps = BTreeMap::new();
    apps.insert("notepad".into(), "notepad.exe".into());

    let mut snippets = BTreeMap::new();
    snippets.insert("my email".into(), "alex@example.com".into());

    let mut custom_actions = BTreeMap::new();
    custom_actions.insert(
        "play {query}".into(),
        "https://www.youtube.com/results?search_query={query}".into(),
    );
    custom_actions.insert("my repo".into(), "https://github.com/alexdev/tinyvoice".into());

    let mut search_engines = BTreeMap::new();
    search_engines.insert("google".into(), "https://www.google.com/search?q={query}".into());
    search_engines.insert("youtube".into(), "https://www.youtube.com/results?search_query={query}".into());
    search_engines.insert("github".into(), "https://github.com/search?q={query}".into());

    let commands = CommandsConfig {
        sites,
        apps,
        snippets,
        custom_actions,
        open_prefixes: vec!["open".into(), "launch".into(), "go to".into()],
        search_engines,
    };

    let mut replacements = BTreeMap::new();
    replacements.insert("alex dev handle".into(), "alexdevhandle".into());
    replacements.insert("alix dev handl".into(), "alexdevhandle".into());

    let cw = CustomWordsConfig {
        bias_score: 2.0,
        words: vec!["alexdevhandle".into(), "GitHub".into(), "Instagram".into(), "LinkedIn".into()],
        replacements,
        fuzzy_matching: true,
        fuzzy_threshold: 0.76,
    };

    (settings, commands, cw)
}

#[test]
fn test_full_pipeline_25_cases() {
    let (settings, commands, cw_cfg) = sample_configs();
    let cw = CustomWordProcessor::new(&cw_cfg, &commands);
    let router = CommandRouter::new(&commands, &settings, &cw_cfg);

    let cases = [
        ("Alex Dev Handle.", RouteKind::TypeText, "alexdevhandle"),
        ("Alix dev handl.", RouteKind::TypeText, "alexdevhandle"),
        ("Alex dev handul.", RouteKind::TypeText, "alexdevhandle"),
        ("Github.com slash alex dev handle.", RouteKind::TypeText, "github.com/alexdevhandle"),
        ("Slash alix dev handl.", RouteKind::TypeText, "/alexdevhandle"),
        ("Slash.", RouteKind::TypeText, "/"),
        ("Forward slash settings slash profile.", RouteKind::TypeText, "/settings/profile"),
        ("LinkedIn dot com.", RouteKind::TypeText, "linkedin.com"),
        ("GitHub.com.", RouteKind::TypeText, "github.com"),
        ("Open GitHub.", RouteKind::OpenUrl, "https://github.com"),
        ("open github in a browser", RouteKind::OpenUrl, "https://github.com"),
        ("Go to Gemini.", RouteKind::OpenUrl, "https://gemini.google.com"),
        ("Open Instagram", RouteKind::OpenUrl, "https://www.instagram.com"),
        ("open linkedin", RouteKind::OpenUrl, "https://www.linkedin.com"),
        ("open facebook.", RouteKind::OpenUrl, "https://www.facebook.com"),
        ("open notepad", RouteKind::LaunchApp, "notepad.exe"),
        (
            "Can you search YouTube for lo fi beats?",
            RouteKind::OpenUrl,
            "https://www.youtube.com/results?search_query=lo+fi+beats",
        ),
        (
            "Search rain sounds on YouTube.",
            RouteKind::OpenUrl,
            "https://www.youtube.com/results?search_query=rain+sounds",
        ),
        (
            "Find python tutorials on GitHub.",
            RouteKind::OpenUrl,
            "https://github.com/search?q=python+tutorials",
        ),
        (
            "YouTube search rain sounds.",
            RouteKind::OpenUrl,
            "https://www.youtube.com/results?search_query=rain+sounds",
        ),
        (
            "Play rain sounds.",
            RouteKind::OpenUrl,
            "https://www.youtube.com/results?search_query=rain+sounds",
        ),
        ("My repo.", RouteKind::OpenUrl, "https://github.com/alexdev/tinyvoice"),
        ("my email", RouteKind::TypeText, "alex@example.com"),
        (
            "Please open GitHub and review the pull request.",
            RouteKind::TypeText,
            "Please open GitHub and review the pull request.",
        ),
        (
            "This is a completely unrelated sentence.",
            RouteKind::TypeText,
            "This is a completely unrelated sentence.",
        ),
    ];

    for (raw, exp_kind, exp_val) in cases {
        let corrected = cw.apply(raw);
        let res = router.route(&corrected);
        assert_eq!(
            (res.kind, res.value.as_str()),
            (exp_kind, exp_val),
            "Failed for raw={raw:?} (corrected={corrected:?})"
        );
    }
}

#[test]
fn test_hotkeys_spacing_and_devices() {
    let mut m = HotkeyMatcher::new("alt_r");
    assert!(!m.on_key_press("alt_l"));
    assert!(m.on_key_press("alt_r"));
    assert!(!m.on_key_press("alt_r"));
    assert!(m.on_key_release("alt_r"));

    let mut mc = HotkeyMatcher::new("ctrl+space");
    assert_eq!(format_hotkey("ctrl+space"), "Ctrl + Space");
    assert!(!mc.on_key_press("ctrl_l"));
    assert!(mc.on_key_press("space"));
    assert!(mc.on_key_release("space"));

    assert!(is_mouse_hotkey("mouse_x1"));
    let mut mm = HotkeyMatcher::new("mouse_x1");
    assert_eq!(mm.on_mouse_button("mouse_x1", true), (true, false));
    assert_eq!(mm.on_mouse_button("mouse_x1", false), (false, true));
    assert_eq!(normalize_hotkey_spec("ctrl_l + space"), "ctrl+space");

    assert!(should_prepend_space("How are you?", false, true, true, 3.0, "Hello there."));
    assert!(!should_prepend_space("How are you?", false, true, false, 3.0, "Hello there."));
    assert!(!should_prepend_space("/settings", true, true, true, 2.0, "github.com"));
    assert!(!should_prepend_space("How are you?", false, true, true, 60.0, "Hello there."));

    let devs = list_input_devices();
    assert_eq!(devs[0], ("System Default".into(), String::new()));
    let _ = is_startup_enabled();
}

#[test]
fn test_live_inprocess_tinyasr() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let model = root.join("models").join("en-ru-uk.tzf");
    let vad = root.join("models").join("silero_vad.onnx");
    if !model.exists() || !vad.exists() {
        return;
    }

    let mut engine = TinyAsrEngine::new(model, vad, "en".into(), 4, 4);
    engine.load().expect("load_file failed");

    let wav_path = std::env::temp_dir().join("tinyvoice_rust_test.wav");
    let ps = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono); \
         $s.SetOutputToWaveFile('{}', $fmt); \
         $s.Speak('open github'); \
         $s.Dispose();",
        wav_path.display()
    );
    let st = Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status();
    if let Ok(status) = st {
        if status.success() && wav_path.exists() {
            let bytes = std::fs::read(&wav_path).unwrap();
            let _ = std::fs::remove_file(&wav_path);
            // Skip standard 44-byte WAV header
            if bytes.len() > 44 {
                let pcm: Vec<f32> = bytes[44..]
                    .chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                    .collect();
                let (settings, commands, cw_cfg) = sample_configs();
                let cw = CustomWordProcessor::new(&cw_cfg, &commands);
                let router = CommandRouter::new(&commands, &settings, &cw_cfg);
                let bias = cw.build_context_bias();
                let raw = engine.transcribe(&pcm, Some(&bias)).expect("transcribe failed");
                let dec = router.route(&cw.apply(&raw));
                assert_eq!(dec.kind, RouteKind::OpenUrl, "Expected OpenUrl for raw={raw:?}");
                assert_eq!(dec.value, "https://github.com");
            }
        }
    }
    engine.unload();
}

#[test]
fn test_model_pack_catalog() {
    use crate::models::{find_pack_by_id, find_pack_for_model_path, MODEL_PACKS};
    use std::collections::HashSet;

    assert_eq!(MODEL_PACKS.len(), 38);
    let mut ids = HashSet::new();
    for pk in MODEL_PACKS {
        assert!(ids.insert(pk.id), "duplicate pack id: {}", pk.id);
        assert!(!pk.langs.is_empty(), "empty langs for {}", pk.id);
        assert!(pk.size_mb > 20.0 && pk.size_mb < 45.0);
    }

    let en = find_pack_for_model_path("models/en-ru-uk.tzf").expect("en-ru-uk missing");
    assert_eq!(en.id, "en-ru-uk");
    assert!(en.supports_lang("en"));
    assert!(en.supports_lang("RU"));
    assert!(!en.supports_lang("ur"));

    let ur = find_pack_by_id("hi-mr-ur").expect("hi-mr-ur missing");
    assert!(ur.supports_lang("ur"));
    assert_eq!(ur.rel_model_path(), "models/hi-mr-ur.tzf");
}

#[test]
#[ignore]
fn test_live_winhttp_download_vad() {
    use crate::models::{download_and_gunzip, DownloadPhase, HF_MODELS_PREFIX};
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    let tmp_out = std::env::temp_dir().join("tinyvoice_winhttp_test_vad.onnx");
    let _ = std::fs::remove_file(&tmp_out);
    let state = Arc::new(Mutex::new(DownloadPhase::Idle));
    let cancel = Arc::new(AtomicBool::new(false));

    download_and_gunzip(
        &format!("{HF_MODELS_PREFIX}/silero_vad.onnx.gz"),
        &tmp_out,
        "silero_vad",
        "Downloading Silero VAD",
        &state,
        &cancel,
    )
    .expect("WinHTTP live download failed");

    let len = std::fs::metadata(&tmp_out).expect("output missing").len();
    println!("Live WinHTTP downloaded & decompressed silero_vad.onnx: {len} bytes");
    assert!(len > 2_000_000, "unexpectedly small ONNX: {len}");
    let _ = std::fs::remove_file(&tmp_out);
}
