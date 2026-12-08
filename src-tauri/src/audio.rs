use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use monk_core::{
    analyze_take, build_section_plan, score_live_target, ClickLevel, ClickTimbre, DrumKit,
    DrumLane, DrumSynth, MidiTrackSummary, TakeConfig, TargetHit, TransientDetectorConfig,
    VoiceEngine,
};
use serde::Serialize;
pub use shiba_audio::{
    list_audio_devices, start_input_monitor, AudioDevicesInfo, AudioStreamDiagnostics,
    CalibrationResult, LoopbackCalibrationResult, TunerHitPayload,
};
use shiba_audio::{
    build_and_store_diagnostics, build_input_stream, build_output_stream,
    compute_stream_start_offset_ms, find_input_device, find_output_device,
};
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

pub struct LastTakeAudio {
    pub take_id: Option<i64>,
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub latency_offset_ms: f64,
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

#[allow(clippy::too_many_arguments)]
pub fn run_tap_calibration(
    app: AppHandle,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
) -> Result<CalibrationResult, String> {
    shiba_audio::run_tap_calibration(
        input_device,
        output_device,
        channel_index,
        buffer_size_frames,
        last_diag,
        move |b| {
            let _ = app.emit("calibration:beat", b);
        },
        |msg| logger::log_info(msg),
    )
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
    shiba_audio::run_loopback_calibration(
        input_device,
        output_device,
        channel_index,
        buffer_size_frames,
        last_diag,
        move |b| {
            let _ = app.emit("calibration:beat", b);
        },
        |msg| logger::log_info(msg),
    )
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
    let app_beat = app.clone();
    let app_hit = app;
    shiba_audio::start_tuner_calibration(
        input_device,
        output_device,
        channel_index,
        buffer_size_frames,
        latency_bits,
        bpm,
        click_timbre,
        noise_floor_db,
        detector_sensitivity,
        last_diag,
        move |b| {
            let _ = app_beat.emit("calibration:beat", b);
        },
        move |hit| {
            let _ = app_hit.emit("calibration:tuner-hit", hit);
        },
        |msg| logger::log_info(msg),
    )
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

        let epoch = Instant::now();
        let in_sync = Arc::new(Mutex::new(None));
        let out_sync = Arc::new(Mutex::new(None));
        let (in_tx, in_rx) = mpsc::channel::<Vec<f32>>();
        let lvl = input_level_bits.clone();

        let (in_stream, in_sr) = match build_input_stream(
            &in_dev,
            channel_index,
            buffer_size_frames,
            epoch,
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
        let prog_interval = (out_sr / 30).max(512) as u64;
        let mut cur_bar = plan.start_bar;
        let mut cur_beat = 0u8;
        let mut cur_bpb = 4u8;
        let mut cur_bpm = track.initial_bpm * config.speed_ratio;
        let section_dur_ms = plan.section_duration_ms;

        let (out_stream, _) = match build_output_stream(
            &out_dev,
            buffer_size_frames,
            epoch,
            move || {
                if stop_out.load(Ordering::Relaxed) || playback_done_c.load(Ordering::Relaxed) {
                    return 0.0;
                }

                if cur_sample < ci_samples {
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

            let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync).unwrap_or(0.0);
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

        thread::sleep(Duration::from_millis(80));
        while let Ok(chunk) = in_rx.try_recv() {
            recorded.extend_from_slice(&chunk);
        }
        drop(out_stream);
        drop(in_stream);
        input_level_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);

        let stream_offset = compute_stream_start_offset_ms(&in_sync, &out_sync).unwrap_or(0.0);
        let eff_lat = latency_offset_ms + stream_offset;
        if let Some(msg) = build_and_store_diagnostics(
            "take",
            &in_sync,
            &out_sync,
            stream_offset,
            latency_offset_ms,
            eff_lat,
            &last_diag,
        ) {
            logger::log_info(&msg);
        }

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
            logger::log_info(&format!(
                "take_done: targets={} hit_rate={:.1}% mean_delta={:+.2}ms std={:.2}ms effective={:.2}ms implied_raw={:.2}ms",
                report.total_targets,
                report.hit_rate,
                report.mean_offset_ms,
                report.std_dev_ms,
                eff_lat,
                eff_lat + report.mean_offset_ms,
            ));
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

        let peak = slice.iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
        let gain = if peak > 1e-4 { (0.65 / peak).min(8.0) } else { 1.0 };

        let (stream, _) = match build_output_stream(
            &out_dev,
            None,
            Instant::now(),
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
