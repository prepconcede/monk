import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AudioStreamDiagnostics,
  CalibrationResult,
  ClickTimbre,
  LoopbackCalibrationResult,
  TunerHitPayload,
} from "../types";

interface CalibrationModalProps {
  inputDevice: string;
  outputDevice: string;
  channelIndex: number;
  bufferSizeFrames: number | null;
  clickTimbre: ClickTimbre;
  noiseFloorDb: number;
  detectorSensitivity: number;
  currentLatencyMs: number;
  onSave: (latencyMs: number) => void;
  onClose: () => void;
}

type CalMode = "loopback" | "tuner" | "tap";
const clampLat = (v: number) => Math.round(Math.max(-50, Math.min(200, v)) * 10) / 10;

export const CalibrationModal: React.FC<CalibrationModalProps> = ({
  inputDevice,
  outputDevice,
  channelIndex,
  bufferSizeFrames,
  clickTimbre,
  noiseFloorDb,
  detectorSensitivity,
  currentLatencyMs,
  onSave,
  onClose,
}) => {
  const [mode, setMode] = useState<CalMode>("loopback");
  const [latency, setLatency] = useState<number>(clampLat(currentLatencyMs));
  const [running, setRunning] = useState(false);
  const [tunerRunning, setTunerRunning] = useState(false);
  const [beatNum, setBeatNum] = useState(0);
  const [tunerHit, setTunerHit] = useState<TunerHitPayload | null>(null);
  const [loopbackStats, setLoopbackStats] = useState<LoopbackCalibrationResult | null>(null);
  const [diag, setDiag] = useState<AudioStreamDiagnostics | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refreshDiag = () => {
    invoke<AudioStreamDiagnostics | null>("get_audio_diagnostics")
      .then(setDiag)
      .catch(() => {});
  };

  useEffect(() => {
    refreshDiag();
    return () => {
      invoke("stop_tuner_calibration").catch(() => {});
    };
  }, []);

  useEffect(() => {
    if (!tunerRunning) return;
    invoke("set_tuner_latency", { latencyMs: latency }).catch(() => {});
  }, [latency, tunerRunning]);

  useEffect(() => {
    const u1 = listen<number>("calibration:beat", (ev) => setBeatNum(ev.payload));
    const u2 = listen<TunerHitPayload>("calibration:tuner-hit", (ev) => setTunerHit(ev.payload));
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
    };
  }, []);

  const stopTuner = async () => {
    if (!tunerRunning) return;
    setTunerRunning(false);
    setBeatNum(0);
    await invoke("stop_tuner_calibration").catch(() => {});
    refreshDiag();
  };

  const runLoopback = async () => {
    await stopTuner();
    setRunning(true);
    setError(null);
    setInfo(null);
    setLoopbackStats(null);
    try {
      const res = await invoke<LoopbackCalibrationResult>("run_loopback_calibration", {
        inputDevice,
        outputDevice,
        channelIndex,
        bufferSizeFrames,
      });
      const val = clampLat(res.latencyMs);
      setLatency(val);
      setLoopbackStats(res);
      setInfo(`Аппаратная задержка сохранена: ${val >= 0 ? "+" : ""}${val.toFixed(1)} мс.`);
      onSave(val);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
      setBeatNum(0);
      refreshDiag();
    }
  };

  const runTap = async () => {
    await stopTuner();
    setRunning(true);
    setError(null);
    setInfo(null);
    try {
      const res = await invoke<CalibrationResult>("run_calibration", {
        inputDevice,
        outputDevice,
        channelIndex,
        bufferSizeFrames,
      });
      const val = clampLat(res.latencyMs);
      setLatency(val);
      setInfo(`Измерено ${val >= 0 ? "+" : ""}${val.toFixed(1)} мс (ударов: ${res.matchedTaps}).`);
      onSave(val);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
      setBeatNum(0);
      refreshDiag();
    }
  };

  const toggleTuner = async () => {
    if (tunerRunning) {
      await stopTuner();
      return;
    }
    setError(null);
    setInfo(null);
    setTunerHit(null);
    try {
      await invoke("start_tuner_calibration", {
        inputDevice: inputDevice || null,
        outputDevice: outputDevice || null,
        channelIndex,
        bufferSizeFrames,
        initialLatencyMs: latency,
        bpm: 100,
        clickTimbre,
        noiseFloorDb,
        detectorSensitivity,
      });
      setTunerRunning(true);
    } catch (e) {
      setError(String(e));
    }
  };

  const handleSave = async () => {
    await stopTuner();
    await invoke("set_calibration", { inputDevice, outputDevice, latencyMs: latency }).catch(() => {});
    onSave(latency);
    onClose();
  };

  return (
    <div className="modal-backdrop" onClick={() => !running && onClose()}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div className="row-between">
          <h3 style={{ fontSize: 16 }}>Калибровка задержки</h3>
          <button className="btn btn-secondary" onClick={onClose} disabled={running}>
            Закрыть
          </button>
        </div>

        <div className="pill-group">
          <button className={`pill ${mode === "loopback" ? "active" : ""}`} onClick={() => setMode("loopback")}>
            Loopback (точно)
          </button>
          <button className={`pill ${mode === "tuner" ? "active" : ""}`} onClick={() => setMode("tuner")}>
            Тюнер (на ходу)
          </button>
          <button className={`pill ${mode === "tap" ? "active" : ""}`} onClick={() => setMode("tap")}>
            По ударам (Tap)
          </button>
        </div>

        {mode === "loopback" && (
          <div className="stack">
            <p style={{ fontSize: 12.5, color: "var(--muted)", lineHeight: 1.5 }}>
              Поднеси наушник к звукоснимателю гитары (или замкни выход на вход кабелем). Прозвучит 8 коротких импульсов.
            </p>
            <button className="btn btn-primary" onClick={runLoopback} disabled={running}>
              {running ? `Импульс ${beatNum} / 8...` : "Запустить Loopback-тест"}
            </button>
            {loopbackStats && (
              <div className="badge green">
                SNR {loopbackStats.snrDb.toFixed(1)} дБ · Jitter {loopbackStats.jitterMs.toFixed(2)} мс ·{" "}
                {loopbackStats.matchedPulses}/{loopbackStats.totalPulses}
              </div>
            )}
          </div>
        )}

        {mode === "tuner" && (
          <div className="stack">
            <p style={{ fontSize: 12.5, color: "var(--muted)", lineHeight: 1.5 }}>
              Играй ровно в клик (100 BPM) и двигай ползунок ниже, пока среднее смещение не станет близко к 0.0 мс.
            </p>
            <div className="row-between">
              <button className={tunerRunning ? "btn btn-danger" : "btn btn-primary"} onClick={toggleTuner}>
                {tunerRunning ? `Стоп (доля ${beatNum})` : "Запустить тюнер"}
              </button>
              {tunerHit && (
                <div className="row" style={{ gap: 12 }}>
                  <span className="mono" style={{ fontSize: 14 }}>
                    Удар: {tunerHit.deltaMs !== null ? `${tunerHit.deltaMs > 0 ? "+" : ""}${tunerHit.deltaMs.toFixed(1)} мс` : "—"}
                  </span>
                  <span className="badge warm">
                    Среднее: {tunerHit.rollingMeanMs !== null ? `${tunerHit.rollingMeanMs > 0 ? "+" : ""}${tunerHit.rollingMeanMs.toFixed(1)} мс` : "—"}
                  </span>
                </div>
              )}
            </div>
          </div>
        )}

        {mode === "tap" && (
          <div className="stack">
            <p style={{ fontSize: 12.5, color: "var(--muted)", lineHeight: 1.5 }}>
              Сыграй 10 ровных ударов под клик 100 BPM (первые 2 удара — для входа в темп).
            </p>
            <button className="btn btn-primary" onClick={runTap} disabled={running}>
              {running ? `Клик ${beatNum} / 10...` : "Запустить Tap-калибровку"}
            </button>
          </div>
        )}

        <div className="field">
          <div className="row-between">
            <label>Компенсация задержки (мс)</label>
            <span className="mono" style={{ fontSize: 14, color: "var(--shiba-cream)" }}>
              {latency >= 0 ? `+${latency.toFixed(1)}` : latency.toFixed(1)} мс
            </span>
          </div>
          <input
            type="range"
            min={-50}
            max={200}
            step={0.5}
            value={latency}
            onChange={(e) => setLatency(clampLat(Number(e.target.value)))}
          />
        </div>

        {error && <div className="error-banner">{error}</div>}
        {info && <div className="info-banner">{info}</div>}

        {diag && (
          <div style={{ fontSize: 11, color: "var(--muted)", fontFamily: "var(--mono)" }}>
            {diag.hostName} · IN {diag.input.steadyChunkFrames}f ({diag.input.steadyBufferMs}ms) · OUT{" "}
            {diag.output.steadyChunkFrames}f ({diag.output.steadyBufferMs}ms) · sync {diag.streamOffsetMs}ms
          </div>
        )}

        <div className="row-between">
          <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
            {inputDevice || "Default IN"} → {outputDevice || "Default OUT"}
          </span>
          <button className="btn btn-primary" onClick={handleSave} disabled={running}>
            Сохранить
          </button>
        </div>
      </div>
    </div>
  );
};
