//! Official TinyASR language pack catalog (38 packs covering 75 languages & scripts)
//! plus zero-dependency native WinHTTP HTTPS downloader with live progress and streaming gzip decompression.

use flate2::read::GzDecoder;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_STATUS_CODE,
};

pub const HF_HOST: &str = "huggingface.co";
pub const HF_MODELS_PREFIX: &str = "/TelegramMessenger/TinyASR/resolve/main/models";

#[derive(Clone, Copy)]
pub struct PackInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: f32,
    pub langs: &'static [(&'static str, &'static str)],
}

impl PackInfo {
    pub fn rel_model_path(&self) -> String {
        format!("models/{}.tzf", self.id)
    }

    pub fn is_installed(&self, root_dir: &Path) -> bool {
        let p = root_dir.join("models").join(format!("{}.tzf", self.id));
        fs::metadata(p).map(|m| m.len() > 1_000_000).unwrap_or(false)
    }

    pub fn default_lang(&self) -> &'static str {
        self.langs.first().map(|(c, _)| *c).unwrap_or("en")
    }

    pub fn supports_lang(&self, code: &str) -> bool {
        let base = code.trim().split(['-', '_']).next().unwrap_or("").to_lowercase();
        self.langs.iter().any(|(c, _)| {
            c.eq_ignore_ascii_case(code.trim())
                || c.split(['-', '_']).next().unwrap_or("").eq_ignore_ascii_case(&base)
        })
    }
}

