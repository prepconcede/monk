import React, { useRef, useState } from "react";
import {
  AudioDevicesInfo,
  ClickTimbre,
  DrumLane,
  DrumMapPreset,
  LANE_META,
  MetronomeMode,
  MidiTrackSummary,
  PRESET_LABELS,
  TakeConfig,
} from "../types";
import { DrumTimeline } from "./DrumTimeline";

interface TrackSetupViewProps {
  track: MidiTrackSummary | null;
  config: TakeConfig;
  devices: AudioDevicesInfo | null;
  inputDevice: string;
  outputDevice: string;
  channelIndex: number;
  bufferSizeFrames: number | null;
  latencyMs: number;
  inputLevel: number;
  error: string | null;
  onLoadMidiFile: (fileName: string, bytes: number[]) => void;
  onChangePreset: (preset: DrumMapPreset) => void;
  onChangeConfig: (patch: Partial<TakeConfig>) => void;
  onChangeInputDevice: (name: string) => void;
  onChangeOutputDevice: (name: string) => void;
  onChangeChannel: (ch: number) => void;
  onChangeBufferSize: (frames: number | null) => void;
  onOpenCalibration: () => void;
  onStartTake: () => void;
}

const CLICK_TIMBRES: { id: ClickTimbre; label: string }[] = [
  { id: "woodblock", label: "Woodblock" },
  { id: "sine", label: "Sine" },
  { id: "rimshot", label: "Rimshot" },
  { id: "hiHat", label: "Hi-Hat" },
];

const METRONOME_MODES: { id: MetronomeMode; label: string }[] = [
  { id: "allBeats", label: "Все доли" },
  { id: "downbeatsOnly", label: "Только 1-я" },
  { id: "countInOnly", label: "Только отсчёт" },
  { id: "off", label: "Выкл" },
];

