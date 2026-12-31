//! Native in-process Telegram TinyASR wrapper (zero FFI, zero external DLL).

use crate::custom_words::ContextBias;
use std::path::PathBuf;
use tinyasr::{Models, Transcription};

pub struct TinyAsrEngine {
    pub model_path: PathBuf,
    pub vad_path: PathBuf,
    pub language: String,
    pub threads: usize,
    pub beam: usize,
    models: Option<Models>,
}

impl TinyAsrEngine {
    pub fn new(
        model_path: PathBuf,
        vad_path: PathBuf,
        language: String,
        threads: usize,
        beam: usize,
    ) -> Self {
        Self {
            model_path,
            vad_path,
            language,
            threads: threads.max(1),
            beam: beam.max(1),
            models: None,
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.models.is_some()
    }

    pub fn version() -> u32 {
        tinyasr::version()
    }

    pub fn load(&mut self) -> Result<(), String> {
        if self.models.is_some() {
            return Ok(());
        }
        if !self.model_path.exists() {
            return Err(format!("TinyASR model not found: {}", self.model_path.display()));
        }
        if !self.vad_path.exists() {
            return Err(format!("Silero VAD not found: {}", self.vad_path.display()));
        }
        let mut m = Models::load_file(&self.model_path, &self.vad_path)
            .map_err(|e| format!("TinyASR load failed: {e}"))?;
        m.set_threads(self.threads.max(1));
        self.models = Some(m);
        Ok(())
    }

    pub fn unload(&mut self) {
        self.models = None;
    }

    pub fn set_threads(&mut self, threads: usize) {
        self.threads = threads.max(1);
        if let Some(m) = self.models.as_mut() {
            m.set_threads(self.threads);
        }
    }

    pub fn transcribe(&mut self, pcm_16k_f32: &[f32], ctx: Option<&ContextBias>) -> Result<String, String> {
        if pcm_16k_f32.is_empty() {
            return Ok(String::new());
        }
        if self.models.is_none() {
            self.load()?;
        }
        let models = self.models.as_ref().unwrap();

        // 0.25s leading + 0.35s trailing silence pad so Silero VAD catches soft initial fricatives ("slash...")
        // and flushes the final word cleanly.
        let lead = 4_000usize;
        let tail = 5_600usize;
        let mut padded = Vec::with_capacity(lead + pcm_16k_f32.len() + tail);
        padded.resize(lead, 0.0f32);
        padded.extend(pcm_16k_f32.iter().map(|&s| s.clamp(-1.0, 1.0)));
        padded.resize(lead + pcm_16k_f32.len() + tail, 0.0f32);

        let mut tr = Transcription::new(models, &self.language, self.beam)?;
        if let Some(c) = ctx {
            let mut sources: Vec<(&str, f32)> = Vec::new();
            if !c.title.trim().is_empty() {
                sources.push((c.title.as_str(), 2.0));
            }
            if !c.description.trim().is_empty() {
                sources.push((c.description.as_str(), 1.0));
            }
            if !sources.is_empty() {
                tr.set_context(&sources, c.score);
            }
        }

        tr.push(&padded);
        tr.finish();

        let mut out = String::new();
        for piece in tr {
            for word in piece {
                if word.text.is_empty() {
                    continue;
                }
                if out.is_empty() || word.join || word.text.starts_with('\n') || out.ends_with(['\n', ' ']) {
                    out.push_str(&word.text);
                } else {
                    out.push(' ');
                    out.push_str(&word.text);
                }
            }
        }

        Ok(out.trim().to_string())
    }
}
