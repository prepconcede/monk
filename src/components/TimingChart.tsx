import React, { useEffect, useRef, useState } from "react";
import { HitResult, LANE_META } from "../types";

interface TimingChartProps {
  events: HitResult[];
  toleranceMs: number;
  selectedIndex: number | null;
  onSelectHit: (idx: number) => void;
}

export const TimingChart: React.FC<TimingChartProps> = ({
  events,
  toleranceMs,
  selectedIndex,
  onSelectHit,
}) => {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef({ active: false, startX: 0, scrollLeft: 0, moved: false });
  const zoomLevels = events.length > 250 ? [1, 2, 4, 8, 16] : events.length > 90 ? [1, 2, 4, 8] : [1, 2, 4];
  const [zoom, setZoom] = useState(1);
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    setZoom((prev) => (zoomLevels.includes(prev) ? prev : 1));
  }, [events.length]);

  const basePlotW = 780;
  const plotW = Math.round(basePlotW * zoom);
  const padX = 16;
  const svgW = plotW + padX * 2;
  const height = 220;
  const axisW = 46;
  const padT = 24;
  const padB = 18;
  const plotH = height - padT - padB;

  const maxAbs = Math.max(
    40,
    toleranceMs * 2.2,
    ...events.map((e) => (e.deltaMs !== null ? Math.abs(e.deltaMs) + 6 : 0))
  );
  const yLimit = Math.ceil(maxAbs / 10) * 10;

  const yOf = (ms: number) => {
    const c = Math.max(-yLimit, Math.min(yLimit, ms));
    return padT + ((yLimit - c) / (2 * yLimit)) * plotH;
  };

  const xOf = (idx: number) => {
    if (events.length <= 1) return padX + plotW / 2;
    return padX + (idx / (events.length - 1)) * plotW;
  };

  const tolTop = yOf(toleranceMs);
  const tolBot = yOf(-toleranceMs);
  const yTicks = [-yLimit, -toleranceMs, 0, toleranceMs, yLimit];

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      const idx = zoomLevels.indexOf(zoom);
      const next = Math.max(0, Math.min(zoomLevels.length - 1, idx + (e.deltaY < 0 ? 1 : -1)));
      setZoom(zoomLevels[next]);
      return;
    }
    if (zoom > 1 && Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      const el = scrollRef.current;
      if (el) {
        el.scrollLeft += e.deltaY;
        e.preventDefault();
      }
    }
  };

  return (
    <div className="stack" style={{ gap: 8 }}>
      {events.length > 20 && (
        <div className="row-between" style={{ flexWrap: "wrap" }}>
          <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
            Кликни по точке для разбора в осциллографе · Ctrl+колесо — масштаб
          </span>
          <div className="row" style={{ gap: 4 }}>
            {zoomLevels.map((lvl) => (
              <button
                key={lvl}
                type="button"
                className={`pill ${zoom === lvl ? "active" : ""}`}
                style={{ padding: "2px 8px", fontSize: 11 }}
                onClick={() => setZoom(lvl)}
              >
                {lvl}×
              </button>
            ))}
          </div>
        </div>
      )}

      <div style={{ display: "flex", width: "100%", alignItems: "stretch" }}>
        <svg width={axisW} height={height} viewBox={`0 0 ${axisW} ${height}`} style={{ flexShrink: 0 }}>
          {yTicks.map((val, i) => (
            <text
              key={i}
              x={axisW - 6}
              y={yOf(val) + 4}
              textAnchor="end"
              fill="#8e93a6"
              fontSize="10"
              fontFamily="monospace"
            >
              {val > 0 ? `+${Math.round(val)}` : `${Math.round(val)}`}
            </text>
          ))}
        </svg>

        <div
          ref={scrollRef}
          onWheel={handleWheel}
          onMouseDown={(e) => {
            if (zoom <= 1 || e.button !== 0 || !scrollRef.current) return;
            dragRef.current = {
              active: true,
              startX: e.clientX,
              scrollLeft: scrollRef.current.scrollLeft,
              moved: false,
            };
            setDragging(true);
          }}
          onMouseMove={(e) => {
            if (!dragRef.current.active || !scrollRef.current) return;
            const dx = e.clientX - dragRef.current.startX;
            if (Math.abs(dx) > 4) dragRef.current.moved = true;
            scrollRef.current.scrollLeft = dragRef.current.scrollLeft - dx;
          }}
          onMouseUp={() => {
            dragRef.current.active = false;
            setDragging(false);
          }}
          onMouseLeave={() => {
            dragRef.current.active = false;
            setDragging(false);
          }}
          style={{
            flex: 1,
            minWidth: 0,
            overflowX: zoom > 1 ? "auto" : "hidden",
            cursor: zoom > 1 ? (dragging ? "grabbing" : "grab") : "default",
            userSelect: "none",
          }}
        >
          <svg
            viewBox={`0 0 ${svgW} ${height}`}
            style={{ width: zoom === 1 ? "100%" : `${svgW}px`, height: `${height}px`, display: "block" }}
          >
            {/* Tolerance pocket band */}
            <rect
              x={padX}
              y={tolTop}
              width={plotW}
              height={Math.max(1, tolBot - tolTop)}
              fill="rgba(34, 197, 94, 0.13)"
            />

            {/* Grid lines */}
            {yTicks.map((val, i) => (
              <line
                key={i}
                x1={padX}
                y1={yOf(val)}
                x2={padX + plotW}
                y2={yOf(val)}
                stroke={val === 0 ? "#4b5563" : "#222633"}
                strokeDasharray={val === 0 ? undefined : "3 3"}
              />
            ))}

            {/* Bar dividers */}
            {events.map((ev, i) => {
              if (i === 0 || (ev.bar === events[i - 1].bar && ev.loopIteration === events[i - 1].loopIteration)) {
                return null;
              }
              const x = (xOf(i - 1) + xOf(i)) / 2;
              return (
                <g key={`bar-${i}`}>
                  <line x1={x} y1={padT} x2={x} y2={padT + plotH} stroke="#272b38" strokeDasharray="2 3" />
                  <text x={x + 4} y={padT - 6} fontSize="9.5" fill="#64748b" fontFamily="monospace">
                    Т.{ev.bar}
                  </text>
                </g>
              );
            })}

            <text x={padX + 6} y={padT + 11} fill="#8e93a6" fontSize="10">
              Позже (+)
            </text>
            <text x={padX + 6} y={padT + plotH - 4} fill="#8e93a6" fontSize="10">
              Раньше (-)
            </text>

            {/* Hit markers */}
            {events.map((ev, i) => {
              const x = xOf(i);
              const isSelected = selectedIndex === i;
              const laneColor = LANE_META[ev.primaryLane].color;
              if (ev.isMissed || ev.deltaMs === null) {
                const y = padT + 6;
                return (
                  <g
                    key={i}
                    style={{ cursor: "pointer" }}
                    onClick={() => !dragRef.current.moved && onSelectHit(i)}
                  >
                    <line x1={x - 4} y1={y - 4} x2={x + 4} y2={y + 4} stroke="#f43f5e" strokeWidth={2} />
                    <line x1={x + 4} y1={y - 4} x2={x - 4} y2={y + 4} stroke="#f43f5e" strokeWidth={2} />
                    {isSelected && <circle cx={x} cy={y} r={8} fill="none" stroke="#f7e4c2" strokeWidth={1.5} />}
                    <title>{`Такт ${ev.bar} · ${LANE_META[ev.primaryLane].label} · Пропуск`}</title>
                  </g>
                );
              }
              const y = yOf(ev.deltaMs);
              const fill = ev.isHit ? laneColor : "#f43f5e";
              return (
                <g
                  key={i}
                  style={{ cursor: "pointer" }}
                  onClick={() => !dragRef.current.moved && onSelectHit(i)}
                >
                  <circle
                    cx={x}
                    cy={y}
                    r={isSelected ? 6 : 4.2}
                    fill={fill}
                    stroke={isSelected ? "#f7e4c2" : "#0b0c10"}
                    strokeWidth={isSelected ? 2 : 1}
                  />
                  <title>{`Такт ${ev.bar} · ${LANE_META[ev.primaryLane].label} · ${ev.deltaMs > 0 ? "+" : ""}${ev.deltaMs.toFixed(1)} мс`}</title>
                </g>
              );
            })}
          </svg>
        </div>
      </div>
    </div>
  );
};