/// All 38 official quantized INT4 TinyASR language packs hosted on Hugging Face (`TelegramMessenger/TinyASR`).
pub const MODEL_PACKS: &[PackInfo] = &[
    PackInfo {
        id: "en-ru-uk",
        label: "English / Russian / Ukrainian",
        size_mb: 31.9,
        langs: &[("en", "English"), ("ru", "Russian"), ("uk", "Ukrainian")],
    },
    PackInfo {
        id: "en-es-it-pt",
        label: "English / Spanish / Italian / Portuguese",
        size_mb: 30.7,
        langs: &[
            ("en", "English"),
            ("es", "Spanish"),
            ("it", "Italian"),
            ("pt", "Portuguese"),
        ],
    },
    PackInfo {
        id: "en-fa",
        label: "English / Persian",
        size_mb: 28.7,
        langs: &[("en", "English"), ("fa", "Persian")],
    },
    PackInfo {
        id: "en-km",
        label: "English / Khmer",
        size_mb: 28.7,
        langs: &[("en", "English"), ("km", "Khmer")],
    },
    PackInfo {
        id: "hi-mr-ur",
        label: "Hindi / Marathi / Urdu",
        size_mb: 30.4,
        langs: &[("hi", "Hindi"), ("mr", "Marathi"), ("ur", "Urdu")],
    },
    PackInfo {
        id: "ar",
        label: "Arabic",
        size_mb: 29.8,
        langs: &[("ar", "Arabic")],
    },
    PackInfo {
        id: "fr-de",
        label: "French / German",
        size_mb: 30.8,
        langs: &[("fr", "French"), ("de", "German")],
    },
    PackInfo {
        id: "zh",
        label: "Chinese (Simplified & Traditional)",
        size_mb: 35.5,
        langs: &[("zh", "Chinese")],
    },
    PackInfo {
        id: "ja",
        label: "Japanese",
        size_mb: 37.0,
        langs: &[("ja", "Japanese")],
    },
    PackInfo {
        id: "ko",
        label: "Korean",
        size_mb: 36.0,
        langs: &[("ko", "Korean")],
    },
    PackInfo {
        id: "tr-az",
        label: "Turkish / Azerbaijani",
        size_mb: 29.9,
        langs: &[("tr", "Turkish"), ("az", "Azerbaijani")],
    },
    PackInfo {
        id: "id-ms",
        label: "Indonesian / Malay",
        size_mb: 29.9,
        langs: &[("id", "Indonesian"), ("ms", "Malay")],
    },
    PackInfo {
        id: "pl-cs-sk",
        label: "Polish / Czech / Slovak",
        size_mb: 30.3,
        langs: &[("pl", "Polish"), ("cs", "Czech"), ("sk", "Slovak")],
    },
    PackInfo {
        id: "nl-sv-no-da-is-af",
        label: "Dutch / Swedish / Norwegian / Danish / Icelandic / Afrikaans",
        size_mb: 36.5,
        langs: &[
            ("nl", "Dutch"),
            ("sv", "Swedish"),
            ("no", "Norwegian"),
            ("da", "Danish"),
            ("is", "Icelandic"),
            ("af", "Afrikaans"),
        ],
    },
    PackInfo {
        id: "bg-sr-hr-bs-sl-mk",
        label: "Bulgarian / Serbian / Croatian / Bosnian / Slovenian / Macedonian",
        size_mb: 35.1,
        langs: &[
            ("bg", "Bulgarian"),
            ("sr", "Serbian"),
            ("hr", "Croatian"),
            ("bs", "Bosnian"),
            ("sl", "Slovenian"),
            ("mk", "Macedonian"),
        ],
    },
    PackInfo {
        id: "gu-bn-pa-si-or-as",
        label: "Gujarati / Bengali / Punjabi / Sinhala / Odia / Assamese",
        size_mb: 36.5,
        langs: &[
            ("gu", "Gujarati"),
            ("bn", "Bengali"),
            ("pa", "Punjabi"),
            ("si", "Sinhala"),
            ("or", "Odia"),
            ("as", "Assamese"),
        ],
    },
    PackInfo {
        id: "ta-te-kn-ml",
        label: "Tamil / Telugu / Kannada / Malayalam",
        size_mb: 37.0,
        langs: &[
            ("ta", "Tamil"),
            ("te", "Telugu"),
            ("kn", "Kannada"),
            ("ml", "Malayalam"),
        ],
    },
    PackInfo {
        id: "vi",
        label: "Vietnamese",
        size_mb: 35.1,
        langs: &[("vi", "Vietnamese")],
    },
    PackInfo {
        id: "th-lo",
        label: "Thai / Lao",
        size_mb: 35.1,
        langs: &[("th", "Thai"), ("lo", "Lao")],
    },
    PackInfo {
        id: "yue",
        label: "Cantonese",
        size_mb: 37.9,
        langs: &[("yue", "Cantonese")],
    },
    PackInfo {
        id: "bn",
        label: "Bengali",
        size_mb: 34.2,
        langs: &[("bn", "Bengali")],
    },
    PackInfo {
        id: "el",
        label: "Greek",
        size_mb: 34.2,
        langs: &[("el", "Greek")],
    },
    PackInfo {
        id: "fa",
        label: "Persian",
        size_mb: 34.2,
        langs: &[("fa", "Persian")],
    },
    PackInfo {
        id: "he",
        label: "Hebrew",
        size_mb: 36.0,
        langs: &[("he", "Hebrew")],
    },
    PackInfo {
        id: "hu-fi-et",
        label: "Hungarian / Finnish / Estonian",
        size_mb: 36.0,
        langs: &[("hu", "Hungarian"), ("fi", "Finnish"), ("et", "Estonian")],
    },
    PackInfo {
        id: "ro-sq",
        label: "Romanian / Albanian",
        size_mb: 35.1,
        langs: &[("ro", "Romanian"), ("sq", "Albanian")],
    },
    PackInfo {
        id: "uz",
        label: "Uzbek",
        size_mb: 32.6,
        langs: &[("uz", "Uzbek")],
    },
    PackInfo {
        id: "kk-ky",
        label: "Kazakh / Kyrgyz",
        size_mb: 36.0,
        langs: &[("kk", "Kazakh"), ("ky", "Kyrgyz")],
    },
    PackInfo {
        id: "ka-hy",
        label: "Georgian / Armenian",
        size_mb: 35.1,
        langs: &[("ka", "Georgian"), ("hy", "Armenian")],
    },
    PackInfo {
        id: "lt-lv",
        label: "Lithuanian / Latvian",
        size_mb: 35.1,
        langs: &[("lt", "Lithuanian"), ("lv", "Latvian")],
    },
    PackInfo {
        id: "ku",
        label: "Kurdish",
        size_mb: 35.1,
        langs: &[("ku", "Kurdish")],
    },
    PackInfo {
        id: "tt-ba",
        label: "Tatar / Bashkir",
        size_mb: 36.0,
        langs: &[("tt", "Tatar"), ("ba", "Bashkir")],
    },
    PackInfo {
        id: "am",
        label: "Amharic",
        size_mb: 35.0,
        langs: &[("am", "Amharic")],
    },
    PackInfo {
        id: "be",
        label: "Belarusian",
        size_mb: 35.1,
        langs: &[("be", "Belarusian")],
    },
    PackInfo {
        id: "mn",
        label: "Mongolian",
        size_mb: 35.0,
        langs: &[("mn", "Mongolian")],
    },
    PackInfo {
        id: "my",
        label: "Burmese",
        size_mb: 34.2,
        langs: &[("my", "Burmese")],
    },
    PackInfo {
        id: "tg",
        label: "Tajik",
        size_mb: 35.0,
        langs: &[("tg", "Tajik")],
    },
    PackInfo {
        id: "tk",
        label: "Turkmen",
        size_mb: 35.1,
        langs: &[("tk", "Turkmen")],
    },
];

