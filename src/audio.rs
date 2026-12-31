//! Native Windows microphone capture via cpal with device selection, live RMS meter, and 16 kHz resampling.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub const TARGET_RATE: u32 = 16_000;

pub fn list_input_devices() -> Vec<(String, String)> {
    let mut out = vec![("System Default".to_string(), String::new())];
    let mut seen = HashSet::new();
    let host = cpal::default_host();
    if let Ok(devices) = host.input_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                let trimmed = name.trim().to_string();
                if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                    out.push((trimmed.clone(), trimmed));
                }
            }
        }
    }
    out
}

pub fn resolve_input_device(device_name: &str) -> Result<Device, String> {
    let host = cpal::default_host();
    let target = device_name.trim().to_lowercase();
    if !target.is_empty() {
        if let Ok(devices) = host.input_devices() {
            let mut partial = None;
            for dev in devices {
                if let Ok(name) = dev.name() {
                    let low = name.trim().to_lowercase();
                    if low == target {
                        return Ok(dev);
                    }
                    if partial.is_none() && low.contains(&target) {
                        partial = Some(dev);
                    }
                }
            }
            if let Some(d) = partial {
                return Ok(d);
            }
        }
    }
    host.default_input_device()
        .ok_or_else(|| "No Windows input microphone found".to_string())
}

use std::sync::mpsc::{self, Sender};
use std::thread;

enum AudioCmd {
    Start {
        device_name: String,
        max_seconds: f64,
        reply: Sender<Result<(), String>>,
    },
    Stop {
        reply: Sender<(Vec<f32>, f64)>,
    },
    Cancel,
}

/// Thread-safe (`Send + Sync`) microphone recorder that pins `cpal::Stream` on its own dedicated WASAPI thread.
pub struct AudioRecorder {
    tx: Sender<AudioCmd>,
    recording: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
}

impl AudioRecorder {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let recording = Arc::new(AtomicBool::new(false));
        let level_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        let rec_t = Arc::clone(&recording);
        let lvl_t = Arc::clone(&level_bits);

