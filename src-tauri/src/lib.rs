mod audio;
mod db;
mod logger;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use monk_core::{
    build_take_report, extract_waveform_slice, parse_midi_bytes, ClickTimbre, DrumMapPreset,
    MidiTrackSummary, TakeConfig, TakeReport, TakeSummary, WaveformSlice,
};
use tauri::{AppHandle, Manager, State};

use audio::{
    AudioDevicesInfo, AudioStreamDiagnostics, CalibrationResult, LastTakeAudio,
    LoopbackCalibrationResult,
};
use db::Database;
use logger::LogInfo;

struct LoadedMidi {
    file_name: String,
    raw_bytes: Vec<u8>,
    summary: MidiTrackSummary,
}

struct AppState {
    db: Arc<Database>,
    loaded_midi: Mutex<Option<LoadedMidi>>,
    monitor_stop: Mutex<Option<Arc<AtomicBool>>>,
    take_stop: Mutex<Option<Arc<AtomicBool>>>,
    tuner_stop: Mutex<Option<Arc<AtomicBool>>>,
    tuner_latency_bits: Arc<AtomicU64>,
    snippet_stop: Mutex<Option<Arc<AtomicBool>>>,
    input_level_bits: Arc<AtomicU32>,
    last_audio: Arc<Mutex<Option<LastTakeAudio>>>,
    last_diag: Arc<Mutex<Option<AudioStreamDiagnostics>>>,
}

fn stop_flag(slot: &Mutex<Option<Arc<AtomicBool>>>) {
    if let Ok(mut g) = slot.lock() {
        if let Some(flag) = g.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
fn load_midi_bytes(
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
    preset: Option<DrumMapPreset>,
) -> Result<MidiTrackSummary, String> {
    let summary = parse_midi_bytes(&bytes, &file_name, preset)?;
    if let Ok(mut slot) = state.loaded_midi.lock() {
        *slot = Some(LoadedMidi {
            file_name,
            raw_bytes: bytes,
            summary: summary.clone(),
        });
    }
    Ok(summary)
}

#[tauri::command]
fn set_midi_preset(
    state: State<'_, AppState>,
    preset: DrumMapPreset,
) -> Result<MidiTrackSummary, String> {
    let mut slot = state
        .loaded_midi
        .lock()
        .map_err(|_| "MIDI lock error".to_string())?;
    let loaded = slot
        .as_mut()
        .ok_or_else(|| "MIDI-файл ещё не загружен".to_string())?;
    let summary = parse_midi_bytes(&loaded.raw_bytes, &loaded.file_name, Some(preset))?;
    loaded.summary = summary.clone();
    Ok(summary)
}

#[tauri::command]
fn get_loaded_midi(state: State<'_, AppState>) -> Option<MidiTrackSummary> {
    state
        .loaded_midi
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.summary.clone()))
}

#[tauri::command]
fn list_audio_devices() -> Result<AudioDevicesInfo, String> {
    audio::list_audio_devices()
}

#[tauri::command]
fn start_input_monitor(
    state: State<'_, AppState>,
    input_device: Option<String>,
    channel_index: usize,
) -> Result<(), String> {
    stop_flag(&state.monitor_stop);
    let flag = audio::start_input_monitor(
        input_device,
        channel_index,
        state.input_level_bits.clone(),
    )?;
    if let Ok(mut g) = state.monitor_stop.lock() {
        *g = Some(flag);
    }
    Ok(())
}

#[tauri::command]
fn stop_input_monitor(state: State<'_, AppState>) {
    stop_flag(&state.monitor_stop);
}

#[tauri::command]
fn get_input_level(state: State<'_, AppState>) -> f32 {
    f32::from_bits(state.input_level_bits.load(Ordering::Relaxed))
}

#[tauri::command]
fn get_calibration(
    state: State<'_, AppState>,
    input_device: String,
    output_device: String,
) -> Result<Option<f64>, String> {
    state.db.get_calibration(&input_device, &output_device)
}

