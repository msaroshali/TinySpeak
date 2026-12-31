# TinyVoice

**A single `6.60 MB`, 100% offline Windows voice-command, smart URL, and system-wide dictation app written in pure Rust — powered in-process by Telegram's [TinyASR](https://github.com/dkaraush/tinyasr).**

* **Single `6.60 MB` executable (`tinyvoice.exe`)** — zero Python, zero `.dll`s, zero Node/WebView2, zero GPU required
* **~60–66 MB RAM** with TinyASR + Silero VAD loaded (~10–15 MB after idle auto-unload)
* **~247 ms** model load · **50–130 ms** transcription latency on a 4th-gen Intel Core i7-4770 (AVX2)
* **Zero GUI RAM while closed:** the always-on tray runs on a pure Win32 loop and spawns the hardware-accelerated `egui` Settings window lazily via `tinyvoice.exe --settings`

---

## Features

* **Instant Voice Commands (`< 1 ms` rule router, no LLM required):**
  * Open websites, run searches in natural phrasing (*"search youtube for rain sounds"*, *"search rain sounds on youtube"*, *"find python on github"*), launch Windows apps, or expand text snippets.
  * **Custom Actions (`{query}` patterns):** Bind any exact phrase or wildcard pattern directly to any URL or app (e.g., `play {query}` → YouTube search). Custom Actions run first so you can override any command or search phrasing.
  * Safe prose detection: full sentences mentioning *"open github"* are typed normally instead of hijacking your browser.
* **Smart URL, `/slash` & Multi-Sentence Formatting:**
  * *"linkedin dot com"* → `linkedin.com` · *"github.com slash yourname"* → `github.com/yourname` · *"slash settings"* → `/settings`
  * Smart spacing inserts a single space between continuous sentences dictated into the same foreground window (never on URLs, `/paths`, or after switching windows).
* **Native Context Biasing + Custom Words:**
  * Feeds custom names, usernames, and jargon directly into `tinyasr::Transcription::set_context` *plus* single-pass exact replacements and multi-word phonetic/fuzzy post-correction.
  * **Recent Log** lets you select any utterance and click **`Fix as Replacement`** (prefills what TinyASR heard) or **`Edit Action / URL`** (prefills the phrase and URL directly in Custom Actions).
* **Modern Native Settings GUI (`eframe`/`egui` · `System` / `Dark` / `Light`):**
  * Native Windows Segoe UI typography, custom painted vector indicators, custom circular mic window icon, rounded pill tabs, animated ON/OFF switches, full-width sliders with `?` tooltips, live search bars, sortable columns, full-height/full-width scrollable tables, inline click-to-edit cells, and `Ctrl+Z`/`Y`/`X`/`C`/`V`/`A` + right-click context menus.
  * **Microphone picker + live 6-second `Test` volume bar**, **Custom Hotkey Recorder** (single keys, combos like `Ctrl+Space`, or `Mouse4`/`Mouse5`), **`Esc` to cancel recording**, **Launch on Windows Startup**, **rounded Win32 floating pill with live pulsing mic-level dot**, and **privacy-first rotating logs** (transcripts stay in session RAM only by default + confirmed **`Clear Logs`**).

---

## Voice Examples

| You Say | TinyVoice Does |
| :--- | :--- |
| *"open github"* / *"go to instagram"* | Opens the site in a new browser tab |
| *"search youtube for rain sounds"* | Opens YouTube search for `rain sounds` |
| *"search rain sounds on youtube"* | Opens YouTube search for `rain sounds` |
| *"find tinyasr on github"* | Opens GitHub search for `tinyasr` |
| *"linkedin dot com"* | Types `linkedin.com` |
| *"github.com slash yourname"* | Types `github.com/yourname` |
| *"slash settings"* | Types `/settings` |
| *"open notepad"* | Launches `notepad.exe` |
| *"I want to open github later."* | Types the full sentence normally (prose guard) |

---

## Measured Benchmarks (Intel Core i7-4770 · 4C/8T · CPU Only)

