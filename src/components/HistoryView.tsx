import React from "react";
import { TakeSummary } from "../types";

interface HistoryViewProps {
  takes: TakeSummary[];
  onOpenTake: (id: number) => void;
  onDeleteTake: (id: number) => void;
  onClearAll: () => void;
}

export const HistoryView: React.FC<HistoryViewProps> = ({
  takes,
  onOpenTake,
  onDeleteTake,
  onClearAll,
}) => {
  return (
    <div className="card stack">
      <div className="row-between">
        <div className="card-title" style={{ marginBottom: 0 }}>
          История тейков ({takes.length})
        </div>
        {takes.length > 0 && (
          <button className="btn btn-danger" style={{ padding: "5px 11px", fontSize: 12 }} onClick={onClearAll}>
            Очистить историю
          </button>
        )}
      </div>

      {takes.length === 0 ? (
        <div style={{ fontSize: 13.5, color: "var(--muted)", padding: "18px 0", textAlign: "center" }}>
          Пока нет сохранённых тейков. Загрузи MIDI-файл барабанов и запиши первый прогон.
        </div>
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th>Трек</th>
              <th>Секция</th>
              <th>Попаданий</th>
              <th>Среднее</th>
              <th>Std Dev</th>
              <th>Лишние</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {takes.map((t) => (
              <tr key={t.id} style={{ cursor: "pointer" }} onClick={() => onOpenTake(t.id)}>
                <td>
                  <div style={{ fontWeight: 600, color: "var(--shiba-cream)" }}>{t.trackName}</div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>
                    {new Date(t.startedAt).toLocaleString("ru-RU")}
                  </div>
                </td>
                <td className="mono">
                  Т.{t.startBar}–{t.endBar} · {Math.round(t.speedRatio * 100)}%
                </td>
                <td className="mono" style={{ color: t.hitRate >= 80 ? "var(--accent)" : "var(--amber)" }}>
                  {t.hitRate.toFixed(1)}% ({t.totalTargets - t.missed}/{t.totalTargets})
                </td>
                <td className="mono">
                  {t.meanOffsetMs > 0 ? `+${t.meanOffsetMs.toFixed(1)}` : t.meanOffsetMs.toFixed(1)} мс
                </td>
                <td className="mono">{t.stdDevMs.toFixed(1)} мс</td>
                <td className="mono">{t.extraHitsCount}</td>
                <td onClick={(e) => e.stopPropagation()}>
                  <button
                    className="btn btn-secondary"
                    style={{ padding: "3px 8px", fontSize: 11.5 }}
                    onClick={() => onDeleteTake(t.id)}
                  >
                    ✕
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
};