pub fn find_pack_by_id(id: &str) -> Option<&'static PackInfo> {
    MODEL_PACKS.iter().find(|p| p.id.eq_ignore_ascii_case(id))
}

/// Match a configured `model_path` (e.g. `models/en-ru-uk.tzf`) to its official pack entry, if any.
pub fn find_pack_for_model_path(model_path: &str) -> Option<&'static PackInfo> {
    let stem = Path::new(model_path)
        .file_stem()
        .and_then(|s| s.to_str())?;
    find_pack_by_id(stem)
}

#[derive(Clone, Debug)]
pub enum DownloadPhase {
    Idle,
    Downloading {
        #[allow(dead_code)]
        pack_id: String,
        stage: String,
        downloaded: u64,
        total: u64,
    },
    Completed {
        pack_id: String,
    },
    Failed {
        pack_id: String,
        error: String,
    },
}

pub struct ModelDownloader {
    state: Arc<Mutex<DownloadPhase>>,
    cancel: Arc<AtomicBool>,
}

impl ModelDownloader {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(DownloadPhase::Idle)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn snapshot(&self) -> DownloadPhase {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(DownloadPhase::Idle)
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.snapshot(), DownloadPhase::Downloading { .. })
    }

    pub fn reset_idle(&self) {
        if let Ok(mut g) = self.state.lock() {
            *g = DownloadPhase::Idle;
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Download `<pack_id>.tzf.gz` (and `silero_vad.onnx.gz` if missing) in a background thread,
    /// streaming progress updates and atomically decompressing into `models/`.
    pub fn start_download(&self, root_dir: PathBuf, pack_id: String) {
        if self.is_busy() {
            return;
        }
        self.cancel.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.state.lock() {
            *g = DownloadPhase::Downloading {
                pack_id: pack_id.clone(),
                stage: "Connecting to Hugging Face...".into(),
                downloaded: 0,
                total: 0,
            };
        }

        let state = Arc::clone(&self.state);
        let cancel = Arc::clone(&self.cancel);
        thread::spawn(move || {
            let res = download_pack_sync(&root_dir, &pack_id, &state, &cancel);
            if let Ok(mut g) = state.lock() {
                match res {
                    Ok(()) => *g = DownloadPhase::Completed { pack_id },
                    Err(err) => {
                        if cancel.load(Ordering::SeqCst) {
                            *g = DownloadPhase::Idle;
                        } else {
                            *g = DownloadPhase::Failed { pack_id, error: err };
                        }
                    }
                }
            }
        });
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn download_pack_sync(
    root_dir: &Path,
    pack_id: &str,
    state: &Arc<Mutex<DownloadPhase>>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    let models_dir = root_dir.join("models");
    fs::create_dir_all(&models_dir).map_err(|e| format!("Cannot create models folder: {e}"))?;

    // 1. Ensure silero_vad.onnx exists first
    let vad_out = models_dir.join("silero_vad.onnx");
    if !vad_out.exists() {
        download_and_gunzip(
            &format!("{HF_MODELS_PREFIX}/silero_vad.onnx.gz"),
            &vad_out,
            pack_id,
            "Downloading Silero VAD",
            state,
            cancel,
        )?;
    }

    // 2. Download & decompress the selected TinyASR pack
    let pack_out = models_dir.join(format!("{pack_id}.tzf"));
    download_and_gunzip(
        &format!("{HF_MODELS_PREFIX}/{pack_id}.tzf.gz"),
        &pack_out,
        pack_id,
        &format!("Downloading {pack_id}"),
        state,
        cancel,
    )?;

    Ok(())
}

pub(crate) fn download_and_gunzip(
    url_path: &str,
    dest_path: &Path,
    pack_id: &str,
    stage_label: &str,
    state: &Arc<Mutex<DownloadPhase>>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    let gz_tmp = dest_path.with_extension("gz.tmp");
    let out_tmp = dest_path.with_extension("out.tmp");
    let _ = fs::remove_file(&gz_tmp);
    let _ = fs::remove_file(&out_tmp);

    // Step A: Stream HTTPS response directly to gz_tmp using native WinHTTP
    let dl_res = winhttp_download_file(
        HF_HOST,
        url_path,
        &gz_tmp,
        pack_id,
        stage_label,
        state,
        cancel,
    );
    if let Err(e) = dl_res {
        let _ = fs::remove_file(&gz_tmp);
        return Err(e);
    }

    if cancel.load(Ordering::SeqCst) {
        let _ = fs::remove_file(&gz_tmp);
        return Err("Cancelled".into());
    }

    // Step B: Stream-decompress gzip -> out_tmp
    if let Ok(mut g) = state.lock() {
        *g = DownloadPhase::Downloading {
            pack_id: pack_id.to_string(),
            stage: "Decompressing model...".into(),
            downloaded: 1,
            total: 1,
        };
    }

    let gunzip_res = (|| -> Result<(), String> {
        let gz_file = File::open(&gz_tmp).map_err(|e| format!("Open temp gzip failed: {e}"))?;
        let mut decoder = GzDecoder::new(gz_file);
        let mut out_file =
            File::create(&out_tmp).map_err(|e| format!("Create output file failed: {e}"))?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            let n = decoder
                .read(&mut buf)
                .map_err(|e| format!("Gzip decompress failed: {e}"))?;
            if n == 0 {
                break;
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|e| format!("Write model failed: {e}"))?;
        }
        out_file
            .flush()
            .map_err(|e| format!("Flush model failed: {e}"))?;
        Ok(())
    })();

    let _ = fs::remove_file(&gz_tmp);
    if let Err(e) = gunzip_res {
        let _ = fs::remove_file(&out_tmp);
        return Err(e);
    }

    // Step C: Atomically replace destination model
    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    fs::rename(&out_tmp, dest_path).map_err(|e| format!("Finalize model file failed: {e}"))?;
    Ok(())
}

fn winhttp_download_file(
    host: &str,
    path: &str,
    out_file: &Path,
    pack_id: &str,
    stage_label: &str,
    state: &Arc<Mutex<DownloadPhase>>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    unsafe {
        let ua = to_wide("TinySpeak/1.0");
        let h_session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed".into());
        }

        let host_w = to_wide(host);
        let h_connect = WinHttpConnect(h_session, host_w.as_ptr(), 443, 0);
        if h_connect.is_null() {
            WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect failed".into());
        }

        let method_w = to_wide("GET");
        let path_w = to_wide(path);
        let h_request = WinHttpOpenRequest(
            h_connect,
            method_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_request.is_null() {
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest failed".into());
        }

        // Always follow HTTPS CDN redirects (Hugging Face 302 -> Xet/LFS CDN)
        let redir_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        WinHttpSetOption(
            h_request,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&redir_policy as *const u32) as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let sent = WinHttpSendRequest(
            h_request,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
        if sent == 0 {
            WinHttpCloseHandle(h_request);
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err("Network error: could not reach Hugging Face".into());
        }

        if WinHttpReceiveResponse(h_request, std::ptr::null_mut()) == 0 {
            WinHttpCloseHandle(h_request);
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err("No response from Hugging Face".into());
        }

        // Check HTTP status code (expect 200)
        let status_str = query_header_string(h_request, WINHTTP_QUERY_STATUS_CODE).unwrap_or_default();
        let status_code: u32 = status_str.trim().parse().unwrap_or(0);
        if status_code != 200 {
            WinHttpCloseHandle(h_request);
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err(format!("Hugging Face returned HTTP {status_code}"));
        }

        let total_bytes: u64 = query_header_string(h_request, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);

        let mut file = match File::create(out_file) {
            Ok(f) => f,
            Err(e) => {
                WinHttpCloseHandle(h_request);
                WinHttpCloseHandle(h_connect);
                WinHttpCloseHandle(h_session);
                return Err(format!("Cannot create temp file: {e}"));
            }
        };

        let mut downloaded: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        let mut err_out: Option<String> = None;

        loop {
            if cancel.load(Ordering::SeqCst) {
                err_out = Some("Cancelled".into());
                break;
            }
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(h_request, &mut avail) == 0 {
                err_out = Some("Connection dropped during download".into());
                break;
            }
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(buf.len()) as u32;
            let mut read_bytes: u32 = 0;
            if WinHttpReadData(
                h_request,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                to_read,
                &mut read_bytes,
            ) == 0
            {
                err_out = Some("Error reading download stream".into());
                break;
            }
            if read_bytes == 0 {
                break;
            }
            if let Err(e) = file.write_all(&buf[..read_bytes as usize]) {
                err_out = Some(format!("Disk write error: {e}"));
                break;
            }
            downloaded += read_bytes as u64;
            if let Ok(mut g) = state.lock() {
                *g = DownloadPhase::Downloading {
                    pack_id: pack_id.to_string(),
                    stage: stage_label.to_string(),
                    downloaded,
                    total: total_bytes,
                };
            }
        }

        let _ = file.flush();
        WinHttpCloseHandle(h_request);
        WinHttpCloseHandle(h_connect);
        WinHttpCloseHandle(h_session);

        if let Some(e) = err_out {
            Err(e)
        } else if downloaded < 10_000 {
            Err("Downloaded file was unexpectedly small".into())
        } else {
            Ok(())
        }
    }
}

unsafe fn query_header_string(h_request: *mut core::ffi::c_void, query_flag: u32) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut len_bytes = (buf.len() * 2) as u32;
    let ok = WinHttpQueryHeaders(
        h_request,
        query_flag,
        std::ptr::null(),
        buf.as_mut_ptr() as *mut core::ffi::c_void,
        &mut len_bytes,
        std::ptr::null_mut(),
    );
    if ok == 0 {
        return None;
    }
    let chars = (len_bytes as usize) / 2;
    Some(String::from_utf16_lossy(&buf[..chars.min(buf.len())]))
}

/// Remove a downloaded pack file cleanly (caller ensures it is not the active model).
#[allow(dead_code)]
pub fn delete_pack_file(root_dir: &Path, pack_id: &str) -> Result<(), String> {
    let p = root_dir.join("models").join(format!("{pack_id}.tzf"));
    if p.exists() {
        fs::remove_file(&p).map_err(|e| format!("Could not delete pack: {e}"))?;
    }
    Ok(())
}
