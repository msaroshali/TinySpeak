<p align="center">
  <img src="docs/assets/banner.png" alt="TinySpeak — 100% Offline Windows Voice Commands & Dictation Powered by Telegram TinyASR" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/msaroshali/TinySpeak/releases/latest"><img src="https://img.shields.io/github/v/release/msaroshali/TinySpeak?style=flat-square&color=16a34a&label=Download" alt="Latest Release" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-Pure%20Rust-18181b?style=flat-square&logo=rust&logoColor=white" alt="Pure Rust" /></a>
  <a href="#quick-start-windows-10--11"><img src="https://img.shields.io/badge/Windows-10%20%2F%2011-18181b?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" /></a>
  <a href="#measured-benchmarks-intel-core-i7-4770--4c8t--cpu-only"><img src="https://img.shields.io/badge/Single%20Binary-6.68%20MB-18181b?style=flat-square" alt="6.68 MB Single Binary" /></a>
  <a href="https://github.com/dkaraush/tinyasr"><img src="https://img.shields.io/badge/Engine-TinyASR%20%2B%20Silero%20VAD-16a34a?style=flat-square" alt="TinyASR + Silero VAD" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-18181b?style=flat-square" alt="MIT License" /></a>
</p>

<p align="center">
  <b>A working, 100% offline Windows desktop implementation of Telegram's <a href="https://github.com/dkaraush/tinyasr">TinyASR</a></b> — written in pure Rust for instant voice commands, smart URL/path formatting, and system-wide push-to-talk dictation.
</p>

<p align="center">
  <img src="docs/assets/demo.gif" alt="TinySpeak Live Demo — Real-Time Offline Voice Commands, Google Search, Custom YouTube Actions, Dictation & 38 TinyASR Language Packs" width="900" />
</p>

* **Single `6.68 MB` standalone `.exe` (`tinyspeak.exe`)** — zero Python, zero external `.dll`s, zero Node/WebView2, zero GPU required.
* **In-process TinyASR + Silero VAD:** links Telegram's quantized INT4 Zipformer engine directly into Rust (`vendor/tinyasr`) — **~247 ms** cold load, **50–130 ms** CPU transcription latency (14×–44× real-time on a 4th-gen Intel Core i7-4770).
* **Ultra-low footprint:** **~60–66 MB RAM** with TinyASR + Silero VAD active (**~10–15 MB** after idle auto-unload), and **0 MB GUI RAM while closed** (pure Win32 tray loop spawns the `egui` Settings window lazily via `tinyspeak.exe --settings`).
* **38 official TinyASR language packs (75 languages)** downloadable in 1 click directly inside Settings over native Windows WinHTTP, with live progress and instant hot-reload.

---

## Feature Tour & Screenshots

### Settings & In-App Speech Pack Manager (38 Packs · 75 Languages)
Switch between all 38 official TinyASR INT4 packs (`en-ru-uk`, `en-es-it-pt`, `hi-mr-ur`, `ar`, `fr-de`, `zh`, `ja`, `ko`, and 30 more — ~29–38 MB each) directly from **Settings → Speech Pack**. Downloads stream over native WinHTTP with a live progress bar, decompress in pure Rust (`flate2`), auto-fetch `silero_vad.onnx` on first run, filter the **Language** selector to the pack's exact languages, and hot-reload the background tray engine automatically. Every setting auto-saves immediately.

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/settings-dark.png" alt="TinySpeak Settings — OLED Monochrome Dark Mode" />
      <p align="center"><sub><b>Settings (OLED Monochrome Dark)</b> — Custom Hotkey Recorder (keys, combos, Mouse4/Mouse5), Mic picker + live Test bar, behavior toggles & instant auto-save.</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/speech-packs-dark.png" alt="TinySpeak 38 Official TinyASR Speech Packs Dropdown" />
      <p align="center"><sub><b>38 Official TinyASR Language Packs</b> — 1-click offline pack manager covering 75 languages directly from Hugging Face (<code>TelegramMessenger/TinyASR</code>).</sub></p>
    </td>
  </tr>
</table>

