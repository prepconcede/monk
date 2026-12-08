export type DrumLane =
  | "kick"
  | "snare"
  | "sidestick"
  | "hiHatClosed"
  | "hiHatOpen"
  | "tomHigh"
  | "tomMid"
  | "tomFloor"
  | "crash"
  | "ride"
  | "other";

export type DrumMapPreset = "addictiveDrums2" | "superiorDrummer3" | "gmStandard";
export type ClickTimbre = "sine" | "woodblock" | "rimshot" | "hiHat";
export type MetronomeMode = "allBeats" | "downbeatsOnly" | "countInOnly" | "off";

export const LANE_META: Record<
  DrumLane,
  { label: string; short: string; color: string; row: number }
> = {
  crash: { label: "Crash", short: "CR", color: "#fbbf24", row: 0 },
  ride: { label: "Ride", short: "RD", color: "#f59e0b", row: 1 },
  hiHatOpen: { label: "Hi-Hat Open", short: "HO", color: "#38bdf8", row: 2 },
  hiHatClosed: { label: "Hi-Hat Closed", short: "HH", color: "#0ea5e9", row: 3 },
  tomHigh: { label: "High Tom", short: "T1", color: "#a78bfa", row: 4 },
  tomMid: { label: "Mid Tom", short: "T2", color: "#8b5cf6", row: 5 },
  tomFloor: { label: "Floor Tom", short: "FT", color: "#7c3aed", row: 6 },
  sidestick: { label: "Sidestick", short: "SS", color: "#fb7185", row: 7 },
  snare: { label: "Snare", short: "SN", color: "#f43f5e", row: 8 },
  kick: { label: "Kick", short: "KK", color: "#22c55e", row: 9 },
  other: { label: "Other", short: "OT", color: "#94a3b8", row: 10 },
};

export const PRESET_LABELS: Record<DrumMapPreset, string> = {
  addictiveDrums2: "Addictive Drums 2",
  superiorDrummer3: "Superior Drummer 3",
  gmStandard: "GM Standard",
};

export interface MidiNoteEvent {
  tick: number;
  timeMs: number;
  note: number;
  velocity: number;
  lane: DrumLane;
  bar: number;
  beatInBar: number;
}

export interface BarInfo {
  barNumber: number;
  startMs: number;
  endMs: number;
  bpm: number;
  numerator: number;
  denominator: number;
}

export interface LaneCount {
  lane: DrumLane;
  count: number;
}

export interface MidiTrackSummary {
  fileName: string;
  suggestedPreset: DrumMapPreset;
  activePreset: DrumMapPreset;
  totalBars: number;
  durationMs: number;
  initialBpm: number;
  minBpm: number;
  maxBpm: number;
  bars: BarInfo[];
  events: MidiNoteEvent[];
  laneCounts: LaneCount[];
  unmappedNotes: number[];
}

export interface TakeConfig {
  drumMapPreset: DrumMapPreset;
  targetLanes: DrumLane[];
  minVelocity: number;
  toleranceMs: number;
  startBar: number;
  endBar: number;
  countInBars: number;
  loopEnabled: boolean;
  speedRatio: number;
  drumsVolume: number;
  metronomeVolume: number;
  metronomeMode: MetronomeMode;
  clickTimbre: ClickTimbre;
  noiseFloorDb: number;
  detectorSensitivity: number;
}

export interface HitResult {
  index: number;
  targetMs: number;
  bar: number;
  beatInBar: number;
  primaryLane: DrumLane;
  lanes: DrumLane[];
  midiVelocity: number;
  bpm: number;
  loopIteration: number;
  detectedMs: number | null;
  deltaMs: number | null;
  isHit: boolean;
  isMissed: boolean;
  attackPeakDb: number | null;
  shortRmsDb: number | null;
  fluxStrength: number | null;
}

export interface ExtraHit {
  timeMs: number;
  bar: number;
  attackPeakDb: number;
  shortRmsDb: number;
  fluxStrength: number;
}

export interface LaneStats {
  lane: DrumLane;
  total: number;
  hits: number;
  missed: number;
  hitRate: number;
  meanOffsetMs: number;
  stdDevMs: number;
}

export interface TakeReport {
  id: number | null;
  startedAt: string;
  trackName: string;
  preset: DrumMapPreset;
  startBar: number;
  endBar: number;
  speedRatio: number;
  toleranceMs: number;
  totalTargets: number;
  hits: number;
  missed: number;
  extraHitsCount: number;
  hitRate: number;
  meanOffsetMs: number;
  stdDevMs: number;
  earlyPct: number;
  latePct: number;
  byLane: LaneStats[];
  events: HitResult[];
  extraHits: ExtraHit[];
}

export interface TakeSummary {
  id: number;
  startedAt: string;
  trackName: string;
  startBar: number;
  endBar: number;
  speedRatio: number;
  toleranceMs: number;
  hitRate: number;
  meanOffsetMs: number;
  stdDevMs: number;
  totalTargets: number;
  missed: number;
  extraHitsCount: number;
}

export interface WaveformSlice {
  targetMs: number;
  detectedMs: number | null;
  toleranceMs: number;
  windowMs: number;
  peaks: number[];
}

export interface InputDeviceInfo {
  name: string;
  channels: number;
  sampleRate: number;
}

export interface OutputDeviceInfo {
  name: string;
  sampleRate: number;
}

export interface AudioDevicesInfo {
  inputs: InputDeviceInfo[];
  outputs: OutputDeviceInfo[];
  defaultInput: string | null;
  defaultOutput: string | null;
}

export interface TakeProgressPayload {
  isCountIn: boolean;
  bar: number;
  beatInBar: number;
  beatsPerBar: number;
  bpm: number;
  loopIteration: number;
  sectionTimeMs: number;
  sectionDurationMs: number;
}

export interface LiveTakeHitPayload {
  bar: number;
  primaryLane: DrumLane;
  deltaMs: number | null;
  isHit: boolean;
  isMissed: boolean;
  rollingHitRate: number;
  rollingCount: number;
}

export interface CalibrationResult {
  latencyMs: number;
  matchedTaps: number;
}

export interface LoopbackCalibrationResult {
  latencyMs: number;
  jitterMs: number;
  matchedPulses: number;
  totalPulses: number;
  snrDb: number;
}

export interface TunerHitPayload {
  beatNum: number;
  deltaMs: number | null;
  rawDeltaMs: number | null;
  rollingMeanMs: number | null;
  jitterMs: number | null;
  matchedCount: number;
  isMissed: boolean;
  currentLatencyMs: number;
}

export interface StreamEndpointDiag {
  deviceName: string;
  sampleRate: number;
  channels: number;
  sampleFormat: string;
  requestedBufferFrames: number | null;
  steadyChunkFrames: number;
  steadyBufferMs: number;
}

export interface AudioStreamDiagnostics {
  hostName: string;
  context: string;
  recordedAt: string;
  input: StreamEndpointDiag;
  output: StreamEndpointDiag;
  streamOffsetMs: number;
  appliedLatencyMs: number;
  effectiveLatencyMs: number;
}