        thread::Builder::new()
            .name("TinyVoiceAudio".into())
            .spawn(move || {
                let mut stream: Option<Stream> = None;
                let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
                let mut capture_rate: u32 = TARGET_RATE;

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        AudioCmd::Start {
                            device_name,
                            max_seconds,
                            reply,
                        } => {
                            if rec_t.load(Ordering::Relaxed) {
                                let _ = reply.send(Ok(()));
                                continue;
                            }
                            let res = (|| -> Result<(), String> {
                                let device = resolve_input_device(&device_name)?;
                                let supported = device
                                    .default_input_config()
                                    .map_err(|e| format!("Mic config error: {e}"))?;
                                let fmt = supported.sample_format();
                                let channels = supported.channels() as usize;
                                let rate = supported.sample_rate().0;
                                let config: StreamConfig = supported.into();
                                let max_samples = ((rate as f64) * max_seconds.max(2.0)) as usize;

                                if let Ok(mut buf) = samples.lock() {
                                    buf.clear();
                                    buf.reserve((rate as usize) * 4);
                                }
                                capture_rate = rate;
                                lvl_t.store(0.0f32.to_bits(), Ordering::Relaxed);
                                rec_t.store(true, Ordering::SeqCst);

                                let s_ref = Arc::clone(&samples);
                                let r_ref = Arc::clone(&rec_t);
                                let l_ref = Arc::clone(&lvl_t);
                                let err_fn = |err| eprintln!("Audio stream error: {err}");

                                let st = match fmt {
                                    SampleFormat::F32 => device.build_input_stream(
                                        &config,
                                        move |data: &[f32], _| {
                                            push_interleaved(data.iter().copied(), channels, &r_ref, &s_ref, &l_ref, max_samples);
                                        },
                                        err_fn,
                                        None,
                                    ),
                                    SampleFormat::I16 => device.build_input_stream(
                                        &config,
                                        move |data: &[i16], _| {
                                            push_interleaved(
                                                data.iter().map(|&s| s as f32 / 32768.0),
                                                channels,
                                                &r_ref,
                                                &s_ref,
                                                &l_ref,
                                                max_samples,
                                            );
                                        },
                                        err_fn,
                                        None,
                                    ),
                                    SampleFormat::U16 => device.build_input_stream(
                                        &config,
                                        move |data: &[u16], _| {
                                            push_interleaved(
                                                data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0),
                                                channels,
                                                &r_ref,
                                                &s_ref,
                                                &l_ref,
                                                max_samples,
                                            );
                                        },
                                        err_fn,
                                        None,
                                    ),
                                    other => return Err(format!("Unsupported sample format: {other:?}")),
                                }
                                .map_err(|e| format!("Failed to open mic stream: {e}"))?;

                                st.play().map_err(|e| format!("Failed to start mic stream: {e}"))?;
                                stream = Some(st);
                                Ok(())
                            })();
                            if res.is_err() {
                                rec_t.store(false, Ordering::SeqCst);
                                stream = None;
                            }
                            let _ = reply.send(res);
                        }
                        AudioCmd::Cancel => {
                            rec_t.store(false, Ordering::SeqCst);
                            lvl_t.store(0.0f32.to_bits(), Ordering::Relaxed);
                            stream = None;
                            if let Ok(mut buf) = samples.lock() {
                                buf.clear();
                            }
                        }
                        AudioCmd::Stop { reply } => {
                            if !rec_t.load(Ordering::Relaxed) {
                                let _ = reply.send((Vec::new(), 0.0));
                                continue;
                            }
                            rec_t.store(false, Ordering::SeqCst);
                            lvl_t.store(0.0f32.to_bits(), Ordering::Relaxed);
                            stream = None;

                            let raw = match samples.lock() {
                                Ok(mut buf) => std::mem::take(&mut *buf),
                                Err(_) => Vec::new(),
                            };
                            if raw.is_empty() {
                                let _ = reply.send((Vec::new(), 0.0));
                                continue;
                            }
                            let dur = raw.len() as f64 / capture_rate.max(1) as f64;
                            let pcm = if capture_rate != TARGET_RATE && raw.len() > 1 {
                                resample_linear(&raw, capture_rate, TARGET_RATE)
                            } else {
                                raw
                            };
                            let _ = reply.send((pcm, dur));
                        }
                    }
                }
            })
            .ok();

        Self {
            tx,
            recording,
            level_bits,
        }
    }

    pub fn level_handle(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.level_bits)
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    pub fn start(&mut self, device_name: &str, max_seconds: f64) -> Result<(), String> {
        let (rtx, rrx) = mpsc::channel();
        self.tx
            .send(AudioCmd::Start {
                device_name: device_name.to_string(),
                max_seconds,
                reply: rtx,
            })
            .map_err(|_| "Audio worker stopped".to_string())?;
        rrx.recv().map_err(|_| "Audio worker closed".to_string())?
    }

    pub fn cancel(&mut self) {
        let _ = self.tx.send(AudioCmd::Cancel);
    }

    pub fn stop(&mut self) -> (Vec<f32>, f64) {
        let (rtx, rrx) = mpsc::channel();
        if self.tx.send(AudioCmd::Stop { reply: rtx }).is_err() {
            return (Vec::new(), 0.0);
        }
        rrx.recv().unwrap_or_else(|_| (Vec::new(), 0.0))
    }
}

/// Lightweight live microphone test monitor (used by Settings GUI `Test` button).
pub struct MicTestMonitor {
    stream: Option<Stream>,
    active: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
}

impl MicTestMonitor {
    pub fn new() -> Self {
        Self {
            stream: None,
            active: Arc::new(AtomicBool::new(false)),
            level_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
        }
    }

