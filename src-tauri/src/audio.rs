use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, Sample, SampleFormat, Stream, StreamConfig};
use monk_core::{
    analyze_take, build_section_plan, estimate_calibration_latency, estimate_loopback_latency,
    score_live_target, ClickLevel, ClickTimbre, DrumKit, DrumLane, DrumSynth,
    LoopbackCalibrationError, MidiTrackSummary, TakeConfig, TargetHit, TransientDetectorConfig,
    VoiceEngine,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::db::Database;
use crate::logger;

// Embedded lightweight punchy WAV drum kit
const WAV_KICK: &[u8] = include_bytes!("../assets/kit/kick.wav");
const WAV_SNARE: &[u8] = include_bytes!("../assets/kit/snare.wav");
const WAV_SIDESTICK: &[u8] = include_bytes!("../assets/kit/sidestick.wav");
const WAV_HIHAT_CLOSED: &[u8] = include_bytes!("../assets/kit/hihat_closed.wav");
const WAV_HIHAT_OPEN: &[u8] = include_bytes!("../assets/kit/hihat_open.wav");
const WAV_TOM_HIGH: &[u8] = include_bytes!("../assets/kit/tom_high.wav");
const WAV_TOM_MID: &[u8] = include_bytes!("../assets/kit/tom_mid.wav");
const WAV_TOM_FLOOR: &[u8] = include_bytes!("../assets/kit/tom_floor.wav");
const WAV_CRASH: &[u8] = include_bytes!("../assets/kit/crash.wav");
const WAV_RIDE: &[u8] = include_bytes!("../assets/kit/ride.wav");

fn load_builtin_kit(sample_rate: u32) -> Result<DrumKit, String> {
    DrumKit::from_wav_slices(
        sample_rate,
        WAV_KICK,
        WAV_SNARE,
        WAV_SIDESTICK,
        WAV_HIHAT_CLOSED,
        WAV_HIHAT_OPEN,
        WAV_TOM_HIGH,
        WAV_TOM_MID,
        WAV_TOM_FLOOR,
        WAV_CRASH,
        WAV_RIDE,
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEndpointDiag {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: String,
    pub requested_buffer_frames: Option<u32>,
    pub fallback_to_default: bool,
    pub first_chunk_frames: usize,
    pub steady_chunk_frames: usize,
    pub min_chunk_frames: usize,
    pub max_chunk_frames: usize,
    pub steady_buffer_ms: f64,
    pub callbacks_observed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioStreamDiagnostics {
    pub host_name: String,
    pub context: String,
    pub recorded_at: String,
    pub input: StreamEndpointDiag,
    pub output: StreamEndpointDiag,
    pub stream_offset_ms: f64,
    pub applied_latency_ms: f64,
    pub effective_latency_ms: f64,
}

#[derive(Debug, Clone)]
struct StreamSyncState {
    device_name: String,
    sample_rate: u32,
    channels: u16,
    sample_format: String,
    requested_buffer_frames: Option<u32>,
    fallback_to_default: bool,
    callbacks_seen: u32,
    frames_seen: u64,
    first_chunk_frames: usize,
    steady_chunk_frames: usize,
    min_chunk_frames: usize,
    max_chunk_frames: usize,
    origin_instant: Option<cpal::StreamInstant>,
}

impl StreamSyncState {
    fn new(
        device_name: String,
        sample_rate: u32,
        channels: u16,
        sample_format: SampleFormat,
        requested_buffer_frames: Option<u32>,
        fallback_to_default: bool,
    ) -> Self {
        Self {
            device_name,
            sample_rate,
            channels,
            sample_format: format!("{sample_format:?}"),
            requested_buffer_frames,
            fallback_to_default,
            callbacks_seen: 0,
            frames_seen: 0,
            first_chunk_frames: 0,
            steady_chunk_frames: 0,
            min_chunk_frames: usize::MAX,
            max_chunk_frames: 0,
            origin_instant: None,
        }
    }

    fn record_input(&mut self, chunk_frames: usize, ts: cpal::InputStreamTimestamp) {
        if chunk_frames == 0 {
            return;
        }
        let frames_before = self.frames_seen;
        self.callbacks_seen = self.callbacks_seen.saturating_add(1);
        self.frames_seen = self.frames_seen.saturating_add(chunk_frames as u64);
        if self.callbacks_seen == 1 {
            self.first_chunk_frames = chunk_frames;
        }
        self.steady_chunk_frames = chunk_frames;
        self.min_chunk_frames = self.min_chunk_frames.min(chunk_frames);
        self.max_chunk_frames = self.max_chunk_frames.max(chunk_frames);

        if self.callbacks_seen <= 3 && self.sample_rate > 0 {
            let offset_dur =
                Duration::from_secs_f64((frames_before as f64) / (self.sample_rate as f64));
            let lag = signed_duration_ms(ts.capture, ts.callback);
            if let Some(origin) = ts.capture.sub(offset_dur) {
                if lag.map(|m| m.abs() <= 500.0).unwrap_or(false) {
                    self.origin_instant = Some(origin);
                } else if self.origin_instant.is_none() {
                    self.origin_instant = ts.callback.sub(offset_dur);
                }
            }
        }
    }

    fn record_output(&mut self, chunk_frames: usize, ts: cpal::OutputStreamTimestamp) {
        if chunk_frames == 0 {
            return;
        }
        let frames_before = self.frames_seen;
        self.callbacks_seen = self.callbacks_seen.saturating_add(1);
        self.frames_seen = self.frames_seen.saturating_add(chunk_frames as u64);
        if self.callbacks_seen == 1 {
            self.first_chunk_frames = chunk_frames;
        }
        self.steady_chunk_frames = chunk_frames;
        self.min_chunk_frames = self.min_chunk_frames.min(chunk_frames);
        self.max_chunk_frames = self.max_chunk_frames.max(chunk_frames);

        if self.sample_rate > 0 {
            #[cfg(target_os = "windows")]
            {
                // Workaround for cpal 0.15 WASAPI OutputStreamTimestamp.playback bug & prefill phase jump
                if self.callbacks_seen == 1 {
                    self.origin_instant = Some(ts.callback);
                } else if self.callbacks_seen <= 3 {
                    let elapsed = frames_before.saturating_sub(self.first_chunk_frames as u64);
                    let offset_dur =
                        Duration::from_secs_f64((elapsed as f64) / (self.sample_rate as f64));
                    if let Some(origin) = ts.callback.sub(offset_dur) {
                        self.origin_instant = Some(origin);
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                if self.callbacks_seen == 1 {
                    let offset_dur =
                        Duration::from_secs_f64((frames_before as f64) / (self.sample_rate as f64));
                    self.origin_instant = ts.playback.sub(offset_dur).or(Some(ts.callback));
                }
            }
        }
    }

    fn to_diag(&self) -> StreamEndpointDiag {
        let min_f = if self.min_chunk_frames == usize::MAX {
            0
        } else {
            self.min_chunk_frames
        };
        let steady_ms = if self.sample_rate > 0 {
            (self.steady_chunk_frames as f64) * 1000.0 / (self.sample_rate as f64)
        } else {
            0.0
        };
        StreamEndpointDiag {
            device_name: self.device_name.clone(),
            sample_rate: self.sample_rate,
            channels: self.channels,
            sample_format: self.sample_format.clone(),
            requested_buffer_frames: self.requested_buffer_frames,
            fallback_to_default: self.fallback_to_default,
            first_chunk_frames: self.first_chunk_frames,
            steady_chunk_frames: self.steady_chunk_frames,
            min_chunk_frames: min_f,
            max_chunk_frames: self.max_chunk_frames,
            steady_buffer_ms: (steady_ms * 100.0).round() / 100.0,
            callbacks_observed: self.callbacks_seen,
        }
    }
}

fn signed_duration_ms(from: cpal::StreamInstant, to: cpal::StreamInstant) -> Option<f64> {
    if let Some(d) = to.duration_since(&from) {
        Some(d.as_secs_f64() * 1000.0)
    } else if let Some(d) = from.duration_since(&to) {
        Some(-(d.as_secs_f64() * 1000.0))
    } else {
        None
    }
}

fn compute_stream_start_offset_ms(
    in_sync: &Arc<Mutex<Option<StreamSyncState>>>,
    out_sync: &Arc<Mutex<Option<StreamSyncState>>>,
) -> f64 {
    let i_orig = in_sync
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s.origin_instant));
    let o_orig = out_sync
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s.origin_instant));
    if let (Some(i), Some(o)) = (i_orig, o_orig) {
        if let Some(ms) = signed_duration_ms(i, o) {
            if ms.abs() <= 500.0 {
                return ms;
            }
        }
    }
    0.0
}

fn store_diag(
    context: &str,
    in_sync: &Arc<Mutex<Option<StreamSyncState>>>,
    out_sync: &Arc<Mutex<Option<StreamSyncState>>>,
    stream_offset_ms: f64,
    applied_latency_ms: f64,
    effective_latency_ms: f64,
    last_diag: &Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) {
    let Some(i_st) = in_sync.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let Some(o_st) = out_sync.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let diag = AudioStreamDiagnostics {
        host_name: format!("{:?}", cpal::default_host().id()),
        context: context.to_string(),
        recorded_at: chrono::Utc::now().to_rfc3339(),
        input: i_st.to_diag(),
        output: o_st.to_diag(),
        stream_offset_ms: (stream_offset_ms * 100.0).round() / 100.0,
        applied_latency_ms: (applied_latency_ms * 10.0).round() / 10.0,
        effective_latency_ms: (effective_latency_ms * 100.0).round() / 100.0,
    };
    logger::log_info(&format!(
        "audio_diag[{context}] IN='{}' {}Hz steady={} | OUT='{}' {}Hz steady={} | stream_offset={:.2}ms eff_lat={:.2}ms",
        diag.input.device_name,
        diag.input.sample_rate,
        diag.input.steady_chunk_frames,
        diag.output.device_name,
        diag.output.sample_rate,
        diag.output.steady_chunk_frames,
        diag.stream_offset_ms,
        diag.effective_latency_ms
    ));
    if let Ok(mut slot) = last_diag.lock() {
        *slot = Some(diag);
    }
}

pub struct LastTakeAudio {
    pub take_id: Option<i64>,
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub latency_offset_ms: f64,
    pub targets: Vec<TargetHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDeviceInfo {
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDeviceInfo {
    pub name: String,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevicesInfo {
    pub inputs: Vec<InputDeviceInfo>,
    pub outputs: Vec<OutputDeviceInfo>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeProgressPayload {
    pub is_count_in: bool,
    pub bar: u32,
    pub beat_in_bar: u8,
    pub beats_per_bar: u8,
    pub bpm: f64,
    pub loop_iteration: u32,
    pub section_time_ms: f64,
    pub section_duration_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTakeHitPayload {
    pub bar: u32,
    pub primary_lane: DrumLane,
    pub delta_ms: Option<f64>,
    pub is_hit: bool,
    pub is_missed: bool,
    pub rolling_hit_rate: f64,
    pub rolling_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationResult {
    pub latency_ms: f64,
    pub matched_taps: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackCalibrationResult {
    pub latency_ms: f64,
    pub jitter_ms: f64,
    pub matched_pulses: usize,
    pub total_pulses: usize,
    pub snr_db: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunerHitPayload {
    pub beat_num: u32,
    pub delta_ms: Option<f64>,
    pub avg_delta_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sample_count: usize,
    pub applied_latency_ms: f64,
}

pub fn list_audio_devices() -> Result<AudioDevicesInfo, String> {
    let host = cpal::default_host();
    let default_input = host.default_input_device().and_then(|d| d.name().ok());
    let default_output = host.default_output_device().and_then(|d| d.name().ok());

    let mut inputs = Vec::new();
    if let Ok(devs) = host.input_devices() {
        for dev in devs {
            if let (Ok(name), Ok(cfg)) = (dev.name(), dev.default_input_config()) {
                inputs.push(InputDeviceInfo {
                    name,
                    channels: cfg.channels(),
                    sample_rate: cfg.sample_rate().0,
                });
            }
        }
    }

    let mut outputs = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for dev in devs {
            if let (Ok(name), Ok(cfg)) = (dev.name(), dev.default_output_config()) {
                outputs.push(OutputDeviceInfo {
                    name,
                    sample_rate: cfg.sample_rate().0,
                });
            }
        }
    }

    Ok(AudioDevicesInfo {
        inputs,
        outputs,
        default_input,
        default_output,
    })
}

fn find_input_device(name: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();
    if let Some(target) = name.filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok(d);
                }
            }
        }
    }
    host.default_input_device()
        .ok_or_else(|| "Не найдено устройство аудиовхода".to_string())
}

fn find_output_device(name: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();
    if let Some(target) = name.filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok(d);
                }
            }
        }
    }
    host.default_output_device()
        .ok_or_else(|| "Не найдено устройство аудиовыхода".to_string())
}

fn build_input_stream<F>(
    device: &Device,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    mut on_chunk: F,
    sync_state: Option<Arc<Mutex<Option<StreamSyncState>>>>,
) -> Result<(Stream, u32), String>
where
    F: FnMut(Vec<f32>) + Send + 'static,
{
    let supported = device
        .default_input_config()
        .map_err(|e| format!("Ошибка конфигурации входа: {e}"))?;
    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let fmt = supported.sample_format();
    let dev_name = device.name().unwrap_or_else(|_| "Unknown Input".into());
    let ch_idx = channel_index.min(channels.saturating_sub(1));

    let mut cfg: StreamConfig = supported.into();
    let mut fallback = false;
    if let Some(frames) = buffer_size_frames {
        cfg.buffer_size = BufferSize::Fixed(frames);
    }

    let make_stream = |stream_cfg: &StreamConfig,
                       sync: Option<Arc<Mutex<Option<StreamSyncState>>>>,
                       cb: &mut Option<F>|
     -> Result<Stream, cpal::BuildStreamError> {
        let mut on_chunk_local = cb.take().unwrap();
        let err_fn = |err| logger::log_error(&format!("Input stream error: {err}"));
        match fmt {
            SampleFormat::F32 => device.build_input_stream(
                stream_cfg,
                move |data: &[f32], info: &cpal::InputCallbackInfo| {
                    let frames = data.len() / channels.max(1);
                    if let Some(ref s) = sync {
                        if let Ok(mut g) = s.lock() {
                            if let Some(st) = g.as_mut() {
                                st.record_input(frames, info.timestamp());
                            }
                        }
                    }
                    let mut mono = Vec::with_capacity(frames);
                    for chunk in data.chunks_exact(channels) {
                        mono.push(chunk[ch_idx]);
                    }
                    on_chunk_local(mono);
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                stream_cfg,
                move |data: &[i16], info: &cpal::InputCallbackInfo| {
                    let frames = data.len() / channels.max(1);
                    if let Some(ref s) = sync {
                        if let Ok(mut g) = s.lock() {
                            if let Some(st) = g.as_mut() {
                                st.record_input(frames, info.timestamp());
                            }
                        }
                    }
                    let mut mono = Vec::with_capacity(frames);
                    for chunk in data.chunks_exact(channels) {
                        mono.push(chunk[ch_idx].to_sample::<f32>());
                    }
                    on_chunk_local(mono);
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                stream_cfg,
                move |data: &[u16], info: &cpal::InputCallbackInfo| {
                    let frames = data.len() / channels.max(1);
                    if let Some(ref s) = sync {
                        if let Ok(mut g) = s.lock() {
                            if let Some(st) = g.as_mut() {
                                st.record_input(frames, info.timestamp());
                            }
                        }
                    }
                    let mut mono = Vec::with_capacity(frames);
                    for chunk in data.chunks_exact(channels) {
                        mono.push(chunk[ch_idx].to_sample::<f32>());
                    }
                    on_chunk_local(mono);
                },
                err_fn,
                None,
            ),
            _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
        }
    };

    if let Some(ref s) = sync_state {
        if let Ok(mut g) = s.lock() {
            *g = Some(StreamSyncState::new(
                dev_name.clone(),
                sample_rate,
                channels as u16,
                fmt,
                buffer_size_frames,
                false,
            ));
        }
    }

    let mut cb_opt = Some(on_chunk);
    let stream = match make_stream(&cfg, sync_state.clone(), &mut cb_opt) {
        Ok(s) => s,
        Err(_) if buffer_size_frames.is_some() => {
            return Err(format!(
                "Вход '{dev_name}' не поддерживает фиксированный буфер {} сэмплов. Выбери Auto.",
                buffer_size_frames.unwrap()
            ));
        }
        Err(e) => return Err(format!("Не удалось открыть аудиовход: {e}")),
    };
    let _ = &mut fallback;

    Ok((stream, sample_rate))
}

fn build_output_stream<F>(
    device: &Device,
    buffer_size_frames: Option<u32>,
    mut next_sample: F,
    sync_state: Option<Arc<Mutex<Option<StreamSyncState>>>>,
) -> Result<(Stream, u32), String>
where
    F: FnMut() -> f32 + Send + 'static,
{
    let supported = device
        .default_output_config()
        .map_err(|e| format!("Ошибка конфигурации выхода: {e}"))?;
    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let fmt = supported.sample_format();
    let dev_name = device.name().unwrap_or_else(|_| "Unknown Output".into());

    let mut cfg: StreamConfig = supported.into();
    if let Some(frames) = buffer_size_frames {
        cfg.buffer_size = BufferSize::Fixed(frames);
    }

    if let Some(ref s) = sync_state {
        if let Ok(mut g) = s.lock() {
            *g = Some(StreamSyncState::new(
                dev_name.clone(),
                sample_rate,
                channels as u16,
                fmt,
                buffer_size_frames,
                false,
            ));
        }
    }

    let err_fn = |err| logger::log_error(&format!("Output stream error: {err}"));
    let stream = match fmt {
        SampleFormat::F32 => device.build_output_stream(
            &cfg,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels.max(1);
                if let Some(ref s) = sync_state {
                    if let Ok(mut g) = s.lock() {
                        if let Some(st) = g.as_mut() {
                            st.record_output(frames, info.timestamp());
                        }
                    }
                }
                for frame in data.chunks_exact_mut(channels) {
                    let s = next_sample().clamp(-0.98, 0.98);
                    for out in frame.iter_mut() {
                        *out = s;
                    }
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &cfg,
            move |data: &mut [i16], info: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels.max(1);
                if let Some(ref s) = sync_state {
                    if let Ok(mut g) = s.lock() {
                        if let Some(st) = g.as_mut() {
                            st.record_output(frames, info.timestamp());
                        }
                    }
                }
                for frame in data.chunks_exact_mut(channels) {
                    let s = (next_sample().clamp(-0.98, 0.98) * 32767.0) as i16;
                    for out in frame.iter_mut() {
                        *out = s;
                    }
                }
            },
            err_fn,
            None,
        ),
        _ => return Err("Неподдерживаемый формат аудиовыхода".into()),
    }
    .map_err(|e| format!("Не удалось открыть аудиовыход '{dev_name}': {e}"))?;

    Ok((stream, sample_rate))
}

pub fn start_input_monitor(
    input_device: Option<String>,
    channel_index: usize,
    level_bits: Arc<AtomicU32>,
) -> Result<Arc<AtomicBool>, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = stop.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let dev = match find_input_device(input_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let lvl = level_bits.clone();
        let stream_res = build_input_stream(
            &dev,
            channel_index,
            None,
            move |mono| {
                let peak = mono.iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
                let prev = f32::from_bits(lvl.load(Ordering::Relaxed));
                let smoothed = peak.max(prev * 0.82);
                lvl.store(smoothed.to_bits(), Ordering::Relaxed);
            },
            None,
        );
        let (stream, _) = match stream_res {
            Ok(pair) => pair,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        if let Err(e) = stream.play() {
            let _ = ready_tx.send(Err(format!("Ошибка запуска мониторинга: {e}")));
            return;
        }
        let _ = ready_tx.send(Ok(()));

        while !stop_clone.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(30));
        }
        drop(stream);
        level_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    });

    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| "Таймаут запуска VU-метра".to_string())?
        .map(|()| stop)
}