export const TrackSetupView: React.FC<TrackSetupViewProps> = ({
  track,
  config,
  devices,
  inputDevice,
  outputDevice,
  channelIndex,
  bufferSizeFrames,
  latencyMs,
  inputLevel,
  error,
  onLoadMidiFile,
  onChangePreset,
  onChangeConfig,
  onChangeInputDevice,
  onChangeOutputDevice,
  onChangeChannel,
  onChangeBufferSize,
  onOpenCalibration,
  onStartTake,
}) => {
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const handleFile = async (file: File) => {
    const buf = await file.arrayBuffer();
    onLoadMidiFile(file.name, Array.from(new Uint8Array(buf)));
  };

  const toggleLane = (lane: DrumLane) => {
    const exists = config.targetLanes.includes(lane);
    const next = exists
      ? config.targetLanes.filter((l) => l !== lane)
      : [...config.targetLanes, lane];
    if (next.length > 0) {
      onChangeConfig({ targetLanes: next });
    }
  };

  const currentInput = devices?.inputs.find((d) => d.name === inputDevice);
  const channelCount = currentInput?.channels ?? 2;

  return (
    <div className="stack">
      {error && <div className="error-banner">{error}</div>}

      {/* MIDI Dropzone / Track Header */}
      <div className="card">
        <div className="row-between" style={{ marginBottom: track ? 12 : 0 }}>
          <div className="card-title" style={{ marginBottom: 0 }}>
            1. MIDI-партия барабанов
          </div>
          {track && (
            <button
              className="btn btn-secondary"
              style={{ padding: "5px 11px", fontSize: 12 }}
              onClick={() => fileInputRef.current?.click()}
            >
              Загрузить другой .mid
            </button>
          )}
        </div>

        <input
          ref={fileInputRef}
          type="file"
          accept=".mid,.midi"
          style={{ display: "none" }}
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) handleFile(f);
            e.target.value = "";
          }}
        />

        {!track ? (
          <div
            className={`dropzone ${dragOver ? "dragover" : ""}`}
            onClick={() => fileInputRef.current?.click()}
            onDragOver={(e) => {
              e.preventDefault();
              setDragOver(true);
            }}
            onDragLeave={() => setDragOver(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragOver(false);
              const f = e.dataTransfer.files?.[0];
              if (f) handleFile(f);
            }}
          >
            <div style={{ fontSize: 15, fontWeight: 600, color: "var(--shiba-cream)", marginBottom: 6 }}>
              Перетащи .mid файл барабанов сюда или нажми для выбора
            </div>
            <div style={{ fontSize: 12.5, color: "var(--muted)" }}>
              Поддерживаются экспорты из Addictive Drums 2, Superior Drummer 3, Guitar Pro и REAPER (со сменами темпа и размеров)
            </div>
          </div>
        ) : (
          <div className="stack" style={{ gap: 12 }}>
            <div className="row-between" style={{ flexWrap: "wrap" }}>
              <div className="row" style={{ flexWrap: "wrap" }}>
                <strong style={{ fontSize: 15, color: "var(--shiba-cream)" }}>{track.fileName}</strong>
                <span className="badge warm">
                  {track.minBpm === track.maxBpm
                    ? `${track.initialBpm} BPM`
                    : `${track.minBpm}–${track.maxBpm} BPM`}
                </span>
                <span className="badge">{track.totalBars} тактов</span>
                <span className="badge">{track.events.length} ударов</span>
              </div>

              <div className="row" style={{ gap: 6 }}>
                <span style={{ fontSize: 11.5, color: "var(--muted)" }}>Drum Map:</span>
                {(["addictiveDrums2", "superiorDrummer3", "gmStandard"] as DrumMapPreset[]).map((p) => (
                  <button
                    key={p}
                    className={`pill ${track.activePreset === p ? "active" : ""}`}
                    style={{ padding: "4px 10px", fontSize: 11.5 }}
                    onClick={() => onChangePreset(p)}
                  >
                    {PRESET_LABELS[p]}
                    {track.suggestedPreset === p ? " ★" : ""}
                  </button>
                ))}
              </div>
            </div>

            {/* Drum Timeline with clickable A-B range */}
            <DrumTimeline
              track={track}
              targetLanes={config.targetLanes}
              startBar={config.startBar}
              endBar={config.endBar}
              onSelectBarRange={(s, e) => onChangeConfig({ startBar: s, endBar: e })}
            />
            <div style={{ fontSize: 11.5, color: "var(--muted)" }}>
              Подсказка: кликай по номерам тактов (или Shift+клик) прямо на таймлайне, чтобы задать диапазон A–B.
            </div>
          </div>
        )}
      </div>

      {track && (
        <>
          {/* Target Lanes & A-B Looper */}
          <div className="grid-2">
            <div className="card stack">
              <div className="row-between">
                <div className="card-title" style={{ marginBottom: 0 }}>
                  2. Цели анализа (Lock-In)
                </div>
                <div className="row" style={{ gap: 6 }}>
                  <button
                    className="pill"
                    style={{ padding: "3px 8px", fontSize: 11 }}
                    onClick={() => onChangeConfig({ targetLanes: ["kick"] })}
                  >
                    Kick
                  </button>
                  <button
                    className="pill"
                    style={{ padding: "3px 8px", fontSize: 11 }}
                    onClick={() => onChangeConfig({ targetLanes: ["kick", "snare"] })}
                  >
                    Kick + Snare
                  </button>
                  <button
                    className="pill"
                    style={{ padding: "3px 8px", fontSize: 11 }}
                    onClick={() => onChangeConfig({ targetLanes: track.laneCounts.map((l) => l.lane) })}
                  >
                    Все
                  </button>
                </div>
              </div>

              <div className="pill-group">
                {track.laneCounts.map(({ lane, count }) => {
                  const active = config.targetLanes.includes(lane);
                  return (
                    <button
                      key={lane}
                      className={`pill ${active ? "active" : ""}`}
                      style={
                        active
                          ? { borderColor: LANE_META[lane].color, color: "var(--text)" }
                          : undefined
                      }
                      onClick={() => toggleLane(lane)}
                    >
                      <span
                        style={{
                          display: "inline-block",
                          width: 8,
                          height: 8,
                          borderRadius: 99,
                          background: LANE_META[lane].color,
                          marginRight: 6,
                        }}
                      />
                      {LANE_META[lane].label} ({count})
                    </button>
                  );
                })}
              </div>

              <div className="field">
                <div className="row-between">
                  <label>Допуск попадания (pocket)</label>
                  <span className="mono" style={{ color: "var(--accent)", fontSize: 13 }}>
                    ±{config.toleranceMs} мс
                  </span>
                </div>
                <input
                  type="range"
                  min={4}
                  max={30}
                  step={1}
                  value={config.toleranceMs}
                  onChange={(e) => onChangeConfig({ toleranceMs: Number(e.target.value) })}
                />
              </div>
            </div>

            <div className="card stack">
              <div className="card-title" style={{ marginBottom: 0 }}>
                3. Секция A–B, лупер и темп
              </div>

              <div className="row" style={{ gap: 10 }}>
                <div className="field" style={{ flex: 1 }}>
                  <label>От такта A</label>
                  <input
                    type="number"
                    min={1}
                    max={track.totalBars}
                    value={config.startBar}
                    onChange={(e) => {
                      const v = Math.max(1, Math.min(track.totalBars, Number(e.target.value) || 1));
                      onChangeConfig({ startBar: v, endBar: Math.max(v, config.endBar) });
                    }}
                  />
                </div>
                <div className="field" style={{ flex: 1 }}>
                  <label>До такта B</label>
                  <input
                    type="number"
                    min={config.startBar}
                    max={track.totalBars}
                    value={config.endBar}
                    onChange={(e) => {
                      const v = Math.max(config.startBar, Math.min(track.totalBars, Number(e.target.value) || track.totalBars));
                      onChangeConfig({ endBar: v });
                    }}
                  />
                </div>
                <div className="field" style={{ width: 96 }}>
                  <label>Отсчёт</label>
                  <select
                    value={config.countInBars}
                    onChange={(e) => onChangeConfig({ countInBars: Number(e.target.value) })}
                  >
                    <option value={0}>0 такт.</option>
                    <option value={1}>1 такт</option>
                    <option value={2}>2 такта</option>
                  </select>
                </div>
              </div>

              <div className="row-between">
                <label className="row" style={{ cursor: "pointer", fontSize: 13 }}>
                  <input
                    type="checkbox"
                    checked={config.loopEnabled}
                    onChange={(e) => onChangeConfig({ loopEnabled: e.target.checked })}
                  />
                  Зациклить секцию A–B (до нажатия Стоп)
                </label>
              </div>

              <div className="field">
                <div className="row-between">
                  <label>Скорость воспроизведения</label>
                  <span className="mono" style={{ fontSize: 13, color: "var(--shiba-cream)" }}>
                    {Math.round(config.speedRatio * 100)}% ({Math.round(track.initialBpm * config.speedRatio)} BPM)
                  </span>
                </div>
                <input
                  type="range"
                  min={50}
                  max={125}
                  step={5}
                  value={Math.round(config.speedRatio * 100)}
                  onChange={(e) => onChangeConfig({ speedRatio: Number(e.target.value) / 100 })}
                />
              </div>
            </div>
          </div>

          {/* Mixer & Metronome + Audio Setup */}
          <div className="grid-2">
            <div className="card stack">
              <div className="card-title" style={{ marginBottom: 0 }}>
                4. Микшер и метроном
              </div>
              <div className="field">
                <div className="row-between">
                  <label>Громкость барабанов (WAV-кит)</label>
                  <span className="mono" style={{ fontSize: 12 }}>{Math.round(config.drumsVolume * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={120}
                  step={5}
                  value={Math.round(config.drumsVolume * 100)}
                  onChange={(e) => onChangeConfig({ drumsVolume: Number(e.target.value) / 100 })}
                />
              </div>
              <div className="field">
                <div className="row-between">
                  <label>Громкость метронома</label>
                  <span className="mono" style={{ fontSize: 12 }}>{Math.round(config.metronomeVolume * 100)}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={120}
                  step={5}
                  value={Math.round(config.metronomeVolume * 100)}
                  onChange={(e) => onChangeConfig({ metronomeVolume: Number(e.target.value) / 100 })}
                />
              </div>
              <div className="pill-group">
                {METRONOME_MODES.map((m) => (
                  <button
                    key={m.id}
                    className={`pill ${config.metronomeMode === m.id ? "active" : ""}`}
                    style={{ padding: "4px 10px", fontSize: 12 }}
                    onClick={() => onChangeConfig({ metronomeMode: m.id })}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
              <div className="pill-group">
                {CLICK_TIMBRES.map((t) => (
                  <button
                    key={t.id}
                    className={`pill ${config.clickTimbre === t.id ? "active" : ""}`}
                    style={{ padding: "4px 10px", fontSize: 12 }}
                    onClick={() => onChangeConfig({ clickTimbre: t.id })}
                  >
                    {t.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="card stack">
              <div className="row-between">
                <div className="card-title" style={{ marginBottom: 0 }}>
                  5. Аудио и калибровка
                </div>
                <button className="btn btn-secondary" style={{ padding: "5px 11px", fontSize: 12 }} onClick={onOpenCalibration}>
                  Задержка: {latencyMs >= 0 ? `+${latencyMs.toFixed(1)}` : latencyMs.toFixed(1)} мс
                </button>
              </div>

              <div className="field">
                <label>Вход (DI гитары / микрофон)</label>
                <div className="row">
                  <select value={inputDevice} onChange={(e) => onChangeInputDevice(e.target.value)}>
                    {(devices?.inputs ?? []).map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name} ({d.sampleRate} Hz)
                      </option>
                    ))}
                  </select>
                  <select
                    style={{ width: 92 }}
                    value={channelIndex}
                    onChange={(e) => onChangeChannel(Number(e.target.value))}
                  >
                    {Array.from({ length: Math.max(1, channelCount) }, (_, i) => (
                      <option key={i} value={i}>
                        Ch {i + 1}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="field">
                <label>Выход (наушники / мониторы)</label>
                <div className="row">
                  <select value={outputDevice} onChange={(e) => onChangeOutputDevice(e.target.value)}>
                    {(devices?.outputs ?? []).map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name} ({d.sampleRate} Hz)
                      </option>
                    ))}
                  </select>
                  <select
                    style={{ width: 104 }}
                    value={bufferSizeFrames ?? ""}
                    onChange={(e) => onChangeBufferSize(e.target.value ? Number(e.target.value) : null)}
                  >
                    <option value="">Auto buf</option>
                    <option value="128">128 f</option>
                    <option value="256">256 f</option>
                    <option value="512">512 f</option>
                    <option value="1024">1024 f</option>
                  </select>
                </div>
              </div>

              <div className="row">
                <span style={{ fontSize: 11.5, color: "var(--muted)", width: 42 }}>Вход:</span>
                <div className="vu-track">
                  <div className="vu-fill" style={{ width: `${Math.min(100, Math.round(inputLevel * 180))}%` }} />
                </div>
              </div>
            </div>
          </div>

          <button
            className="btn btn-primary"
            style={{ padding: "14px 20px", fontSize: 16, width: "100%" }}
            onClick={onStartTake}
          >
            Начать запись тейка (Такты {config.startBar}–{config.endBar}
            {config.loopEnabled ? " · Луп" : ""})
          </button>
        </>
      )}
    </div>
  );
};