### Native Context Biasing & Instant `< 1 ms` Voice Router
Feed custom names, usernames, and domain terms directly into `tinyasr::Transcription::set_context`, backed by single-pass exact replacements and multi-word phonetic/fuzzy matching. Spoken phrases pass through a deterministic `< 1 ms` router (no LLM latency) supporting websites, natural search phrasings, Windows apps, text snippets, and priority **`{query}` Custom Actions** — while a prose guard ensures full sentences mentioning *"open github"* are typed normally instead of hijacking your browser.

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/custom-words-dark.png" alt="TinySpeak Custom Words & Auto-Replacements" />
      <p align="center"><sub><b>Custom Words &amp; Auto-Replacements</b> — Native TinyASR decoder context biasing slider, fuzzy phonetic matcher, and inline-editable exact replacements.</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/commands-dark.png" alt="TinySpeak Commands, Sites & Custom {query} Actions" />
      <p align="center"><sub><b>Commands, Sites &amp; Custom <code>{query}</code> Actions</b> — Bind exact phrases or wildcard patterns (like <code>play {query}</code> or <code>docs {query}</code>) to any URL or Windows app.</sub></p>
    </td>
  </tr>
</table>

### Recent Voice History, 1-Click Fixes & OLED Dark / Light Themes
Inspect exactly what TinyASR heard, how Custom Words corrected it, and which action fired — then click **`Fix as Replacement`** or **`Edit Action / URL`** to refine any phrase in seconds. Switch instantly between **OLED Monochrome Dark**, **Crisp Light**, and **System** themes.

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/recent-log-dark.png" alt="TinySpeak Recent Voice History & 1-Click Fixes" />
      <p align="center"><sub><b>Recent Voice History</b> — Shows smart URL/<code>/slash</code> normalization, natural search routing, prose guard, and 1-click correction shortcuts.</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/settings-light.png" alt="TinySpeak Crisp Light Theme" />
      <p align="center"><sub><b>Crisp Light Mode</b> — Native Windows Segoe UI typography, custom painted vector indicators, and system theme auto-detection.</sub></p>
    </td>
  </tr>
</table>

---

## Core Capabilities

* **Push-to-Talk or Toggle Dictation Everywhere:** Hold `Right Alt` (or record any key, combo like `Ctrl+Space`, or `Mouse4`/`Mouse5`), speak, and release — press **`Esc`** while speaking to cancel. Includes a non-focus-stealing Win32 rounded floating status pill with a live pulsing mic-level dot.
* **Smart URL, `/slash` & Multi-Sentence Formatting:**
  * *"linkedin dot com"* → `linkedin.com` · *"github.com slash yourname"* → `github.com/yourname` · *"slash settings"* → `/settings`
  * Smart spacing automatically inserts a single space between continuous sentences dictated into the same window (never on URLs, `/paths`, or after switching windows).
* **Natural Voice Commands (`< 1 ms`, Zero LLM):**
  * Sites (*"open github"*), natural searches (*"search youtube for rain sounds"*, *"search rain sounds on youtube"*, *"find python on github"*), Windows apps (*"open notepad"*), text snippets (*"my email"*), and custom `{query}` overrides (*"play lofi"*).
* **Modern Native Settings UI (`eframe`/`egui`):**
  * **OLED Monochrome Dark**, **Light**, and **System** modes, live search & sortable full-width tables, inline click-to-edit cells, `Ctrl+Z`/`Y`/`X`/`C`/`V`/`A` + right-click context menus, live 6-second microphone test meter, **Launch on Windows Startup**, instant auto-save, and confirmed **Clear Logs**.

---

## Voice Examples

| You Say | TinySpeak Does |
| :--- | :--- |
| *"open github"* / *"go to instagram"* | Opens the site in a new browser tab |
| *"search youtube for rust"* | Opens YouTube search for `rust` |
| *"search rain sounds on youtube"* | Opens YouTube search for `rain sounds` |
| *"find zipformer on github"* | Opens GitHub search for `Zipformer` |
| *"play lofi"* *(Custom `{query}` Action)* | Opens YouTube search for `lofi` |
| *"linkedin dot com"* | Types `linkedin.com` |
| *"github.com slash yourname"* | Types `github.com/yourname` |
| *"slash settings"* | Types `/settings` |
| *"open notepad"* | Launches `notepad.exe` |
| *"I want to open github later."* | Types the full sentence normally *(prose guard)* |

---

## Measured Benchmarks (Intel Core i7-4770 · 4C/8T · CPU Only)

| Metric | Python + DLL (v1 Prototype) | Pure Rust (Current) |
| :--- | :---: | :---: |
| Distributable App Size (excl. models) | ~92 MB (`.venv` + code + DLL) | **6.68 MB single `tinyspeak.exe`** |
| Model + VAD (`en-ru-uk.tzf` + `silero_vad.onnx`) | 38.6 MB | **38.6 MB** |
| Active Tray RAM (TinyASR loaded) | 76.9 MB | **~60–66 MB** *(~10–15 MB idle unloaded)* |
| Model Cold Load Time | ~276 ms | **247 ms** |
| Transcription Speed (1.8s–2.9s phrases) | 51–136 ms | **50–130 ms** *(14×–44× real-time)* |
| Runtime Dependencies | Python 3 + pip packages | **None (100% standalone `.exe`)** |

