import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AudioDevicesInfo,
  DrumMapPreset,
  LiveTakeHitPayload,
  MidiTrackSummary,
  TakeConfig,
  TakeProgressPayload,
  TakeReport,
  TakeSummary,
} from "./types";
import { TrackSetupView } from "./components/TrackSetupView";
import { LivePlayView } from "./components/LivePlayView";
import { ResultsView } from "./components/ResultsView";
import { HistoryView } from "./components/HistoryView";
import { CalibrationModal } from "./components/CalibrationModal";

type Tab = "setup" | "results" | "history";

const DEFAULT_CONFIG: TakeConfig = {
  drumMapPreset: "superiorDrummer3",
  targetLanes: ["kick", "snare"],
  minVelocity: 25,
  toleranceMs: 12,
  startBar: 1,
  endBar: 8,
  countInBars: 1,
  loopEnabled: false,
  speedRatio: 1.0,
  drumsVolume: 0.85,
  metronomeVolume: 0.45,
  metronomeMode: "allBeats",
  clickTimbre: "woodblock",
  noiseFloorDb: -48,
  detectorSensitivity: 1.8,
};

export default function App() {
  const [tab, setTab] = useState<Tab>("setup");
  const [isPlaying, setIsPlaying] = useState(false);
  const [track, setTrack] = useState<MidiTrackSummary | null>(null);
  const [config, setConfig] = useState<TakeConfig>(DEFAULT_CONFIG);
  const [devices, setDevices] = useState<AudioDevicesInfo | null>(null);
  const [inputDevice, setInputDevice] = useState("");
  const [outputDevice, setOutputDevice] = useState("");
  const [channelIndex, setChannelIndex] = useState(0);
  const [bufferSizeFrames, setBufferSizeFrames] = useState<number | null>(null);
  const [latencyMs, setLatencyMs] = useState(0);
  const [inputLevel, setInputLevel] = useState(0);
  const [showCalibration, setShowCalibration] = useState(false);

  const [progress, setProgress] = useState<TakeProgressPayload | null>(null);
  const [lastHit, setLastHit] = useState<LiveTakeHitPayload | null>(null);
  const [report, setReport] = useState<TakeReport | null>(null);
  const [history, setHistory] = useState<TakeSummary[]>([]);
  const [error, setError] = useState<string | null>(null);

  const refreshHistory = () => {
    invoke<TakeSummary[]>("list_takes")
      .then(setHistory)
      .catch(() => {});
  };

  useEffect(() => {
    invoke<AudioDevicesInfo>("list_audio_devices")
      .then((info) => {
        setDevices(info);
        setInputDevice(info.defaultInput ?? info.inputs[0]?.name ?? "");
        setOutputDevice(info.defaultOutput ?? info.outputs[0]?.name ?? "");
      })
      .catch((e) => setError(String(e)));

    invoke<MidiTrackSummary | null>("get_loaded_midi")
      .then((m) => m && setTrack(m))
      .catch(() => {});

    refreshHistory();
  }, []);

  // Load saved calibration when devices change
  useEffect(() => {
    if (!inputDevice || !outputDevice) return;
    invoke<number | null>("get_calibration", { inputDevice, outputDevice })
      .then((val) => setLatencyMs(val ?? 0))
      .catch(() => {});
  }, [inputDevice, outputDevice]);

  // Input VU monitor while on setup tab and not recording/calibrating
  useEffect(() => {
    if (tab !== "setup" || isPlaying || showCalibration || !inputDevice) {
      invoke("stop_input_monitor").catch(() => {});
      return;
    }
    invoke("start_input_monitor", { inputDevice, channelIndex }).catch(() => {});
    const id = window.setInterval(() => {
      invoke<number>("get_input_level")
        .then(setInputLevel)
        .catch(() => {});
    }, 60);
    return () => {
      window.clearInterval(id);
      invoke("stop_input_monitor").catch(() => {});
    };
  }, [tab, isPlaying, showCalibration, inputDevice, channelIndex]);

  // Poll VU meter during live play
  useEffect(() => {
    if (!isPlaying) return;
    const id = window.setInterval(() => {
      invoke<number>("get_input_level")
        .then(setInputLevel)
        .catch(() => {});
    }, 60);
    return () => window.clearInterval(id);
  }, [isPlaying]);

  // Listen to backend take events
  useEffect(() => {
    const u1 = listen<TakeProgressPayload>("take:progress", (ev) => setProgress(ev.payload));
    const u2 = listen<LiveTakeHitPayload>("take:live-hit", (ev) => setLastHit(ev.payload));
    const u3 = listen<TakeReport>("take:complete", (ev) => {
      setIsPlaying(false);
      setReport(ev.payload);
      setTab("results");
      refreshHistory();
    });
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
      u3.then((f) => f());
    };
  }, []);

  const handleLoadMidi = async (fileName: string, bytes: number[]) => {
    setError(null);
    try {
      const summary = await invoke<MidiTrackSummary>("load_midi_bytes", {
        fileName,
        bytes,
        preset: null,
      });
      setTrack(summary);
      const presentLanes = summary.laneCounts.map((l) => l.lane);
      const defaultTargets = presentLanes.filter((l) => l === "kick" || l === "snare");
      setConfig((prev) => ({
        ...prev,
        drumMapPreset: summary.activePreset,
        startBar: 1,
        endBar: Math.min(summary.totalBars, 8),
        targetLanes: defaultTargets.length > 0 ? defaultTargets : presentLanes.slice(0, 2),
      }));
    } catch (e) {
      setError(String(e));
    }
  };

  const handleChangePreset = async (preset: DrumMapPreset) => {
    setError(null);
    try {
      const summary = await invoke<MidiTrackSummary>("set_midi_preset", { preset });
      setTrack(summary);
      setConfig((prev) => ({ ...prev, drumMapPreset: preset }));
    } catch (e) {
      setError(String(e));
    }
  };

  const handleStartTake = async () => {
    setError(null);
    setProgress(null);
    setLastHit(null);
    try {
      await invoke("start_take", {
        config,
        inputDevice: inputDevice || null,
        outputDevice: outputDevice || null,
        channelIndex,
        bufferSizeFrames,
        latencyOffsetMs: latencyMs,
      });
      setIsPlaying(true);
    } catch (e) {
      setError(String(e));
    }
  };

  const handleStopTake = () => {
    invoke("stop_take").catch(() => {});
  };

  const handleOpenHistoryTake = async (takeId: number) => {
    try {
      const r = await invoke<TakeReport>("get_take_report", { takeId });
      setReport(r);
      setTab("results");
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <img src="/monk-icon.png" alt="Monk" className="brand-icon" />
          <div className="brand-text">
            <span className="brand-title">MONK</span>
            <span className="brand-tagline">MIDI DRUM LOCK-IN</span>
          </div>
        </div>

        {!isPlaying && (
          <nav className="nav-tabs">
            <button className={`nav-tab ${tab === "setup" ? "active" : ""}`} onClick={() => setTab("setup")}>
              Трек
            </button>
            <button
              className={`nav-tab ${tab === "results" ? "active" : ""}`}
              disabled={!report}
              onClick={() => setTab("results")}
            >
              Итоги
            </button>
            <button className={`nav-tab ${tab === "history" ? "active" : ""}`} onClick={() => setTab("history")}>
              История
            </button>
          </nav>
        )}

        <button className="badge warm" style={{ cursor: "pointer" }} onClick={() => !isPlaying && setShowCalibration(true)}>
          {latencyMs >= 0 ? `+${latencyMs.toFixed(1)}` : latencyMs.toFixed(1)} мс
        </button>
      </header>

      {isPlaying && track ? (
        <LivePlayView
          track={track}
          config={config}
          progress={progress}
          lastHit={lastHit}
          inputLevel={inputLevel}
          onStop={handleStopTake}
        />
      ) : tab === "setup" ? (
        <TrackSetupView
          track={track}
          config={config}
          devices={devices}
          inputDevice={inputDevice}
          outputDevice={outputDevice}
          channelIndex={channelIndex}
          bufferSizeFrames={bufferSizeFrames}
          latencyMs={latencyMs}
          inputLevel={inputLevel}
          error={error}
          onLoadMidiFile={handleLoadMidi}
          onChangePreset={handleChangePreset}
          onChangeConfig={(patch) => setConfig((prev) => ({ ...prev, ...patch }))}
          onChangeInputDevice={setInputDevice}
          onChangeOutputDevice={setOutputDevice}
          onChangeChannel={setChannelIndex}
          onChangeBufferSize={setBufferSizeFrames}
          onOpenCalibration={() => setShowCalibration(true)}
          onStartTake={handleStartTake}
        />
      ) : tab === "results" && report ? (
        <ResultsView
          report={report}
          outputDevice={outputDevice}
          onUpdateReport={setReport}
          onRepeat={handleStartTake}
          onBackToSetup={() => setTab("setup")}
        />
      ) : (
        <HistoryView
          takes={history}
          onOpenTake={handleOpenHistoryTake}
          onDeleteTake={async (id) => {
            await invoke("delete_take", { takeId: id }).catch(() => {});
            refreshHistory();
          }}
          onClearAll={async () => {
            await invoke("clear_takes").catch(() => {});
            refreshHistory();
          }}
        />
      )}

      {showCalibration && (
        <CalibrationModal
          inputDevice={inputDevice}
          outputDevice={outputDevice}
          channelIndex={channelIndex}
          bufferSizeFrames={bufferSizeFrames}
          clickTimbre={config.clickTimbre}
          noiseFloorDb={config.noiseFloorDb}
          detectorSensitivity={config.detectorSensitivity}
          currentLatencyMs={latencyMs}
          onSave={setLatencyMs}
          onClose={() => setShowCalibration(false)}
        />
      )}
    </div>
  );
}