#[tauri::command]
fn set_calibration(
    state: State<'_, AppState>,
    input_device: String,
    output_device: String,
    latency_ms: f64,
) -> Result<(), String> {
    state
        .db
        .set_calibration(&input_device, &output_device, latency_ms)
}

#[tauri::command]
fn run_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    input_device: String,
    output_device: String,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
) -> Result<CalibrationResult, String> {
    stop_flag(&state.monitor_stop);
    stop_flag(&state.tuner_stop);
    let res = audio::run_tap_calibration(
        app,
        Some(input_device.clone()),
        Some(output_device.clone()),
        channel_index,
        buffer_size_frames,
        state.last_diag.clone(),
    )?;
    let _ = state
        .db
        .set_calibration(&input_device, &output_device, res.latency_ms);
    Ok(res)
}

#[tauri::command]
fn run_loopback_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    input_device: String,
    output_device: String,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
) -> Result<LoopbackCalibrationResult, String> {
    stop_flag(&state.monitor_stop);
    stop_flag(&state.tuner_stop);
    let res = audio::run_loopback_calibration(
        app,
        Some(input_device.clone()),
        Some(output_device.clone()),
        channel_index,
        buffer_size_frames,
        state.last_diag.clone(),
    )?;
    let _ = state
        .db
        .set_calibration(&input_device, &output_device, res.latency_ms);
    Ok(res)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn start_tuner_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    initial_latency_ms: f64,
    bpm: u16,
    click_timbre: ClickTimbre,
    noise_floor_db: f32,
    detector_sensitivity: f32,
) -> Result<(), String> {
    stop_flag(&state.monitor_stop);
    stop_flag(&state.tuner_stop);
    state
        .tuner_latency_bits
        .store(initial_latency_ms.to_bits(), Ordering::Relaxed);
    let flag = audio::start_tuner_calibration(
        app,
        input_device,
        output_device,
        channel_index,
        buffer_size_frames,
        state.tuner_latency_bits.clone(),
        bpm,
        click_timbre,
        noise_floor_db,
        detector_sensitivity,
        state.last_diag.clone(),
    )?;
    if let Ok(mut g) = state.tuner_stop.lock() {
        *g = Some(flag);
    }
    Ok(())
}

#[tauri::command]
fn set_tuner_latency(state: State<'_, AppState>, latency_ms: f64) {
    state
        .tuner_latency_bits
        .store(latency_ms.to_bits(), Ordering::Relaxed);
}

#[tauri::command]
fn stop_tuner_calibration(state: State<'_, AppState>) {
    stop_flag(&state.tuner_stop);
}

#[tauri::command]
fn get_audio_diagnostics(state: State<'_, AppState>) -> Option<AudioStreamDiagnostics> {
    state.last_diag.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn start_take(
    app: AppHandle,
    state: State<'_, AppState>,
    config: TakeConfig,
    input_device: Option<String>,
    output_device: Option<String>,
    channel_index: usize,
    buffer_size_frames: Option<u32>,
    latency_offset_ms: f64,
) -> Result<(), String> {
    stop_flag(&state.monitor_stop);
    stop_flag(&state.tuner_stop);
    stop_flag(&state.snippet_stop);
    stop_flag(&state.take_stop);

    let track = state
        .loaded_midi
        .lock()
        .map_err(|_| "MIDI lock error".to_string())?
        .as_ref()
        .map(|m| m.summary.clone())
        .ok_or_else(|| "Сначала загрузи MIDI-файл барабанов".to_string())?;

    let flag = audio::start_take(
        app,
        state.db.clone(),
        track,
        config,
        input_device,
        output_device,
        channel_index,
        buffer_size_frames,
        latency_offset_ms,
        state.input_level_bits.clone(),
        state.last_audio.clone(),
        state.last_diag.clone(),
    )?;

    if let Ok(mut g) = state.take_stop.lock() {
        *g = Some(flag);
    }
    Ok(())
}

#[tauri::command]
fn stop_take(state: State<'_, AppState>) {
    stop_flag(&state.take_stop);
}

#[tauri::command]
fn list_takes(state: State<'_, AppState>) -> Result<Vec<TakeSummary>, String> {
    state.db.list_takes(100)
}

#[tauri::command]
fn get_take_report(state: State<'_, AppState>, take_id: i64) -> Result<TakeReport, String> {
    state.db.get_take_report(take_id)
}

#[tauri::command]
fn delete_take(state: State<'_, AppState>, take_id: i64) -> Result<(), String> {
    state.db.delete_take(take_id)
}

#[tauri::command]
fn clear_takes(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_takes()
}

#[tauri::command]
fn recalculate_take_report(report: TakeReport, new_tolerance_ms: f64) -> TakeReport {
    build_take_report(
        report.id,
        report.started_at,
        report.track_name,
        report.preset,
        report.start_bar,
        report.end_bar,
        report.speed_ratio,
        new_tolerance_ms,
        report.events,
        report.extra_hits,
    )
}

#[tauri::command]
fn has_take_audio(state: State<'_, AppState>, take_id: Option<i64>) -> bool {
    state
        .last_audio
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|a| a.take_id == take_id))
        .unwrap_or(false)
}

