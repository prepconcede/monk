pub mod analyzer;
pub mod drum_synth;
pub mod live;
pub mod metronome;
pub mod midi;
pub mod models;
pub mod transient;

pub use analyzer::{analyze_take, build_take_report, extract_waveform_slice};
pub use drum_synth::{decode_wav_mono, DrumKit, DrumSynth};
pub use live::{score_live_target, LiveHitResult};
pub use metronome::{ClickLevel, VoiceEngine};
pub use midi::{build_section_plan, map_midi_note, parse_midi_bytes, suggest_preset};
pub use models::*;
pub use transient::{
    detect_onsets, estimate_calibration_latency, estimate_loopback_latency, DetectedOnset,
    LoopbackCalibrationError, LoopbackCalibrationEstimate, TransientDetectorConfig,
};

#[cfg(test)]
mod tests {
    use super::*;
    use midly::{
        Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
    };

    fn make_test_midi(notes: &[(u32, u8, u8)], bpm: u32) -> Vec<u8> {
        let tpq = 480u16;
        let us_per_q = 60_000_000 / bpm;
        let mut track = vec![
            TrackEvent {
                delta: 0.into(),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(us_per_q.into())),
            },
            TrackEvent {
                delta: 0.into(),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
            },
        ];

        let mut sorted = notes.to_vec();
        sorted.sort_by_key(|n| n.0);
        let mut prev_tick = 0u32;
        for (tick, key, vel) in sorted {
            let delta = tick.saturating_sub(prev_tick);
            prev_tick = tick;
            track.push(TrackEvent {
                delta: delta.into(),
                kind: TrackEventKind::Midi {
                    channel: 9.into(),
                    message: MidiMessage::NoteOn {
                        key: key.into(),
                        vel: vel.into(),
                    },
                },
            });
        }
        track.push(TrackEvent {
            delta: 480.into(),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });

        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(tpq.into())),
            tracks: vec![track],
        };
        let mut out = Vec::new();
        smf.write(&mut out).unwrap();
        out
    }

    #[test]
    fn test_ad2_vs_sd3_detection_and_mapping() {
        // AD2: Kick 36, Snare 38, HiHat Closed 49, Crash 77, Tom 69
        let ad2_bytes = make_test_midi(
            &[
                (0, 36, 110),
                (0, 77, 100),
                (240, 49, 80),
                (480, 38, 120),
                (720, 49, 80),
                (960, 36, 110),
                (1200, 69, 95),
            ],
            120,
        );
        let summary = parse_midi_bytes(&ad2_bytes, "ad2_groove.mid", None).unwrap();
        assert_eq!(summary.suggested_preset, DrumMapPreset::AddictiveDrums2);
        assert_eq!(summary.events[0].lane, DrumLane::Kick);
        assert_eq!(summary.events[1].lane, DrumLane::Crash);
        assert_eq!(summary.events[2].lane, DrumLane::HiHatClosed);

        // SD3: Kick 36, Snare 38, HiHat Closed 42, Open 46
        let sd3_bytes = make_test_midi(
            &[
                (0, 36, 110),
                (0, 42, 85),
                (480, 38, 120),
                (480, 42, 85),
                (960, 36, 110),
                (1440, 46, 90),
            ],
            120,
        );
        let sd3_summary = parse_midi_bytes(&sd3_bytes, "sd3_groove.mid", None).unwrap();
        assert_eq!(sd3_summary.suggested_preset, DrumMapPreset::SuperiorDrummer3);
    }

    #[test]
    fn test_simultaneous_hit_collapse_and_ab_section() {
        // 2 bars at 120 BPM (1 bar = 2000ms): Bar 1 has Kick+Crash at tick 0, Snare at 480; Bar 2 has Kick at 1920
        let bytes = make_test_midi(
            &[
                (0, 36, 115),
                (0, 49, 100), // Crash simultaneous with Kick
                (480, 38, 120),
                (1920, 36, 110),
            ],
            120,
        );
        let track = parse_midi_bytes(&bytes, "test.mid", Some(DrumMapPreset::SuperiorDrummer3)).unwrap();
        let cfg = TakeConfig {
            drum_map_preset: DrumMapPreset::SuperiorDrummer3,
            target_lanes: vec![DrumLane::Kick, DrumLane::Snare, DrumLane::Crash],
            min_velocity: 20,
            tolerance_ms: 12.0,
            start_bar: 1,
            end_bar: 1,
            count_in_bars: 1,
            loop_enabled: false,
            speed_ratio: 1.0,
            drums_volume: 0.85,
            metronome_volume: 0.5,
            metronome_mode: MetronomeMode::AllBeats,
            click_timbre: ClickTimbre::Woodblock,
            noise_floor_db: -48.0,
            detector_sensitivity: 1.8,
        };
        let plan = build_section_plan(&track, &cfg).unwrap();
        // Bar 1 only => Kick+Crash collapsed to 1 target + Snare = 2 targets
        assert_eq!(plan.section_targets.len(), 2);
        assert_eq!(plan.section_targets[0].primary_lane, DrumLane::Kick);
        assert_eq!(plan.section_targets[0].lanes.len(), 2);
        assert!((plan.section_duration_ms - 2000.0).abs() < 1.0);
    }

    #[test]
    fn test_analyze_take_timing_and_dynamics_extraction() {
        let sr = 48_000u32;
        let mut audio = vec![0.0_f32; (sr as usize) * 3];
        // Inject sharp pick-like impulses at 500ms (+5ms late) and 1000ms (-4ms early), plus an extra hit at 1500ms
        let inject = |buf: &mut [f32], ms: f64, amp: f32| {
            let start = ((ms / 1000.0) * (sr as f64)).round() as usize;
            for i in 0..400 {
                if start + i < buf.len() {
                    let t = (i as f32) / (sr as f32);
                    buf[start + i] += (2.0 * std::f32::consts::PI * 1800.0 * t).sin()
                        * (-t * 250.0).exp()
                        * amp;
                }
            }
        };
        inject(&mut audio, 505.0, 0.8);
        inject(&mut audio, 996.0, 0.4);
        inject(&mut audio, 1500.0, 0.6);

        let targets = vec![
            TargetHit {
                index: 0,
                time_ms: 500.0,
                bar: 1,
                beat_in_bar: 0.0,
                primary_lane: DrumLane::Kick,
                lanes: vec![DrumLane::Kick],
                velocity: 120,
                bpm: 120.0,
                loop_iteration: 0,
            },
            TargetHit {
                index: 1,
                time_ms: 1000.0,
                bar: 1,
                beat_in_bar: 1.0,
                primary_lane: DrumLane::Snare,
                lanes: vec![DrumLane::Snare],
                velocity: 90,
                bpm: 120.0,
                loop_iteration: 0,
            },
        ];

        let report = analyze_take(
            &targets,
            &audio,
            sr,
            0.0,
            12.0,
            TransientDetectorConfig::default(),
            450.0,
            1600.0,
            "groove.mid".into(),
            DrumMapPreset::SuperiorDrummer3,
            1,
            1,
            1.0,
            "2026-12-08T00:00:00Z".into(),
        );

        assert_eq!(report.total_targets, 2);
        assert_eq!(report.hits, 2);
        assert_eq!(report.missed, 0);
        assert_eq!(report.extra_hits_count, 1);
        assert!((report.events[0].delta_ms.unwrap() - 5.0).abs() < 1.5);
        assert!((report.events[1].delta_ms.unwrap() - (-4.0)).abs() < 1.5);
        // Dynamics: first hit (0.8 amp) should have higher attack_peak_db than second hit (0.4 amp)
        assert!(
            report.events[0].attack_peak_db.unwrap() > report.events[1].attack_peak_db.unwrap()
        );
    }
}