#[allow(clippy::too_many_arguments)]
pub fn run_tap_calibration(
    app: AppHandle,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) -> Result<CalibrationResult, String> {
    let in_dev = find_input_device(input_device.as_deref())?;
    let out_dev = find_output_device(output_device.as_deref())?;

    let in_sync = Arc::new(Mutex::new(None));
    let out_sync = Arc::new(Mutex::new(None));
    let (in_tx, in_rx) = mpsc::channel::<Vec<f32>>();

    let (in_stream, in_sr) = build_input_stream(
        &in_dev,
        channel_index,
        buffer_size_frames,
        move |mono| {
            let _ = in_tx.send(mono);
        },
        Some(in_sync.clone()),
    )?;

    let out_sr = out_dev
        .default_output_config()
        .map_err(|e| e.to_string())?
        .sample_rate()
        .0;

    // 10 clicks at 100 BPM (600 ms apart)
    let click_times_ms: Vec<f64> = (0..10).map(|i| 400.0 + (i as f64) * 600.0).collect();
    let click_samples: Vec<u64> = click_times_ms
        .iter()
        .map(|&ms| ((ms / 1000.0) * (out_sr as f64)).round() as u64)
        .collect();
    let total_samples = ((6800.0 / 1000.0) * (out_sr as f64)).round() as u64;
    let done = Arc::new(AtomicBool::new(false));
    let done_c = done.clone();
    let (beat_tx, beat_rx) = mpsc::channel::<u32>();

    let mut voice = VoiceEngine::new(out_sr, ClickTimbre::Woodblock);
    let mut cur_sample = 0u64;
    let mut next_idx = 0usize;

    let (out_stream, _) = build_output_stream(
        &out_dev,
        buffer_size_frames,
        move || {
            if next_idx < click_samples.len() && cur_sample >= click_samples[next_idx] {
                voice.trigger(
                    if next_idx % 4 == 0 {
                        ClickLevel::Accent
                    } else {
                        ClickLevel::Beat
                    },
                    false,
                );
                let _ = beat_tx.send((next_idx + 1) as u32);
                next_idx += 1;
            }
            let s = voice.render_sample();
            cur_sample += 1;
            if cur_sample >= total_samples {
                done_c.store(true, Ordering::Relaxed);
            }
            s
        },
        Some(out_sync.clone()),
    )?;

    in_stream.play().map_err(|e| e.to_string())?;
    out_stream.play().map_err(|e| e.to_string())?;

    let mut recorded = Vec::with_capacity((in_sr as usize) * 7);
    while !done.load(Ordering::Relaxed) {
        while let Ok(chunk) = in_rx.try_recv() {
            recorded.extend_from_slice(&chunk);
        }
        while let Ok(b) = beat_rx.try_recv() {
            let _ = app.emit("calibration:beat", b);
        }
        thread::sleep(Duration::from_millis(12));
    }
    thread::sleep(Duration::from_millis(80));
    while let Ok(chunk) = in_rx.try_recv() {
        recorded.extend_from_slice(&chunk);
    }

    drop(out_stream);
    drop(in_stream);

    let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync);
    let (raw_lat, matched) = estimate_calibration_latency(&recorded, in_sr, &click_times_ms)
        .ok_or_else(|| {
            "Не удалось распознать достаточно ударов. Проверь входной сигнал и попробуй снова."
                .to_string()
        })?;
    let latency_ms = ((raw_lat - stream_offset) * 10.0).round() / 10.0;

    store_diag(
        "tap_calibration",
        &in_sync,
        &out_sync,
        stream_offset,
        latency_ms,
        latency_ms + stream_offset,
        &last_diag,
    );

    Ok(CalibrationResult {
        latency_ms,
        matched_taps: matched,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run_loopback_calibration(
    app: AppHandle,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) -> Result<LoopbackCalibrationResult, String> {
    let in_dev = find_input_device(input_device.as_deref())?;
    let out_dev = find_output_device(output_device.as_deref())?;

    let in_sync = Arc::new(Mutex::new(None));
    let out_sync = Arc::new(Mutex::new(None));
    let (in_tx, in_rx) = mpsc::channel::<Vec<f32>>();

    let (in_stream, in_sr) = build_input_stream(
        &in_dev,
        channel_index,
        buffer_size_frames,
        move |mono| {
            let _ = in_tx.send(mono);
        },
        Some(in_sync.clone()),
    )?;

    let out_sr = out_dev
        .default_output_config()
        .map_err(|e| e.to_string())?
        .sample_rate()
        .0;

    let pulse_times_ms: Vec<f64> = (0..8).map(|i| 350.0 + (i as f64) * 420.0).collect();
    let pulse_samples: Vec<u64> = pulse_times_ms
        .iter()
        .map(|&ms| ((ms / 1000.0) * (out_sr as f64)).round() as u64)
        .collect();
    let total_samples = ((4100.0 / 1000.0) * (out_sr as f64)).round() as u64;
    let done = Arc::new(AtomicBool::new(false));
    let done_c = done.clone();
    let (beat_tx, beat_rx) = mpsc::channel::<u32>();

    let mut cur_sample = 0u64;
    let mut next_idx = 0usize;
    let mut pulse_rem = 0u32;
    let pulse_len = ((0.004 * out_sr as f64).round() as u32).max(24);

    let (out_stream, _) = build_output_stream(
        &out_dev,
        buffer_size_frames,
        move || {
            if next_idx < pulse_samples.len() && cur_sample >= pulse_samples[next_idx] {
                pulse_rem = pulse_len;
                let _ = beat_tx.send((next_idx + 1) as u32);
                next_idx += 1;
            }
            let s = if pulse_rem > 0 {
                let idx = pulse_len - pulse_rem;
                pulse_rem -= 1;
                let t = (idx as f32) / (out_sr as f32);
                (std::f32::consts::TAU * 2200.0 * t).sin() * (-t * 600.0).exp() * 0.92
            } else {
                0.0
            };
            cur_sample += 1;
            if cur_sample >= total_samples {
                done_c.store(true, Ordering::Relaxed);
            }
            s
        },
        Some(out_sync.clone()),
    )?;

    in_stream.play().map_err(|e| e.to_string())?;
    out_stream.play().map_err(|e| e.to_string())?;

    let mut recorded = Vec::with_capacity((in_sr as usize) * 5);
    while !done.load(Ordering::Relaxed) {
        while let Ok(chunk) = in_rx.try_recv() {
            recorded.extend_from_slice(&chunk);
        }
        while let Ok(b) = beat_rx.try_recv() {
            let _ = app.emit("calibration:beat", b);
        }
        thread::sleep(Duration::from_millis(12));
    }
    thread::sleep(Duration::from_millis(80));
    while let Ok(chunk) = in_rx.try_recv() {
        recorded.extend_from_slice(&chunk);
    }

    drop(out_stream);
    drop(in_stream);

    let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync);
    let est = estimate_loopback_latency(&recorded, in_sr, &pulse_times_ms).map_err(|e| match e {
        LoopbackCalibrationError::NoLoopbackDetected {
            matched_pulses,
            total_pulses,
            snr_db,
        } => format!(
            "Импульсы loopback не обнаружены ({matched_pulses}/{total_pulses}, SNR {snr_db:.1} дБ). Поднеси наушник к звукоснимателю/микрофону или замкни кабель."
        ),
        LoopbackCalibrationError::UnstableResponse {
            jitter_ms,
            matched_pulses,
        } => format!(
            "Нестабильный отклик loopback (разброс {jitter_ms:.2} мс на {matched_pulses} импульсах). Попробуй сделать громче или уменьшить шум."
        ),
    })?;

    let latency_ms = ((est.latency_ms - stream_offset) * 10.0).round() / 10.0;
    store_diag(
        "loopback_calibration",
        &in_sync,
        &out_sync,
        stream_offset,
        latency_ms,
        est.latency_ms,
        &last_diag,
    );

    Ok(LoopbackCalibrationResult {
        latency_ms,
        jitter_ms: (est.jitter_ms * 100.0).round() / 100.0,
        matched_pulses: est.matched_pulses,
        total_pulses: est.total_pulses,
        snr_db: (est.snr_db * 10.0).round() / 10.0,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn start_tuner_calibration(
    app: AppHandle,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    latency_bits: Arc<AtomicU64>,
    bpm: u16,
    click_timbre: ClickTimbre,
    noise_floor_db: f32,
    detector_sensitivity: f32,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) -> Result<Arc<AtomicBool>, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = stop.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let in_dev = match find_input_device(input_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let out_dev = match find_output_device(output_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let in_sync = Arc::new(Mutex::new(None));
        let out_sync = Arc::new(Mutex::new(None));
        let (in_tx, in_rx) = mpsc::channel::<Vec<f32>>();

        let (in_stream, in_sr) = match build_input_stream(
            &in_dev,
            channel_index,
            buffer_size_frames,
            move |mono| {
                let _ = in_tx.send(mono);
            },
            Some(in_sync.clone()),
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let out_sr = match out_dev.default_output_config() {
            Ok(c) => c.sample_rate().0,
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };

        let beat_ms = 60_000.0 / (bpm.clamp(40, 220) as f64);
        let beat_samples = (beat_ms / 1000.0) * (out_sr as f64);
        let (beat_tx, beat_rx) = mpsc::channel::<(u32, f64)>();
        let mut voice = VoiceEngine::new(out_sr, click_timbre);
        let mut cur_sample = 0u64;
        let mut next_click = 0.04 * (out_sr as f64);
        let mut beat_num = 0u32;

        let (out_stream, _) = match build_output_stream(
            &out_dev,
            buffer_size_frames,
            move || {
                if cur_sample >= next_click.round() as u64 {
                    beat_num += 1;
                    let is_acc = (beat_num - 1) % 4 == 0;
                    voice.trigger(
                        if is_acc {
                            ClickLevel::Accent
                        } else {
                            ClickLevel::Beat
                        },
                        false,
                    );
                    let t_ms = (cur_sample as f64) * 1000.0 / (out_sr as f64);
                    let _ = beat_tx.send((beat_num, t_ms));
                    next_click += beat_samples;
                }
                let s = voice.render_sample();
                cur_sample += 1;
                s
            },
            Some(out_sync.clone()),
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        if let Err(e) = in_stream.play() {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
        if let Err(e) = out_stream.play() {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
        let _ = ready_tx.send(Ok(()));

        let mut recorded = Vec::with_capacity((in_sr as usize) * 30);
        let mut pending: VecDeque<(u32, f64)> = VecDeque::new();
        let mut recent: VecDeque<f64> = VecDeque::with_capacity(8);
        let mut diag_saved = false;
        let det_cfg = TransientDetectorConfig {
            noise_floor_db,
            threshold_multiplier: detector_sensitivity,
            ..TransientDetectorConfig::default()
        };

        while !stop_c.load(Ordering::Relaxed) {
            while let Ok(chunk) = in_rx.try_recv() {
                recorded.extend_from_slice(&chunk);
            }
            while let Ok(ev) = beat_rx.try_recv() {
                let _ = app.emit("calibration:beat", ev.0);
                pending.push_back(ev);
            }

            let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync);
            let applied = f64::from_bits(latency_bits.load(Ordering::Relaxed));
            let eff_lat = applied + stream_offset;

            if !diag_saved && recorded.len() > (in_sr as usize) / 2 {
                store_diag(
                    "tuner_calibration",
                    &in_sync,
                    &out_sync,
                    stream_offset,
                    applied,
                    eff_lat,
                    &last_diag,
                );
                diag_saved = true;
            }

            let rec_ms = (recorded.len() as f64) * 1000.0 / (in_sr as f64);
            while let Some(&(bnum, click_ms)) = pending.front() {
                let expected = click_ms + eff_lat;
                if rec_ms < expected + 130.0 {
                    break;
                }
                pending.pop_front();
                let res = score_live_target(&recorded, in_sr, expected, 100.0, 12.0, det_cfg);
                if let Some(d) = res.delta_ms {
                    if recent.len() == 8 {
                        recent.pop_front();
                    }
                    recent.push_back(d);
                }
                let (avg, jitter) = if recent.is_empty() {
                    (None, None)
                } else {
                    let n = recent.len() as f64;
                    let m = recent.iter().sum::<f64>() / n;
                    let sd = (recent.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt();
                    (
                        Some((m * 10.0).round() / 10.0),
                        Some((sd * 10.0).round() / 10.0),
                    )
                };
                let _ = app.emit(
                    "calibration:tuner-hit",
                    TunerHitPayload {
                        beat_num: bnum,
                        delta_ms: res.delta_ms,
                        avg_delta_ms: avg,
                        jitter_ms: jitter,
                        sample_count: recent.len(),
                        applied_latency_ms: applied,
                    },
                );
            }

            thread::sleep(Duration::from_millis(12));
        }

        drop(out_stream);
        drop(in_stream);
    });

    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| "Таймаут запуска тюнера".to_string())?
        .map(|()| stop)
}

#[allow(clippy::too_many_arguments)]
pub fn start_take(
    app: AppHandle,
    db: Arc<Database>,
    track: MidiTrackSummary,
    config: TakeConfig,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    latency_offset_ms: f64,
    input_level_bits: Arc<AtomicU32>,
    last_audio: Arc<Mutex<Option<LastTakeAudio>>>,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) -> Result<Arc<AtomicBool>, String> {
    let plan = build_section_plan(&track, &config)?;
    if plan.section_targets.is_empty() {
        return Err(
            "В выбранном диапазоне тактов нет целевых ударов. Проверь галочки дорожек или диапазон A–B."
                .into(),
        );
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = stop.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let in_dev = match find_input_device(input_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let out_dev = match find_output_device(output_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let out_sr = match out_dev.default_output_config() {
            Ok(c) => c.sample_rate().0,
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };

        let kit = match load_builtin_kit(out_sr) {
            Ok(k) => k,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("Ошибка загрузки WAV-кита: {e}")));
                return;
            }
        };

        let in_sync = Arc::new(Mutex::new(None));
        let out_sync = Arc::new(Mutex::new(None));
        let (in_tx, in_rx) = mpsc::channel::<Vec<f32>>();
        let lvl = input_level_bits.clone();

        let (in_stream, in_sr) = match build_input_stream(
            &in_dev,
            channel_index,
            buffer_size_frames,
            move |mono| {
                let peak = mono.iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
                let prev = f32::from_bits(lvl.load(Ordering::Relaxed));
                lvl.store(peak.max(prev * 0.80).to_bits(), Ordering::Relaxed);
                let _ = in_tx.send(mono);
            },
            Some(in_sync.clone()),
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        // Precompute sample indices for count-in clicks, section clicks, and section drums
        let sr_f = out_sr as f64;
        let ci_samples = ((plan.count_in_duration_ms / 1000.0) * sr_f).round() as u64;
        let sec_samples = ((plan.section_duration_ms / 1000.0) * sr_f).round().max(1.0) as u64;
        let tail_samples = ((0.35 * sr_f).round()) as u64;

        let ci_clicks_sched: Vec<(u64, monk_core::ScheduledClickEvent)> = plan
            .count_in_clicks
            .iter()
            .map(|c| (((c.time_ms / 1000.0) * sr_f).round() as u64, c.clone()))
            .collect();
        let sec_clicks_sched: Vec<(u64, monk_core::ScheduledClickEvent)> = plan
            .section_clicks
            .iter()
            .map(|c| (((c.time_ms / 1000.0) * sr_f).round() as u64, c.clone()))
            .collect();
        let sec_drums_sched: Vec<(u64, monk_core::ScheduledDrumHit)> = plan
            .section_drums
            .iter()
            .map(|d| (((d.time_ms / 1000.0) * sr_f).round() as u64, d.clone()))
            .collect();

        let mut drum_synth = DrumSynth::new(kit, out_sr);
        let mut click_engine = VoiceEngine::new(out_sr, config.click_timbre);
        let drums_vol = config.drums_volume.clamp(0.0, 1.5);
        let click_vol = config.metronome_volume.clamp(0.0, 1.5);
        let loop_enabled = config.loop_enabled;

        let (prog_tx, prog_rx) = mpsc::channel::<TakeProgressPayload>();
        let (loop_tx, loop_rx) = mpsc::channel::<u32>();
        let playback_done = Arc::new(AtomicBool::new(false));
        let playback_done_c = playback_done.clone();
        let stop_out = stop_c.clone();
        let played_samples = Arc::new(AtomicU64::new(0));
        let played_samples_c = played_samples.clone();

        let mut cur_sample = 0u64;
        let mut ci_idx = 0usize;
        let mut sec_click_idx = 0usize;
        let mut sec_drum_idx = 0usize;
        let mut loop_iter = 0u32;
        let mut in_tail = false;
        let mut tail_left = tail_samples;
        let mut last_prog_sample = 0u64;
        let prog_interval = (out_sr / 30).max(512) as u64; // ~30 fps playhead
        let mut cur_bar = plan.start_bar;
        let mut cur_beat = 0u8;
        let mut cur_bpb = 4u8;
        let mut cur_bpm = track.initial_bpm * config.speed_ratio;
        let section_dur_ms = plan.section_duration_ms;

        let (out_stream, _) = match build_output_stream(
            &out_dev,
            buffer_size_frames,
            move || {
                if stop_out.load(Ordering::Relaxed) || playback_done_c.load(Ordering::Relaxed) {
                    return 0.0;
                }

                if cur_sample < ci_samples {
                    // Count-in phase
                    while ci_idx < ci_clicks_sched.len() && ci_clicks_sched[ci_idx].0 <= cur_sample
                    {
                        let ev = &ci_clicks_sched[ci_idx].1;
                        if ev.is_audible {
                            click_engine.trigger(
                                if ev.is_accent {
                                    ClickLevel::Accent
                                } else {
                                    ClickLevel::Beat
                                },
                                true,
                            );
                        }
                        cur_bar = ev.bar;
                        cur_beat = ev.beat_in_bar;
                        cur_bpb = ev.beats_per_bar;
                        cur_bpm = ev.bpm;
                        let _ = prog_tx.send(TakeProgressPayload {
                            is_count_in: true,
                            bar: cur_bar,
                            beat_in_bar: cur_beat,
                            beats_per_bar: cur_bpb,
                            bpm: cur_bpm,
                            loop_iteration: 0,
                            section_time_ms: 0.0,
                            section_duration_ms: section_dur_ms,
                        });
                        ci_idx += 1;
                    }
                } else if !in_tail {
                    // Active section (with optional seamless A-B looping)
                    let mut sec_pos = cur_sample - ci_samples - (loop_iter as u64) * sec_samples;
                    if sec_pos >= sec_samples {
                        if loop_enabled {
                            loop_iter += 1;
                            sec_click_idx = 0;
                            sec_drum_idx = 0;
                            let _ = loop_tx.send(loop_iter);
                            sec_pos = cur_sample - ci_samples - (loop_iter as u64) * sec_samples;
                        } else {
                            in_tail = true;
                        }
                    }

                    if !in_tail {
                        while sec_click_idx < sec_clicks_sched.len()
                            && sec_clicks_sched[sec_click_idx].0 <= sec_pos
                        {
                            let ev = &sec_clicks_sched[sec_click_idx].1;
                            if ev.is_audible {
                                click_engine.trigger(
                                    if ev.is_accent {
                                        ClickLevel::Accent
                                    } else {
                                        ClickLevel::Beat
                                    },
                                    false,
                                );
                            }
                            cur_bar = ev.bar;
                            cur_beat = ev.beat_in_bar;
                            cur_bpb = ev.beats_per_bar;
                            cur_bpm = ev.bpm;
                            sec_click_idx += 1;
                        }

                        while sec_drum_idx < sec_drums_sched.len()
                            && sec_drums_sched[sec_drum_idx].0 <= sec_pos
                        {
                            let d = &sec_drums_sched[sec_drum_idx].1;
                            drum_synth.trigger(d.lane, d.velocity);
                            sec_drum_idx += 1;
                        }

                        if cur_sample.saturating_sub(last_prog_sample) >= prog_interval {
                            last_prog_sample = cur_sample;
                            let _ = prog_tx.send(TakeProgressPayload {
                                is_count_in: false,
                                bar: cur_bar,
                                beat_in_bar: cur_beat,
                                beats_per_bar: cur_bpb,
                                bpm: cur_bpm,
                                loop_iteration: loop_iter,
                                section_time_ms: (sec_pos as f64) * 1000.0 / sr_f,
                                section_duration_ms: section_dur_ms,
                            });
                        }
                    }
                } else if tail_left > 0 {
                    tail_left -= 1;
                } else {
                    playback_done_c.store(true, Ordering::Relaxed);
                }

                let d_s = drum_synth.render_sample() * drums_vol;
                let c_s = click_engine.render_sample() * click_vol;
                cur_sample += 1;
                played_samples_c.store(cur_sample, Ordering::Relaxed);
                (d_s + c_s).clamp(-0.98, 0.98)
            },
            Some(out_sync.clone()),
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        if let Err(e) = in_stream.play() {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
        if let Err(e) = out_stream.play() {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
        let _ = ready_tx.send(Ok(()));

        // Build cumulative TargetHits list starting with loop_iteration = 0
        let mut all_targets: Vec<TargetHit> = Vec::with_capacity(plan.section_targets.len() * 2);
        let push_loop_targets = |list: &mut Vec<TargetHit>, iter: u32| {
            let base_ms = plan.count_in_duration_ms + (iter as f64) * plan.section_duration_ms;
            for t in &plan.section_targets {
                let idx = list.len();
                let mut cloned = t.clone();
                cloned.index = idx;
                cloned.time_ms = base_ms + t.time_ms;
                cloned.loop_iteration = iter;
                list.push(cloned);
            }
        };
        push_loop_targets(&mut all_targets, 0);

        let mut recorded = Vec::with_capacity((in_sr as usize) * 30);
        let mut live_cursor = 0usize;
        let mut rolling_hits = 0usize;
        let mut rolling_total = 0usize;
        let det_cfg = TransientDetectorConfig {
            noise_floor_db: config.noise_floor_db,
            threshold_multiplier: config.detector_sensitivity,
            ..TransientDetectorConfig::default()
        };

        while !stop_c.load(Ordering::Relaxed) && !playback_done.load(Ordering::Relaxed) {
            while let Ok(chunk) = in_rx.try_recv() {
                recorded.extend_from_slice(&chunk);
            }
            while let Ok(new_iter) = loop_rx.try_recv() {
                push_loop_targets(&mut all_targets, new_iter);
            }
            let mut latest_prog = None;
            while let Ok(p) = prog_rx.try_recv() {
                latest_prog = Some(p);
            }
            if let Some(p) = latest_prog {
                let _ = app.emit("take:progress", p);
            }

            // Live scoring of recently passed target hits
            let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync);
            let eff_lat = latency_offset_ms + stream_offset;
            let rec_ms = (recorded.len() as f64) * 1000.0 / (in_sr as f64);

            while live_cursor < all_targets.len() {
                let t = &all_targets[live_cursor];
                let expected = t.time_ms + eff_lat;
                if rec_ms < expected + 95.0 {
                    break;
                }
                let res = score_live_target(
                    &recorded,
                    in_sr,
                    expected,
                    75.0,
                    config.tolerance_ms,
                    det_cfg,
                );
                rolling_total += 1;
                if res.is_hit {
                    rolling_hits += 1;
                }
                let rate = ((rolling_hits as f64) * 1000.0 / (rolling_total as f64)).round() / 10.0;
                let _ = app.emit(
                    "take:live-hit",
                    LiveTakeHitPayload {
                        bar: t.bar,
                        primary_lane: t.primary_lane,
                        delta_ms: res.delta_ms,
                        is_hit: res.is_hit,
                        is_missed: res.is_missed,
                        rolling_hit_rate: rate,
                        rolling_count: rolling_total,
                    },
                );
                live_cursor += 1;
            }

            thread::sleep(Duration::from_millis(12));
        }

        // Drain tail audio
        thread::sleep(Duration::from_millis(80));
        while let Ok(chunk) = in_rx.try_recv() {
            recorded.extend_from_slice(&chunk);
        }
        drop(out_stream);
        drop(in_stream);
        input_level_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);

        let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync);
        let eff_lat = latency_offset_ms + stream_offset;
        store_diag(
            "take",
            &in_sync,
            &out_sync,
            stream_offset,
            latency_offset_ms,
            eff_lat,
            &last_diag,
        );

        let played_ms = (played_samples.load(Ordering::Relaxed) as f64) * 1000.0 / sr_f;
        let active_targets: Vec<TargetHit> = all_targets
            .into_iter()
            .filter(|t| t.time_ms <= played_ms + 30.0)
            .collect();

        let started_at = chrono::Utc::now().to_rfc3339();
        let mut report = analyze_take(
            &active_targets,
            &recorded,
            in_sr,
            eff_lat,
            config.tolerance_ms,
            det_cfg,
            plan.count_in_duration_ms,
            played_ms,
            track.file_name.clone(),
            config.drum_map_preset,
            plan.start_bar,
            plan.end_bar,
            config.speed_ratio,
            started_at,
        );

        if !report.events.is_empty() {
            if let Ok(id) = db.save_take(&report) {
                report.id = Some(id);
            }
        }

        if let Ok(mut slot) = last_audio.lock() {
            *slot = Some(LastTakeAudio {
                take_id: report.id,
                samples: recorded,
                sample_rate: in_sr,
                latency_offset_ms: eff_lat,
                targets: active_targets,
            });
        }

        let _ = app.emit("take:complete", report);
    });

    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| "Таймаут запуска аудиопотока".to_string())?
        .map(|()| stop)
}

pub fn play_hit_snippet(
    audio: &LastTakeAudio,
    target_ms: f64,
    mode: &str,
    speed: f64,
    output_device: Option<String>,
) -> Result<Arc<AtomicBool>, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = stop.clone();

    let window_ms = if mode == "context" { 1000.0 } else { 150.0 };
    let spd = speed.clamp(0.25, 1.0);
    let in_sr = audio.sample_rate as f64;
    let center_ms = target_ms + audio.latency_offset_ms;
    let start_ms = (center_ms - window_ms).max(0.0);
    let end_ms = center_ms + window_ms;
    let s0 = ((start_ms / 1000.0) * in_sr).floor() as usize;
    let s1 = (((end_ms / 1000.0) * in_sr).ceil() as usize).min(audio.samples.len());
    if s0 >= s1 {
        return Err("Фрагмент аудио пуст".into());
    }
    let slice = audio.samples[s0..s1].to_vec();
    let click_rel_ms = (center_ms - start_ms) / spd;
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let out_dev = match find_output_device(output_device.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let out_sr = match out_dev.default_output_config() {
            Ok(c) => c.sample_rate().0,
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };

        let click_sample = ((click_rel_ms / 1000.0) * (out_sr as f64)).round() as u64;
        let total_out = (((slice.len() as f64) / in_sr) / spd * (out_sr as f64)).round() as u64;
        let mut voice = VoiceEngine::new(out_sr, ClickTimbre::Woodblock);
        let mut cur = 0u64;
        let mut click_fired = false;
        let done = Arc::new(AtomicBool::new(false));
        let done_c = done.clone();
        let stop_out = stop_c.clone();

        // Normalize snippet gain so DI is clearly audible
        let peak = slice.iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
        let gain = if peak > 1e-4 { (0.65 / peak).min(8.0) } else { 1.0 };

        let (stream, _) = match build_output_stream(
            &out_dev,
            None,
            move || {
                if stop_out.load(Ordering::Relaxed) || cur >= total_out {
                    done_c.store(true, Ordering::Relaxed);
                    return 0.0;
                }
                if !click_fired && cur >= click_sample {
                    voice.trigger(ClickLevel::Accent, false);
                    click_fired = true;
                }
                let src_pos = (cur as f64) * (in_sr / (out_sr as f64)) * spd;
                let idx = src_pos.floor() as usize;
                let frac = (src_pos - idx as f64) as f32;
                let a = slice.get(idx).copied().unwrap_or(0.0);
                let b = slice.get(idx + 1).copied().unwrap_or(a);
                let di = (a + (b - a) * frac) * gain;
                let cl = voice.render_sample() * 0.65;
                cur += 1;
                (di + cl).clamp(-0.98, 0.98)
            },
            None,
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        if let Err(e) = stream.play() {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
        let _ = ready_tx.send(Ok(()));

        while !stop_c.load(Ordering::Relaxed) && !done.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
        }
        drop(stream);
    });

    ready_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "Таймаут воспроизведения фрагмента".to_string())?
        .map(|()| stop)
}