#[tauri::command]
fn get_hit_waveform(
    state: State<'_, AppState>,
    target_ms: f64,
    detected_ms: Option<f64>,
    tolerance_ms: f64,
) -> Result<WaveformSlice, String> {
    let guard = state
        .last_audio
        .lock()
        .map_err(|_| "Audio buffer lock error".to_string())?;
    let audio = guard
        .as_ref()
        .ok_or_else(|| "Аудиозапись тейка недоступна в памяти".to_string())?;
    Ok(extract_waveform_slice(
        &audio.samples,
        audio.sample_rate,
        audio.latency_offset_ms,
        target_ms,
        detected_ms,
        tolerance_ms,
        130.0,
        160,
    ))
}

#[tauri::command]
fn play_hit_snippet(
    state: State<'_, AppState>,
    target_ms: f64,
    mode: String,
    speed: f64,
    output_device: Option<String>,
) -> Result<(), String> {
    stop_flag(&state.snippet_stop);
    let guard = state
        .last_audio
        .lock()
        .map_err(|_| "Audio buffer lock error".to_string())?;
    let audio = guard
        .as_ref()
        .ok_or_else(|| "Аудиозапись тейка недоступна в памяти".to_string())?;
    let flag = audio::play_hit_snippet(audio, target_ms, &mode, speed, output_device)?;
    if let Ok(mut g) = state.snippet_stop.lock() {
        *g = Some(flag);
    }
    Ok(())
}

#[tauri::command]
fn stop_hit_snippet(state: State<'_, AppState>) {
    stop_flag(&state.snippet_stop);
}

#[tauri::command]
fn get_log_info() -> LogInfo {
    logger::get_log_info(120)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("monk"));
            logger::init(&data_dir);
            let db_path = data_dir.join("monk.db");
            let db = Database::open(&db_path).expect("Failed to open Monk SQLite DB");

            app.manage(AppState {
                db: Arc::new(db),
                loaded_midi: Mutex::new(None),
                monitor_stop: Mutex::new(None),
                take_stop: Mutex::new(None),
                tuner_stop: Mutex::new(None),
                tuner_latency_bits: Arc::new(AtomicU64::new(0.0_f64.to_bits())),
                snippet_stop: Mutex::new(None),
                input_level_bits: Arc::new(AtomicU32::new(0.0_f32.to_bits())),
                last_audio: Arc::new(Mutex::new(None)),
                last_diag: Arc::new(Mutex::new(None)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_midi_bytes,
            set_midi_preset,
            get_loaded_midi,
            list_audio_devices,
            start_input_monitor,
            stop_input_monitor,
            get_input_level,
            get_calibration,
            set_calibration,
            run_calibration,
            run_loopback_calibration,
            start_tuner_calibration,
            set_tuner_latency,
            stop_tuner_calibration,
            get_audio_diagnostics,
            start_take,
            stop_take,
            list_takes,
            get_take_report,
            delete_take,
            clear_takes,
            recalculate_take_report,
            has_take_audio,
            get_hit_waveform,
            play_hit_snippet,
            stop_hit_snippet,
            get_log_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Monk");
}
