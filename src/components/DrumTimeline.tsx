import React, { useMemo } from "react";
import { DrumLane, LANE_META, MidiTrackSummary } from "../types";

interface DrumTimelineProps {
  track: MidiTrackSummary;
  targetLanes: DrumLane[];
  startBar: number;
  endBar: number;
  /** Optional playhead time relative to startBar (in scaled ms) during live play */
  playheadSectionMs?: number | null;
  speedRatio?: number;
  onSelectBarRange?: (startBar: number, endBar: number) => void;
}

export const DrumTimeline: React.FC<DrumTimelineProps> = ({
  track,
  targetLanes,
  startBar,
  endBar,
  playheadSectionMs = null,
  speedRatio = 1.0,
  onSelectBarRange,
}) => {
  const activeLanes = useMemo(() => {
    const present = new Set(track.events.map((e) => e.lane));
    return (Object.keys(LANE_META) as DrumLane[])
      .filter((l) => present.has(l))
      .sort((a, b) => LANE_META[a].row - LANE_META[b].row);
  }, [track.events]);

  const rowH = 20;
  const headerH = 26;
  const labelW = 46;
  const barW = Math.max(52, Math.min(110, Math.round(760 / Math.max(1, track.bars.length))));
  const plotW = track.bars.length * barW;
  const svgW = labelW + plotW + 10;
  const svgH = headerH + activeLanes.length * rowH + 10;

  const laneY = (lane: DrumLane) => {
    const idx = activeLanes.indexOf(lane);
    return headerH + (idx >= 0 ? idx : 0) * rowH + rowH / 2;
  };

  // Map raw track ms to x coordinate proportionally within each bar
  const msToX = (rawMs: number): number => {
    for (let i = 0; i < track.bars.length; i++) {
      const b = track.bars[i];
      if (rawMs <= b.endMs || i === track.bars.length - 1) {
        const frac = Math.max(0, Math.min(1, (rawMs - b.startMs) / Math.max(1, b.endMs - b.startMs)));
        return labelW + (i + frac) * barW;
      }
    }
    return labelW;
  };

  let playheadX: number | null = null;
  if (playheadSectionMs !== null && track.bars.length > 0) {
    const startBarInfo = track.bars[Math.max(0, startBar - 1)];
    if (startBarInfo) {
      const rawMs = startBarInfo.startMs + playheadSectionMs * speedRatio;
      playheadX = msToX(rawMs);
    }
  }

  const handleBarClick = (barNum: number, shiftKey: boolean) => {
    if (!onSelectBarRange) return;
    if (shiftKey) {
      const lo = Math.min(startBar, barNum);
      const hi = Math.max(startBar, barNum);
      onSelectBarRange(lo, hi);
    } else if (barNum < startBar) {
      onSelectBarRange(barNum, endBar);
    } else if (barNum > endBar) {
      onSelectBarRange(startBar, barNum);
    } else if (barNum === startBar && barNum === endBar) {
      onSelectBarRange(1, track.totalBars);
    } else {
      onSelectBarRange(barNum, barNum);
    }
  };

  const targetSet = useMemo(() => new Set(targetLanes), [targetLanes]);

  return (
    <div style={{ width: "100%", overflowX: "auto", paddingBottom: 4 }}>
      <svg
        width={svgW}
        height={svgH}
        viewBox={`0 0 ${svgW} ${svgH}`}
        style={{ display: "block", minWidth: "100%", background: "#0e1015", borderRadius: 10 }}
      >
        {/* Lane labels & horizontal stripes */}
        {activeLanes.map((lane, idx) => {
          const y = headerH + idx * rowH;
          const isTarget = targetSet.has(lane);
          return (
            <g key={lane}>
              <rect
                x={labelW}
                y={y}
                width={plotW}
                height={rowH}
                fill={idx % 2 === 0 ? "rgba(255,255,255,0.015)" : "transparent"}
              />
              <text
                x={labelW - 6}
                y={y + rowH / 2 + 3.5}
                textAnchor="end"
                fontSize="10"
                fontFamily="monospace"
                fontWeight={isTarget ? 700 : 400}
                fill={isTarget ? LANE_META[lane].color : "#64748b"}
              >
                {LANE_META[lane].short}
              </text>
            </g>
          );
        })}

        {/* Bar columns & A-B highlight */}
        {track.bars.map((b, i) => {
          const x = labelW + i * barW;
          const inRange = b.barNumber >= startBar && b.barNumber <= endBar;
          return (
            <g
              key={b.barNumber}
              style={{ cursor: onSelectBarRange ? "pointer" : "default" }}
              onClick={(e) => handleBarClick(b.barNumber, e.shiftKey)}
            >
              {inRange && (
                <rect
                  x={x}
                  y={headerH}
                  width={barW}
                  height={activeLanes.length * rowH}
                  fill="rgba(245, 158, 11, 0.08)"
                />
              )}
              <rect
                x={x}
                y={0}
                width={barW}
                height={headerH}
                fill={inRange ? "rgba(245, 158, 11, 0.16)" : "transparent"}
              />
              <line
                x1={x}
                y1={0}
                x2={x}
                y2={svgH}
                stroke={inRange ? "#475569" : "#222633"}
                strokeWidth={1}
              />
              <text
                x={x + 5}
                y={16}
                fontSize="10"
                fontFamily="monospace"
                fontWeight={inRange ? 700 : 500}
                fill={inRange ? "#f7e4c2" : "#64748b"}
              >
                {b.barNumber}
                {i === 0 || b.numerator !== track.bars[i - 1].numerator
                  ? ` (${b.numerator}/${b.denominator})`
                  : ""}
              </text>
            </g>
          );
        })}

        {/* A-B boundary lines */}
        <line
          x1={labelW + (startBar - 1) * barW}
          y1={0}
          x2={labelW + (startBar - 1) * barW}
          y2={svgH}
          stroke="#f59e0b"
          strokeWidth={2}
        />
        <line
          x1={labelW + endBar * barW}
          y1={0}
          x2={labelW + endBar * barW}
          y2={svgH}
          stroke="#f59e0b"
          strokeWidth={2}
        />

        {/* Drum hit markers */}
        {track.events.map((ev, idx) => {
          const x = msToX(ev.timeMs);
          const y = laneY(ev.lane);
          const inRange = ev.bar >= startBar && ev.bar <= endBar;
          const isTarget = targetSet.has(ev.lane) && inRange;
          const r = isTarget ? 3.5 : 2.3;
          const opacity = isTarget ? 0.95 : inRange ? 0.38 : 0.15;
          return (
            <circle
              key={idx}
              cx={x}
              cy={y}
              r={r}
              fill={LANE_META[ev.lane].color}
              opacity={opacity}
            />
          );
        })}

        {/* Live playhead */}
        {playheadX !== null && (
          <line
            x1={playheadX}
            y1={0}
            x2={playheadX}
            y2={svgH}
            stroke="#f43f5e"
            strokeWidth={2}
          />
        )}
      </svg>
    </div>
  );
};