---

## Architecture

```text
tinyspeak.exe (Tray Mode — Pure Win32 Loop, 0 GPU/GUI Overhead)
  ├── WH_KEYBOARD_LL / WH_MOUSE_LL global hotkey hooks (+ Esc cancel)
  ├── cpal dedicated WASAPI audio thread (device picker + live RMS meter)
  ├── tinyasr crate linked in-process (INT4 Zipformer + Silero VAD + native context biasing)
  ├── CustomWordProcessor (single-pass replacements + multi-word phonetic/fuzzy match)
  ├── CommandRouter (<1 ms: Custom Actions → Natural Search → Sites/Apps → Smart URL/Slash → Prose)
  ├── Win32 SendInput / Clipboard paste (+ smart leading space) & ShellExecuteW
  └── Win32 Rounded Layered Pill Overlay (live pulsing mic dot, WS_EX_NOACTIVATE)

tinyspeak.exe --settings (Spawned on Tray Click, Exits Cleanly on Close)
  └── eframe / egui Native Settings GUI (OLED Monochrome Dark / Light / System · WinHTTP Pack Downloader · Auto-Save)
```

---

## Quick Start (Windows 10 / 11)

### Option A: Download Prebuilt Release (Fastest — No Build Required)
1. Download **`TinySpeak-v1.0.0-windows-x64.zip`** (or standalone **`tinyspeak.exe`**) from **[GitHub Releases](https://github.com/msaroshali/TinySpeak/releases/latest)** and extract it into any folder (e.g., `TinySpeak\`).
2. Double-click **`tinyspeak.exe`**. On first launch, TinySpeak automatically creates starter `config/` files and opens **Settings** directly to the **Speech Pack** picker — click **Download** (~32 MB) to install your preferred TinyASR language pack in one click.
3. **Hold `Right Alt`** → speak → **release** (press **`Esc`** while speaking to cancel). Click the green mic icon in the system tray anytime to open Settings.

> **Windows SmartScreen note:** Because `tinyspeak.exe` is an unsigned open-source binary, Windows Defender SmartScreen may ask for confirmation on first run — click **More info → Run anyway**, or verify the file against `SHA256SUMS.txt` attached to the release.

### Option B: Build from Source
Requires Rust (`stable`) on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`).

```powershell
git clone https://github.com/msaroshali/TinySpeak.git
cd TinySpeak
powershell -ExecutionPolicy Bypass -File scripts\download_models.ps1
cargo test --release
cargo build --release
copy target\release\tinyspeak.exe .
.\tinyspeak.exe
```

> **Building without Visual Studio (`x86_64-pc-windows-gnu`):** Install the `stable-x86_64-pc-windows-gnu` toolchain and ensure GNU `as.exe` and `dlltool.exe` (e.g., from `w64devkit`) are on your `PATH` for `raw-dylib` imports — no Visual Studio installation required.

---

## CLI Flags

| Command | Behavior |
| :--- | :--- |
| `tinyspeak.exe` | Starts the background system-tray app (single-instance guarded) |
| `tinyspeak.exe --settings` | Opens the standalone Settings GUI directly |
| `tinyspeak.exe --bench` | Measures local TinyASR cold-load time and working-set RAM usage |

---

## Configuration & Privacy

* **100% offline speech & commands:** Audio never leaves your PC; zero telemetry or cloud API calls (network is only used when you explicitly download a TinyASR pack from Hugging Face).
* **Privacy-first logging:** Transcripts stay in session RAM only by default (`log_transcripts_to_disk: false`), and `tinyspeak.log` automatically rotates at 512 KB.
* **Hot-reloaded JSON configs:** On first launch, templates in `config/*.example.json` (also embedded inside `tinyspeak.exe`) are copied to `config/settings.json`, `config/commands.json`, and `config/custom_words.json` (all gitignored so personal words and shortcuts stay private). Edits made in the GUI or JSON apply live within 2 seconds without restarting.

---

## Credits & License

* Speech recognition powered in-process by Telegram's **[TinyASR](https://github.com/dkaraush/tinyasr)** ([Hugging Face Models](https://huggingface.co/TelegramMessenger/TinyASR), Apache-2.0) and **Silero VAD**.
* TinySpeak is released under the **MIT License** — see [`LICENSE`](LICENSE).
