use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DrumLane {
    Kick,
    Snare,
    Sidestick,
    HiHatClosed,
    HiHatOpen,
    TomHigh,
    TomMid,
    TomFloor,
    Crash,
    Ride,
    Other,
}

impl DrumLane {
    pub fn label(&self) -> &'static str {
        match self {
            DrumLane::Kick => "Kick",
            DrumLane::Snare => "Snare",
            DrumLane::Sidestick => "Sidestick",
            DrumLane::HiHatClosed => "Hi-Hat (Closed)",
            DrumLane::HiHatOpen => "Hi-Hat (Open)",
            DrumLane::TomHigh => "High Tom",
            DrumLane::TomMid => "Mid Tom",
            DrumLane::TomFloor => "Floor Tom",
            DrumLane::Crash => "Crash",
            DrumLane::Ride => "Ride",
            DrumLane::Other => "Other",
        }
    }

    /// Priority when merging simultaneous hits into one TargetHit (lower = higher priority).
    pub fn priority(&self) -> u8 {
        match self {
            DrumLane::Kick => 0,
            DrumLane::Snare => 1,
            DrumLane::Sidestick => 2,
            DrumLane::TomHigh => 3,
            DrumLane::TomMid => 4,
            DrumLane::TomFloor => 5,
            DrumLane::HiHatOpen => 6,
            DrumLane::HiHatClosed => 7,
            DrumLane::Crash => 8,
            DrumLane::Ride => 9,
            DrumLane::Other => 10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DrumMapPreset {
    AddictiveDrums2,
    SuperiorDrummer3,
    GmStandard,
}

impl Default for DrumMapPreset {
    fn default() -> Self {
        Self::SuperiorDrummer3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClickTimbre {
    Sine,
    Woodblock,
    Rimshot,
    HiHat,
}

impl Default for ClickTimbre {
    fn default() -> Self {
        Self::Woodblock
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MetronomeMode {
    AllBeats,
    DownbeatsOnly,
    CountInOnly,
    Off,
}

impl Default for MetronomeMode {
    fn default() -> Self {
        Self::AllBeats
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiNoteEvent {
    pub tick: u64,
    pub time_ms: f64,
    pub note: u8,
    pub velocity: u8,
    pub lane: DrumLane,
    pub bar: u32,
    pub beat_in_bar: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarInfo {
    pub bar_number: u32,
    pub start_ms: f64,
    pub end_ms: f64,
    pub bpm: f64,
    pub numerator: u8,
    pub denominator: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneCount {
    pub lane: DrumLane,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiTrackSummary {
    pub file_name: String,
    pub suggested_preset: DrumMapPreset,
    pub active_preset: DrumMapPreset,
    pub total_bars: u32,
    pub duration_ms: f64,
    pub initial_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub bars: Vec<BarInfo>,
    pub events: Vec<MidiNoteEvent>,
    pub lane_counts: Vec<LaneCount>,
    pub unmapped_notes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeConfig {
    #[serde(default)]
    pub drum_map_preset: DrumMapPreset,
    pub target_lanes: Vec<DrumLane>,
    #[serde(default = "default_min_velocity")]
    pub min_velocity: u8,
    #[serde(default = "default_tolerance_ms")]
    pub tolerance_ms: f64,
    #[serde(default = "default_start_bar")]
    pub start_bar: u32,
    #[serde(default = "default_end_bar")]
    pub end_bar: u32,
    #[serde(default = "default_count_in_bars")]
    pub count_in_bars: u8,
    #[serde(default)]
    pub loop_enabled: bool,
    #[serde(default = "default_speed_ratio")]
    pub speed_ratio: f64,
    #[serde(default = "default_drums_volume")]
    pub drums_volume: f32,
    #[serde(default = "default_metronome_volume")]
    pub metronome_volume: f32,
    #[serde(default)]
    pub metronome_mode: MetronomeMode,
    #[serde(default)]
    pub click_timbre: ClickTimbre,
    #[serde(default = "default_noise_floor_db")]
    pub noise_floor_db: f32,
    #[serde(default = "default_detector_sensitivity")]
    pub detector_sensitivity: f32,
}

fn default_min_velocity() -> u8 {
    25
}
fn default_tolerance_ms() -> f64 {
    12.0
}
fn default_start_bar() -> u32 {
    1
}
fn default_end_bar() -> u32 {
    8
}
fn default_count_in_bars() -> u8 {
    1
}
fn default_speed_ratio() -> f64 {
    1.0
}
fn default_drums_volume() -> f32 {
    0.85
}
fn default_metronome_volume() -> f32 {
    0.45
}
fn default_noise_floor_db() -> f32 {
    -48.0
}
fn default_detector_sensitivity() -> f32 {
    1.8
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledClickEvent {
    pub time_ms: f64,
    pub bar: u32,
    pub beat_in_bar: u8,
    pub beats_per_bar: u8,
    pub bpm: f64,
    pub is_accent: bool,
    pub is_count_in: bool,
    pub is_audible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledDrumHit {
    pub time_ms: f64,
    pub lane: DrumLane,
    pub velocity: u8,
    pub bar: u32,
    pub beat_in_bar: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetHit {
    pub index: usize,
    pub time_ms: f64,
    pub bar: u32,
    pub beat_in_bar: f64,
    pub primary_lane: DrumLane,
    pub lanes: Vec<DrumLane>,
    pub velocity: u8,
    pub bpm: f64,
    pub loop_iteration: u32,
}

#[derive(Debug, Clone)]
pub struct SectionPlan {
    pub count_in_duration_ms: f64,
    pub section_duration_ms: f64,
    pub start_bar: u32,
    pub end_bar: u32,
    pub count_in_clicks: Vec<ScheduledClickEvent>,
    /// Section clicks with `time_ms` relative to section start (0.0..section_duration_ms).
    pub section_clicks: Vec<ScheduledClickEvent>,
    /// Section drum hits with `time_ms` relative to section start (0.0..section_duration_ms).
    pub section_drums: Vec<ScheduledDrumHit>,
    /// Deduplicated target hits with `time_ms` relative to section start (0.0..section_duration_ms).
    pub section_targets: Vec<TargetHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitResult {
    pub index: usize,
    pub target_ms: f64,
    pub bar: u32,
    pub beat_in_bar: f64,
    pub primary_lane: DrumLane,
    pub lanes: Vec<DrumLane>,
    pub midi_velocity: u8,
    pub bpm: f64,
    pub loop_iteration: u32,
    pub detected_ms: Option<f64>,
    pub delta_ms: Option<f64>,
    pub is_hit: bool,
    pub is_missed: bool,
    pub attack_peak_db: Option<f32>,
    pub short_rms_db: Option<f32>,
    pub flux_strength: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraHit {
    pub time_ms: f64,
    pub bar: u32,
    pub attack_peak_db: f32,
    pub short_rms_db: f32,
    pub flux_strength: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneStats {
    pub lane: DrumLane,
    pub total: usize,
    pub hits: usize,
    pub missed: usize,
    pub hit_rate: f64,
    pub mean_offset_ms: f64,
    pub std_dev_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeReport {
    pub id: Option<i64>,
    pub started_at: String,
    pub track_name: String,
    pub preset: DrumMapPreset,
    pub start_bar: u32,
    pub end_bar: u32,
    pub speed_ratio: f64,
    pub tolerance_ms: f64,
    pub total_targets: usize,
    pub hits: usize,
    pub missed: usize,
    pub extra_hits_count: usize,
    pub hit_rate: f64,
    pub mean_offset_ms: f64,
    pub std_dev_ms: f64,
    pub early_pct: f64,
    pub late_pct: f64,
    pub by_lane: Vec<LaneStats>,
    pub events: Vec<HitResult>,
    pub extra_hits: Vec<ExtraHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeSummary {
    pub id: i64,
    pub started_at: String,
    pub track_name: String,
    pub start_bar: u32,
    pub end_bar: u32,
    pub speed_ratio: f64,
    pub tolerance_ms: f64,
    pub hit_rate: f64,
    pub mean_offset_ms: f64,
    pub std_dev_ms: f64,
    pub total_targets: usize,
    pub missed: usize,
    pub extra_hits_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveformSlice {
    pub target_ms: f64,
    pub detected_ms: Option<f64>,
    pub tolerance_ms: f64,
    pub window_ms: f64,
    pub peaks: Vec<f32>,
}