    pub fn is_running(&self) -> bool {
        self.stream.is_some()
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    pub fn start(&mut self, device_name: &str) -> Result<(), String> {
        self.stop();
        let device = resolve_input_device(device_name)?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Mic config error: {e}"))?;
        let fmt = supported.sample_format();
        let channels = supported.channels() as usize;
        let config: StreamConfig = supported.into();

        self.level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
        self.active.store(true, Ordering::SeqCst);
        let act = Arc::clone(&self.active);
        let lvl = Arc::clone(&self.level_bits);
        let err_fn = |_| {};

        let stream = match fmt {
            SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _| update_meter_only(data.iter().copied(), channels, &act, &lvl),
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    update_meter_only(data.iter().map(|&s| s as f32 / 32768.0), channels, &act, &lvl)
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    update_meter_only(
                        data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0),
                        channels,
                        &act,
                        &lvl,
                    )
                },
                err_fn,
                None,
            ),
            other => return Err(format!("Unsupported format: {other:?}")),
        }
        .map_err(|e| format!("Cannot open mic: {e}"))?;

        stream.play().map_err(|e| format!("Cannot start mic: {e}"))?;
        self.stream = Some(stream);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.active.store(false, Ordering::SeqCst);
        self.stream = None;
        self.level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
}

fn push_interleaved<I: Iterator<Item = f32>>(
    mut iter: I,
    channels: usize,
    rec: &AtomicBool,
    samples: &Mutex<Vec<f32>>,
    level_bits: &AtomicU32,
    max_samples: usize,
) {
    if !rec.load(Ordering::Relaxed) {
        return;
    }
    let ch = channels.max(1);
    let mut mono_chunk = Vec::new();
    let mut sq_sum = 0.0f64;
    loop {
        let mut acc = 0.0f32;
        let mut count = 0usize;
        for _ in 0..ch {
            if let Some(s) = iter.next() {
                acc += s;
                count += 1;
            } else {
                break;
            }
        }
        if count == 0 {
            break;
        }
        let m = acc / count as f32;
        sq_sum += (m as f64) * (m as f64);
        mono_chunk.push(m);
    }

    if !mono_chunk.is_empty() {
        let rms = (sq_sum / mono_chunk.len() as f64).sqrt() as f32;
        let norm = (rms * 10.0).min(1.0);
        let prev = f32::from_bits(level_bits.load(Ordering::Relaxed));
        let smoothed = 0.55 * prev + 0.45 * norm;
        level_bits.store(smoothed.to_bits(), Ordering::Relaxed);

        if let Ok(mut buf) = samples.lock() {
            if buf.len() < max_samples {
                let remain = max_samples - buf.len();
                buf.extend_from_slice(&mono_chunk[..mono_chunk.len().min(remain)]);
            }
        }
    }
}

fn update_meter_only<I: Iterator<Item = f32>>(
    iter: I,
    _channels: usize,
    active: &AtomicBool,
    level_bits: &AtomicU32,
) {
    if !active.load(Ordering::Relaxed) {
        return;
    }
    let mut sq_sum = 0.0f64;
    let mut n = 0usize;
    for s in iter {
        sq_sum += (s as f64) * (s as f64);
        n += 1;
    }
    if n > 0 {
        let rms = (sq_sum / n as f64).sqrt() as f32;
        let norm = (rms * 10.0).min(1.0);
        let prev = f32::from_bits(level_bits.load(Ordering::Relaxed));
        let smoothed = 0.50 * prev + 0.50 * norm;
        level_bits.store(smoothed.to_bits(), Ordering::Relaxed);
    }
}

fn resample_linear(pcm: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    let dst_len = (((pcm.len() as f64) * (dst_rate as f64 / src_rate as f64)).round() as usize).max(1);
    let mut out = Vec::with_capacity(dst_len);
    let last_idx = (pcm.len() - 1) as f64;
    let scale = pcm.len() as f64 / dst_len as f64;
    for i in 0..dst_len {
        let pos = (i as f64 * scale).min(last_idx);
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = pcm[idx];
        let b = pcm[(idx + 1).min(pcm.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}
