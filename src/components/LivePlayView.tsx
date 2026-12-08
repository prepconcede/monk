import React, { useEffect } from "react";
import {
  LANE_META,
  LiveTakeHitPayload,
  MidiTrackSummary,
  TakeConfig,
  TakeProgressPayload,
} from "../types";
import { DrumTimeline } from "./DrumTimeline";

interface LivePlayViewProps {
  track: MidiTrackSummary;
  config: TakeConfig;
  progress: TakeProgressPayload | null;
  lastHit: LiveTakeHitPayload | null;
  inputLevel: number;
  onStop: () => void;
}

export const LivePlayView: React.FC<LivePlayViewProps> = ({
  track,
  config,
  progress,
  lastHit,
  inputLevel,
  onStop,
}) => {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code === "Space" || e.code === "Escape") {
        e.preventDefault();
        onStop();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onStop]);

  const isCountIn = progress?.isCountIn ?? true;

  return (
    <div className="stack">
      <div className="card stack" style={{ alignItems: "center", textAlign: "center", padding: "26px 22px" }}>
        <div className="row" style={{ gap: 10 }}>
          <span className={`badge ${isCountIn ? "warm" : "green"}`}>
            {isCountIn ? "ОТСЧЁТ (COUNT-IN)" : config.loopEnabled ? `ЛУП #${(progress?.loopIteration ?? 0) + 1}` : "ЗАПИСЬ ТЕЙКА"}
          </span>
          <span className="badge">{Math.round(progress?.bpm ?? track.initialBpm * config.speedRatio)} BPM</span>
          <span className="badge">
            Такт {progress?.bar ?? config.startBar} · Доля {(progress?.beatInBar ?? 0) + 1}/{progress?.beatsPerBar ?? 4}
          </span>
        </div>

        {/* Beat dots */}
        <div className="row" style={{ gap: 12, margin: "8px 0" }}>
          {Array.from({ length: progress?.beatsPerBar ?? 4 }, (_, i) => {
            const active = (progress?.beatInBar ?? -1) === i;
            return (
              <div
                key={i}
                style={{
                  width: i === 0 ? 22 : 16,
                  height: i === 0 ? 22 : 16,
                  borderRadius: 99,
                  background: active ? (isCountIn ? "var(--amber)" : "var(--accent)") : "var(--surface-2)",
                  border: "1px solid var(--border)",
                  transition: "transform 0.06s ease",
                  transform: active ? "scale(1.2)" : "scale(1)",
                }}
              />
            );
          })}
        </div>

        {/* Live hit feedback */}
        <div style={{ minHeight: 54, display: "flex", flexDirection: "column", justifyContent: "center", gap: 4 }}>
          {lastHit ? (
            <>
              <div
                className="mono"
                style={{
                  fontSize: 28,
                  fontWeight: 700,
                  color: lastHit.isHit ? "var(--accent)" : "var(--rose)",
                }}
              >
                {lastHit.isMissed || lastHit.deltaMs === null
                  ? "ПРОПУСК"
                  : `${lastHit.deltaMs > 0 ? "+" : ""}${lastHit.deltaMs.toFixed(1)} мс`}
              </div>
              <div style={{ fontSize: 12.5, color: "var(--muted)" }}>
                {LANE_META[lastHit.primaryLane].label} · Попаданий: {lastHit.rollingHitRate.toFixed(1)}% ({lastHit.rollingCount})
              </div>
            </>
          ) : (
            <div style={{ fontSize: 13.5, color: "var(--muted)" }}>
              {isCountIn ? "Приготовься войти в первую долю..." : "Слушаю атаки..."}
            </div>
          )}
        </div>

        <div className="row" style={{ width: "100%", maxWidth: 420 }}>
          <span style={{ fontSize: 11, color: "var(--muted)" }}>DI</span>
          <div className="vu-track">
            <div className="vu-fill" style={{ width: `${Math.min(100, Math.round(inputLevel * 180))}%` }} />
          </div>
        </div>
      </div>

      {/* Live scrolling drum timeline */}
      <div className="card">
        <DrumTimeline
          track={track}
          targetLanes={config.targetLanes}
          startBar={config.startBar}
          endBar={config.endBar}
          playheadSectionMs={isCountIn ? 0 : (progress?.sectionTimeMs ?? 0)}
          speedRatio={config.speedRatio}
        />
      </div>

      <button className="btn btn-danger" style={{ padding: "12px 20px", fontSize: 15 }} onClick={onStop}>
        Остановить и разобрать тейк (Space / Esc)
      </button>
    </div>
  );
};