| Metric | Python + DLL (v1) | Pure Rust (v2) |
| :--- | :---: | :---: |
| Distributable App Size (excl. models) | ~92 MB (`.venv` + code + DLL) | **6.60 MB single `tinyvoice.exe`** |
| Model + VAD (`en-ru-uk.tzf` + `silero_vad.onnx`) | 38.6 MB | **38.6 MB** |
| Active Tray RAM (TinyASR loaded) | 76.9 MB | **~60–66 MB** |
| Model Cold Load Time | ~276 ms | **247 ms** |
| Transcription Speed (1.8s–2.9s phrases) | 51–136 ms | **50–130 ms** *(14×–44× real-time)* |
| Runtime Dependencies | Python 3 + pip packages | **None (100% standalone `.exe`)** |

---

## Architecture

```text
tinyvoice.exe (Tray Mode — Pure Win32 Loop, 0 GPU/GUI Overhead)
  ├── WH_KEYBOARD_LL / WH_MOUSE_LL global hotkey hooks (+ Esc cancel)
  ├── cpal dedicated WASAPI audio thread (device picker + live RMS meter)
  ├── tinyasr crate linked in-process (INT4 Zipformer + Silero VAD + native context biasing)
  ├── CustomWordProcessor (single-pass replacements + phonetic/fuzzy multi-word match)
  ├── CommandRouter (<1 ms: Custom Actions → Natural Search → Sites/Apps → Smart URL/Slash → Prose)
  ├── Win32 SendInput / Clipboard paste (+ smart leading space) & ShellExecuteW
  └── Win32 Rounded Layered Pill Overlay (live pulsing mic dot, WS_EX_NOACTIVATE)

tinyvoice.exe --settings (Spawned on Tray Click, Exits Cleanly on Close)
  └── eframe / egui Hardware-Accelerated Modern Settings GUI (System / Dark / Light)
```

---

## Quick Start (Windows 10 / 11)

### Option A: Prebuilt Release Binary (Fastest)
1. Download `tinyvoice.exe` from GitHub **Releases** into a folder (e.g., `TinyVoice\`).
2. Download the English TinyASR model pack + Silero VAD (~38.6 MB):
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\download_models.ps1
   ```
3. Double-click **`tinyvoice.exe`**!
   * **Hold `Right Alt`** → speak → **release** (press **`Esc`** while speaking to cancel).
   * **Click the green mic icon** in your system tray to open the Settings GUI.

### Option B: Build from Source
Requires Rust (`stable`) on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`).

```powershell
git clone https://github.com/<your-username>/TinyVoice.git
cd TinyVoice
powershell -ExecutionPolicy Bypass -File scripts\download_models.ps1
cargo test --release
cargo build --release
copy target\release\tinyvoice.exe .
```

> **Building without Visual Studio (`x86_64-pc-windows-gnu`):** Install the `stable-x86_64-pc-windows-gnu` toolchain and ensure GNU `as.exe` and `dlltool.exe` (e.g., from `w64devkit`) are on your `PATH` for `raw-dylib` imports — no Visual Studio installation required.

---

## CLI Flags

| Command | Behavior |
| :--- | :--- |
| `tinyvoice.exe` | Starts the background system-tray app (single-instance guarded) |
| `tinyvoice.exe --settings` | Opens the standalone Settings GUI directly |
| `tinyvoice.exe --bench` | Measures local TinyASR cold-load time and working-set RAM usage |

---

## Configuration & Privacy

* **100% offline:** Audio never leaves your PC; zero telemetry or cloud API calls.
* **Privacy-first logging:** Transcripts stay in session RAM only by default (`log_transcripts_to_disk: false`), and `tinyvoice.log` automatically rotates at 512 KB.
* **Hot-reloaded JSON configs:** On first launch, public templates in `config/*.example.json` are copied to `config/settings.json`, `config/commands.json`, and `config/custom_words.json` (all gitignored so your personal words and shortcuts stay private). Edits made in the GUI or directly in JSON apply automatically without restarting TinyVoice.

---

## Credits & License

* Speech recognition powered in-process by Telegram's **[TinyASR](https://github.com/dkaraush/tinyasr)** ([Hugging Face Models](https://huggingface.co/TelegramMessenger/TinyASR), Apache-2.0) and **Silero VAD**.
* TinyVoice is released under the **MIT License** — see [`LICENSE`](LICENSE).
