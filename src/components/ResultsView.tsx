import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LANE_META, PRESET_LABELS, TakeReport, WaveformSlice } from "../types";
import { TimingChart } from "./TimingChart";

interface ResultsViewProps {
  report: TakeReport;
  outputDevice: string;
  onUpdateReport: (r: TakeReport) => void;
  onRepeat: () => void;
  onBackToSetup: () => void;
}

export const ResultsView: React.FC<ResultsViewProps> = ({
  report,
  outputDevice,
  onUpdateReport,
  onRepeat,
  onBackToSetup,
}) => {
  const [selectedIdx, setSelectedIdx] = useState<number | null>(null);
  const [hasAudio, setHasAudio] = useState(false);
  const [waveform, setWaveform] = useState<WaveformSlice | null>(null);
  const [tolDraft, setTolDraft] = useState(report.toleranceMs);

  useEffect(() => {
    setTolDraft(report.toleranceMs);
    setSelectedIdx(null);
    setWaveform(null);
    invoke<boolean>("has_take_audio", { takeId: report.id })
      .then(setHasAudio)
      .catch(() => setHasAudio(false));
  }, [report.id, report.startedAt]);

  const selectedHit = selectedIdx !== null ? report.events[selectedIdx] ?? null : null;

  useEffect(() => {
    if (!selectedHit || !hasAudio) {
      setWaveform(null);
      return;
    }
    invoke<WaveformSlice>("get_hit_waveform", {
      targetMs: selectedHit.targetMs,
      detectedMs: selectedHit.detectedMs,
      toleranceMs: report.toleranceMs,
    })
      .then(setWaveform)
      .catch(() => setWaveform(null));
  }, [selectedIdx, hasAudio, report.toleranceMs]);

  const handleToleranceChange = async (nextTol: number) => {
    setTolDraft(nextTol);
    const updated = await invoke<TakeReport>("recalculate_take_report", {
      report,
      newToleranceMs: nextTol,
    }).catch(() => null);
    if (updated) onUpdateReport(updated);
  };

  const playSnippet = (mode: "hit" | "context", speed: number) => {
    if (!selectedHit) return;
    invoke("play_hit_snippet", {
      targetMs: selectedHit.targetMs,
      mode,
      speed,
      outputDevice: outputDevice || null,
    }).catch(() => {});
  };

  return (
    <div className="stack">
      <div className="row-between" style={{ flexWrap: "wrap" }}>
        <div className="row" style={{ flexWrap: "wrap" }}>
          <h2 style={{ fontSize: 18, color: "var(--shiba-cream)" }}>{report.trackName}</h2>
          <span className="badge warm">
            Такты {report.startBar}–{report.endBar} · {Math.round(report.speedRatio * 100)}%
          </span>
          <span className="badge">{PRESET_LABELS[report.preset]}</span>
        </div>
        <div className="row">
          <button className="btn btn-secondary" onClick={onBackToSetup}>
            Настройка трека
          </button>
          <button className="btn btn-primary" onClick={onRepeat}>
            Повторить секцию
          </button>
        </div>
      </div>

      {/* Summary KPIs */}
      <div className="grid-4">
        <div className="kpi">
          <span className="kpi-label">Попаданий</span>
          <span
            className="kpi-value"
            style={{ color: report.hitRate >= 80 ? "var(--accent)" : report.hitRate >= 60 ? "var(--amber)" : "var(--rose)" }}
          >
            {report.hitRate.toFixed(1)}%
          </span>
          <span className="kpi-sub">
            {report.hits} из {report.totalTargets} (пропусков: {report.missed})
          </span>
        </div>

        <div className="kpi">
          <span className="kpi-label">Среднее смещение</span>
          <span className="kpi-value">
            {report.meanOffsetMs > 0 ? `+${report.meanOffsetMs.toFixed(1)}` : report.meanOffsetMs.toFixed(1)} мс
          </span>
          <span className="kpi-sub">
            {report.meanOffsetMs < -1.5 ? "Торопишься" : report.meanOffsetMs > 1.5 ? "Оттягиваешь" : "Ровно в центр"}
          </span>
        </div>

        <div className="kpi">
          <span className="kpi-label">Стабильность (Std Dev)</span>
          <span className="kpi-value">{report.stdDevMs.toFixed(1)} мс</span>
          <span className="kpi-sub">
            Рано {report.earlyPct.toFixed(0)}% · Поздно {report.latePct.toFixed(0)}%
          </span>
        </div>

        <div className="kpi">
          <span className="kpi-label">Лишние атаки</span>
          <span className="kpi-value" style={{ color: report.extraHitsCount > 0 ? "var(--amber)" : "var(--accent)" }}>
            {report.extraHitsCount}
          </span>
          <span className="kpi-sub">Несопоставленных ударов</span>
        </div>
      </div>

      {/* Tolerance slider + Scatter Chart */}
      <div className="card stack">
        <div className="row-between" style={{ flexWrap: "wrap" }}>
          <div className="card-title" style={{ marginBottom: 0 }}>
            График попаданий по ударам
          </div>
          <div className="row" style={{ width: 240 }}>
            <span style={{ fontSize: 12, color: "var(--muted)", whiteSpace: "nowrap" }}>
              Допуск: ±{tolDraft} мс
            </span>
            <input
              type="range"
              min={4}
              max={30}
              step={1}
              value={tolDraft}
              onChange={(e) => handleToleranceChange(Number(e.target.value))}
            />
          </div>
        </div>

        <TimingChart
          events={report.events}
          toleranceMs={report.toleranceMs}
          selectedIndex={selectedIdx}
          onSelectHit={setSelectedIdx}
        />

        {/* Mini-oscilloscope inspector */}
        {selectedHit && (
          <div
            className="stack"
            style={{
              background: "var(--surface-2)",
              border: "1px solid var(--border)",
              borderRadius: 12,
              padding: "12px 14px",
              gap: 10,
            }}
          >
            <div className="row-between" style={{ flexWrap: "wrap" }}>
              <div className="row" style={{ flexWrap: "wrap" }}>
                <strong style={{ color: LANE_META[selectedHit.primaryLane].color }}>
                  {selectedHit.lanes.map((l) => LANE_META[l].label).join(" + ")}
                </strong>
                <span className="badge">Такт {selectedHit.bar}</span>
                <span className="badge">Vel {selectedHit.midiVelocity}</span>
                <span className="badge warm">
                  {selectedHit.deltaMs !== null
                    ? `${selectedHit.deltaMs > 0 ? "+" : ""}${selectedHit.deltaMs.toFixed(1)} мс`
                    : "Пропуск"}
                </span>
                {selectedHit.attackPeakDb !== null && (
                  <span className="badge">
                    Peak {selectedHit.attackPeakDb.toFixed(1)} dB · RMS {selectedHit.shortRmsDb?.toFixed(1)} dB
                  </span>
                )}
              </div>

              {hasAudio && (
                <div className="row" style={{ gap: 6 }}>
                  <button className="btn btn-secondary" style={{ padding: "4px 10px", fontSize: 12 }} onClick={() => playSnippet("hit", 1.0)}>
                    ▶ 1×
                  </button>
                  <button className="btn btn-secondary" style={{ padding: "4px 10px", fontSize: 12 }} onClick={() => playSnippet("hit", 0.5)}>
                    ▶ 0.5×
                  </button>
                  <button className="btn btn-secondary" style={{ padding: "4px 10px", fontSize: 12 }} onClick={() => playSnippet("hit", 0.25)}>
                    ▶ 0.25×
                  </button>
                  <button className="btn btn-secondary" style={{ padding: "4px 10px", fontSize: 12 }} onClick={() => playSnippet("context", 1.0)}>
                    Контекст 2с
                  </button>
                </div>
              )}
            </div>

            {waveform ? (
              <svg viewBox="0 0 640 76" style={{ width: "100%", height: 76, background: "#0b0c10", borderRadius: 8 }}>
                {/* Tolerance band around 0 ms (center = 320) */}
                {(() => {
                  const tolPx = (waveform.toleranceMs / waveform.windowMs) * 320;
                  return (
                    <rect
                      x={320 - tolPx}
                      y={0}
                      width={tolPx * 2}
                      height={76}
                      fill="rgba(34, 197, 94, 0.14)"
                    />
                  );
                })()}
                <line x1={320} y1={0} x2={320} y2={76} stroke="#f59e0b" strokeWidth={1.5} strokeDasharray="3 2" />
                {waveform.peaks.map((p, idx) => {
                  const x = (idx / waveform.peaks.length) * 640;
                  const h = Math.max(1, p * 66);
                  return (
                    <rect
                      key={idx}
                      x={x}
                      y={38 - h / 2}
                      width={Math.max(1.5, 640 / waveform.peaks.length - 0.8)}
                      height={h}
                      fill="#94a3b8"
                      opacity={0.85}
                    />
                  );
                })}
                {selectedHit.deltaMs !== null && (
                  <line
                    x1={320 + (selectedHit.deltaMs / waveform.windowMs) * 320}
                    y1={0}
                    x2={320 + (selectedHit.deltaMs / waveform.windowMs) * 320}
                    y2={76}
                    stroke={selectedHit.isHit ? "#22c55e" : "#f43f5e"}
                    strokeWidth={2}
                  />
                )}
              </svg>
            ) : (
              <div style={{ fontSize: 12, color: "var(--muted)" }}>
                Аудиозапись доступна только для последнего записанного тейка в текущей сессии.
              </div>
            )}
          </div>
        )}
      </div>

      {/* Per-lane breakdown */}
      {report.byLane.length > 0 && (
        <div className="card">
          <div className="card-title">Разбивка по инструментам</div>
          <table className="table">
            <thead>
              <tr>
                <th>Инструмент</th>
                <th>Попаданий</th>
                <th>Среднее</th>
                <th>Std Dev</th>
                <th>Пропуски</th>
              </tr>
            </thead>
            <tbody>
              {report.byLane.map((l) => (
                <tr key={l.lane}>
                  <td style={{ fontWeight: 600, color: LANE_META[l.lane].color }}>
                    {LANE_META[l.lane].label}
                  </td>
                  <td className="mono">
                    {l.hitRate.toFixed(1)}% ({l.hits}/{l.total})
                  </td>
                  <td className="mono">
                    {l.meanOffsetMs > 0 ? `+${l.meanOffsetMs.toFixed(1)}` : l.meanOffsetMs.toFixed(1)} мс
                  </td>
                  <td className="mono">{l.stdDevMs.toFixed(1)} мс</td>
                  <td className="mono">{l.missed}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
};
