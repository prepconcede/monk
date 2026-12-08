use std::collections::{BTreeMap, BTreeSet};

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

use crate::models::{
    BarInfo, DrumLane, DrumMapPreset, LaneCount, MetronomeMode, MidiNoteEvent, MidiTrackSummary,
    ScheduledClickEvent, ScheduledDrumHit, SectionPlan, TakeConfig, TargetHit,
};

/// Maps a MIDI note number (0..=127) to a DrumLane according to the selected drum map preset.
pub fn map_midi_note(note: u8, preset: DrumMapPreset) -> Option<DrumLane> {
    match preset {
        DrumMapPreset::AddictiveDrums2 => map_ad2(note),
        DrumMapPreset::SuperiorDrummer3 => map_sd3(note),
        DrumMapPreset::GmStandard => map_gm(note),
    }
}

/// Addictive Drums 2 standard mapping.
fn map_ad2(note: u8) -> Option<DrumLane> {
    match note {
        // Kick
        35 | 36 => Some(DrumLane::Kick),
        // Snare (Open, Rimshot, Shallow Rim, Rimclick, Flams, Brush sweeps)
        37 | 38 | 39 | 40 | 41 | 43 | 44 => Some(DrumLane::Snare),
        // Sidestick in AD2 is F#1 (42)!
        42 => Some(DrumLane::Sidestick),
        // Hi-Hat Closed / Foot / Tight / Tip / Shaft (AD2: 48..=53)
        48 | 49 | 50 | 51 | 52 | 53 => Some(DrumLane::HiHatClosed),
        // Hi-Hat Open (AD2: 54..=59)
        54 | 55 | 56 | 57 | 58 | 59 => Some(DrumLane::HiHatOpen),
        // Ride (Tip, Bell, Shaft, Choke: 60..=63, 84..=88)
        60 | 61 | 62 | 63 | 84 | 85 | 86 | 87 | 88 => Some(DrumLane::Ride),
        // Toms in AD2: Tom 4 (Floor) = 65/66, Tom 3 = 67/68, Tom 2 = 69/70, Tom 1 = 71/72
        71 | 72 => Some(DrumLane::TomHigh),
        69 | 70 | 67 | 68 => Some(DrumLane::TomMid),
        65 | 66 => Some(DrumLane::TomFloor),
        // Cymbals / Crashes / China / Splash (AD2: 77..=83, 89..=95)
        77 | 78 | 79 | 80 | 81 | 82 | 83 | 89 | 90 | 91 | 92 | 93 | 94 | 95 => {
            Some(DrumLane::Crash)
        }
        // Flexi / Percussion / Cowbell
        45 | 46 | 47 | 73 | 74 | 75 | 76 => Some(DrumLane::Other),
        _ => None,
    }
}

/// Superior Drummer 3 / Toontrack extended GM mapping.
fn map_sd3(note: u8) -> Option<DrumLane> {
    match note {
        // Kick (35, 36)
        35 | 36 => Some(DrumLane::Kick),
        // Sidestick (37)
        37 => Some(DrumLane::Sidestick),
        // Snare (Center, Rimshot, Edge, Ruff, Flam, Ghost: 38, 40, 33, 66..=71, 125..=127)
        33 | 38 | 39 | 40 | 66 | 67 | 68 | 69 | 70 | 71 | 125 | 126 | 127 => Some(DrumLane::Snare),
        // Closed / Pedal / Tight Hi-Hat (21..=23, 42, 44, 61..=65, 119)
        21 | 22 | 23 | 42 | 44 | 61 | 62 | 63 | 64 | 65 | 119 => Some(DrumLane::HiHatClosed),
        // Open Hi-Hat (24..=26, 46, 60, 120..=124)
        24 | 25 | 26 | 46 | 60 | 120 | 121 | 122 | 123 | 124 => Some(DrumLane::HiHatOpen),
        // High Tom (48, 50, 81, 82)
        48 | 50 | 81 | 82 => Some(DrumLane::TomHigh),
        // Mid Tom (45, 47, 77..=80)
        45 | 47 | 77 | 78 | 79 | 80 => Some(DrumLane::TomMid),
        // Floor Tom (41, 43, 72..=75)
        41 | 43 | 72 | 73 | 74 | 75 => Some(DrumLane::TomFloor),
        // Crash / Splash / China (27..=32, 49, 52, 54, 55, 57, 58, 83, 89..=108)
        27 | 28 | 29 | 30 | 31 | 32 | 49 | 52 | 54 | 55 | 57 | 58 | 83 | 89..=108 => {
            Some(DrumLane::Crash)
        }
        // Ride (51, 53, 59, 109..=118)
        51 | 53 | 59 | 109..=118 => Some(DrumLane::Ride),
        // Percussion
        56 | 76 => Some(DrumLane::Other),
        _ => None,
    }
}

/// Standard General MIDI percussion map.
fn map_gm(note: u8) -> Option<DrumLane> {
    match note {
        35 | 36 => Some(DrumLane::Kick),
        37 => Some(DrumLane::Sidestick),
        38 | 39 | 40 => Some(DrumLane::Snare),
        42 | 44 => Some(DrumLane::HiHatClosed),
        46 => Some(DrumLane::HiHatOpen),
        48 | 50 => Some(DrumLane::TomHigh),
        45 | 47 => Some(DrumLane::TomMid),
        41 | 43 => Some(DrumLane::TomFloor),
        49 | 52 | 55 | 57 => Some(DrumLane::Crash),
        51 | 53 | 59 => Some(DrumLane::Ride),
        54 | 56 | 58 | 60..=81 => Some(DrumLane::Other),
        _ => None,
    }
}

/// Heuristic to detect whether a MIDI file uses Addictive Drums 2 vs Superior Drummer 3 / GM.
pub fn suggest_preset(raw_notes: &[(u64, u8, u8)]) -> DrumMapPreset {
    if raw_notes.is_empty() {
        return DrumMapPreset::SuperiorDrummer3;
    }
    let mut ad2_hat_hits = 0usize; // 49, 51, 53, 55, 57 (in AD2 these are HH; in GM 49/57 are crash, 51/53 ride)
    let mut ad2_tom_hits = 0usize; // 65, 67, 69, 71
    let mut ad2_crash_hits = 0usize; // 77, 79, 81
    let mut gm_hat_42_44_46 = 0usize;
    let mut gm_tom_41_43_45_47_48 = 0usize;
    let mut sd3_extended_hits = 0usize; // 21..=26, 60..=64, 119..=124

    for &(_, note, _) in raw_notes {
        match note {
            48 | 49 | 50 | 51 | 52 | 53 | 54 | 55 | 56 => ad2_hat_hits += 1,
            65 | 67 | 69 | 71 => ad2_tom_hits += 1,
            77 | 79 | 81 => ad2_crash_hits += 1,
            _ => {}
        }
        match note {
            42 | 44 | 46 => gm_hat_42_44_46 += 1,
            41 | 43 | 45 | 47 | 48 | 50 => gm_tom_41_43_45_47_48 += 1,
            21..=26 | 119..=124 => sd3_extended_hits += 1,
            _ => {}
        }
    }

    let ad2_score = ad2_tom_hits * 3 + ad2_crash_hits * 3 + if gm_hat_42_44_46 == 0 { ad2_hat_hits * 2 } else { 0 };
    let sd3_score = gm_hat_42_44_46 * 2 + gm_tom_41_43_45_47_48 * 2 + sd3_extended_hits * 3;

    if ad2_score > sd3_score && ad2_score >= 4 {
        DrumMapPreset::AddictiveDrums2
    } else if sd3_extended_hits > 0 || sd3_score >= ad2_score {
        DrumMapPreset::SuperiorDrummer3
    } else {
        DrumMapPreset::GmStandard
    }
}

#[derive(Debug, Clone, Copy)]
struct TempoPoint {
    tick: u64,
    time_ms: f64,
    us_per_quarter: u32,
}

#[derive(Debug, Clone, Copy)]
struct TimeSigPoint {
    tick: u64,
    numerator: u8,
    denominator: u8,
}

struct TempoMap {
    tpq: u64,
    tempos: Vec<TempoPoint>,
    time_sigs: Vec<TimeSigPoint>,
}

impl TempoMap {
    fn new(tpq: u16, mut raw_tempos: Vec<(u64, u32)>, mut raw_sigs: Vec<(u64, u8, u8)>) -> Self {
        let tpq = (tpq.max(1)) as u64;
        raw_tempos.sort_by_key(|t| t.0);
        // Deduplicate same-tick tempo events (keep last)
        let mut dedup_tempos: Vec<(u64, u32)> = Vec::new();
        for (tick, us) in raw_tempos {
            if let Some(last) = dedup_tempos.last_mut() {
                if last.0 == tick {
                    last.1 = us;
                    continue;
                }
            }
            dedup_tempos.push((tick, us));
        }
        if dedup_tempos.first().map(|t| t.0).unwrap_or(1) > 0 {
            dedup_tempos.insert(0, (0, 500_000)); // 120 BPM default
        }

        let mut tempos = Vec::with_capacity(dedup_tempos.len());
        let mut acc_ms = 0.0_f64;
        let mut prev_tick = 0u64;
        let mut prev_us = dedup_tempos[0].1;
        for (idx, (tick, us)) in dedup_tempos.into_iter().enumerate() {
            if idx > 0 {
                let dt = tick.saturating_sub(prev_tick) as f64;
                acc_ms += (dt / (tpq as f64)) * ((prev_us as f64) / 1000.0);
            }
            tempos.push(TempoPoint {
                tick,
                time_ms: acc_ms,
                us_per_quarter: us.max(10_000),
            });
            prev_tick = tick;
            prev_us = us.max(10_000);
        }

        raw_sigs.sort_by_key(|s| s.0);
        let mut time_sigs: Vec<TimeSigPoint> = Vec::new();
        for (tick, num, den) in raw_sigs {
            let num = num.clamp(1, 32);
            let den = if den == 0 { 4 } else { den };
            if let Some(last) = time_sigs.last_mut() {
                if last.tick == tick {
                    last.numerator = num;
                    last.denominator = den;
                    continue;
                }
            }
            time_sigs.push(TimeSigPoint {
                tick,
                numerator: num,
                denominator: den,
            });
        }
        if time_sigs.first().map(|s| s.tick).unwrap_or(1) > 0 {
            time_sigs.insert(
                0,
                TimeSigPoint {
                    tick: 0,
                    numerator: 4,
                    denominator: 4,
                },
            );
        }

        Self {
            tpq,
            tempos,
            time_sigs,
        }
    }

    fn tick_to_ms(&self, tick: u64) -> f64 {
        let idx = match self.tempos.binary_search_by_key(&tick, |t| t.tick) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let tp = self.tempos[idx];
        let dt = tick.saturating_sub(tp.tick) as f64;
        tp.time_ms + (dt / (self.tpq as f64)) * ((tp.us_per_quarter as f64) / 1000.0)
    }

    fn bpm_at_tick(&self, tick: u64) -> f64 {
        let idx = match self.tempos.binary_search_by_key(&tick, |t| t.tick) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        60_000_000.0 / (self.tempos[idx].us_per_quarter as f64)
    }

    fn build_bars(&self, max_tick: u64) -> Vec<(BarInfo, u64, u64)> {
        let mut bars = Vec::new();
        let mut cur_tick = 0u64;
        let mut bar_num = 1u32;
        let mut sig_idx = 0usize;

        let effective_max = max_tick.max(self.tpq * 4);
        while cur_tick <= effective_max && bar_num <= 2000 {
            while sig_idx + 1 < self.time_sigs.len() && self.time_sigs[sig_idx + 1].tick <= cur_tick
            {
                sig_idx += 1;
            }
            let sig = self.time_sigs[sig_idx];
            let bar_ticks = ((self.tpq as f64) * (sig.numerator as f64) * (4.0 / (sig.denominator as f64)))
                .round()
                .max(1.0) as u64;
            let mut next_tick = cur_tick + bar_ticks;
            // If a time signature change happens strictly inside this bar, snap bar end to it
            if sig_idx + 1 < self.time_sigs.len() {
                let next_sig_tick = self.time_sigs[sig_idx + 1].tick;
                if next_sig_tick > cur_tick && next_sig_tick < next_tick {
                    next_tick = next_sig_tick;
                }
            }
            let start_ms = self.tick_to_ms(cur_tick);
            let end_ms = self.tick_to_ms(next_tick);
            let bpm = (self.bpm_at_tick(cur_tick) * 10.0).round() / 10.0;
            bars.push((
                BarInfo {
                    bar_number: bar_num,
                    start_ms,
                    end_ms,
                    bpm,
                    numerator: sig.numerator,
                    denominator: sig.denominator,
                },
                cur_tick,
                next_tick,
            ));
            cur_tick = next_tick;
            bar_num += 1;
            if cur_tick > max_tick && bar_num > 1 {
                break;
            }
        }
        bars
    }
}

/// Parses a Standard MIDI File (.mid) into a normalized MidiTrackSummary.
pub fn parse_midi_bytes(
    bytes: &[u8],
    file_name: &str,
    preset_override: Option<DrumMapPreset>,
) -> Result<MidiTrackSummary, String> {
    let smf = Smf::parse(bytes).map_err(|e| format!("Не удалось разобрать MIDI-файл: {e}"))?;
    let tpq = match smf.header.timing {
        Timing::Metrical(t) => t.as_int(),
        Timing::Timecode(_, _) => {
            return Err("SMPTE timecode MIDI не поддерживается, нужен метрический MIDI (PPQ)".into())
        }
    };

    let mut raw_tempos: Vec<(u64, u32)> = Vec::new();
    let mut raw_sigs: Vec<(u64, u8, u8)> = Vec::new();
    let mut raw_notes: Vec<(u64, u8, u8)> = Vec::new();
    let mut max_tick = 0u64;

    for track in &smf.tracks {
        let mut abs_tick = 0u64;
        for ev in track {
            abs_tick += ev.delta.as_int() as u64;
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(t)) => {
                    raw_tempos.push((abs_tick, t.as_int()));
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(num, den_pow, _, _)) => {
                    let denom = 1u8.checked_shl(den_pow as u32).unwrap_or(4);
                    raw_sigs.push((abs_tick, num, denom));
                }
                TrackEventKind::Midi {
                    message: MidiMessage::NoteOn { key, vel },
                    ..
                } => {
                    let v = vel.as_int();
                    if v > 0 {
                        raw_notes.push((abs_tick, key.as_int(), v));
                        if abs_tick > max_tick {
                            max_tick = abs_tick;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if raw_notes.is_empty() {
        return Err("В MIDI-файле не найдено ни одной ноты (NoteOn)".into());
    }

    raw_notes.sort_by_key(|n| (n.0, n.1));

    let suggested_preset = suggest_preset(&raw_notes);
    let active_preset = preset_override.unwrap_or(suggested_preset);

    let tempo_map = TempoMap::new(tpq, raw_tempos, raw_sigs);
    let bars_with_ticks = tempo_map.build_bars(max_tick);

    let mut events = Vec::with_capacity(raw_notes.len());
    let mut lane_counts_map: BTreeMap<DrumLane, usize> = BTreeMap::new();
    let mut unmapped_set: BTreeSet<u8> = BTreeSet::new();

    for (tick, note, vel) in raw_notes {
        let time_ms = tempo_map.tick_to_ms(tick);
        let lane = match map_midi_note(note, active_preset) {
            Some(l) => l,
            None => {
                unmapped_set.insert(note);
                DrumLane::Other
            }
        };
        *lane_counts_map.entry(lane).or_insert(0) += 1;

        // Locate bar & beat_in_bar
        let bar_idx = match bars_with_ticks.binary_search_by(|(_, s, e)| {
            if tick < *s {
                std::cmp::Ordering::Greater
            } else if tick >= *e {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        }) {
            Ok(i) => i,
            Err(i) => i.min(bars_with_ticks.len().saturating_sub(1)),
        };

        let (ref binfo, b_start, b_end) = bars_with_ticks[bar_idx];
        let bar_len = (b_end.saturating_sub(b_start)).max(1) as f64;
        let beat_in_bar = ((tick.saturating_sub(b_start)) as f64 / bar_len) * (binfo.numerator as f64);

        events.push(MidiNoteEvent {
            tick,
            time_ms,
            note,
            velocity: vel,
            lane,
            bar: binfo.bar_number,
            beat_in_bar: (beat_in_bar * 1000.0).round() / 1000.0,
        });
    }

    let bars: Vec<BarInfo> = bars_with_ticks.into_iter().map(|(b, _, _)| b).collect();
    let total_bars = bars.len() as u32;
    let duration_ms = bars.last().map(|b| b.end_ms).unwrap_or(0.0);
    let initial_bpm = bars.first().map(|b| b.bpm).unwrap_or(120.0);
    let min_bpm = bars
        .iter()
        .map(|b| b.bpm)
        .fold(f64::INFINITY, f64::min);
    let max_bpm = bars
        .iter()
        .map(|b| b.bpm)
        .fold(0.0_f64, f64::max);

    let lane_counts: Vec<LaneCount> = lane_counts_map
        .into_iter()
        .map(|(lane, count)| LaneCount { lane, count })
        .collect();

    Ok(MidiTrackSummary {
        file_name: file_name.to_string(),
        suggested_preset,
        active_preset,
        total_bars,
        duration_ms,
        initial_bpm,
        min_bpm: if min_bpm.is_finite() { min_bpm } else { initial_bpm },
        max_bpm: if max_bpm > 0.0 { max_bpm } else { initial_bpm },
        bars,
        events,
        lane_counts,
        unmapped_notes: unmapped_set.into_iter().collect(),
    })
}

/// Builds a playable SectionPlan for bars `[start_bar..=end_bar]` with count-in,
/// speed scaling, metronome schedule, drum hits, and deduplicated TargetHits.
pub fn build_section_plan(track: &MidiTrackSummary, config: &TakeConfig) -> Result<SectionPlan, String> {
    if track.bars.is_empty() {
        return Err("В MIDI-треке нет тактов".into());
    }
    let speed = config.speed_ratio.clamp(0.4, 1.5);
    let total_bars = track.bars.len() as u32;
    let start_bar = config.start_bar.clamp(1, total_bars);
    let end_bar = config.end_bar.clamp(start_bar, total_bars);

    let start_info = &track.bars[(start_bar - 1) as usize];
    let end_info = &track.bars[(end_bar - 1) as usize];
    let section_raw_start = start_info.start_ms;
    let section_raw_end = end_info.end_ms;
    let section_duration_ms = (section_raw_end - section_raw_start).max(1.0) / speed;

    // Tiny 40ms lead-in so audio buffer startup never clips the very first click
    let lead_in_ms = 40.0;

    // 1. Count-in clicks (in start_bar's tempo & time signature)
    let mut count_in_clicks = Vec::new();
    let count_in_bars = config.count_in_bars.min(4);
    let count_in_beat_ms =
        ((60_000.0 / start_info.bpm.max(20.0)) * (4.0 / (start_info.denominator as f64))) / speed;
    let mut cur_ci_ms = lead_in_ms;
    for ci_bar in 1..=count_in_bars {
        for beat in 0..start_info.numerator {
            count_in_clicks.push(ScheduledClickEvent {
                time_ms: cur_ci_ms,
                bar: ci_bar as u32,
                beat_in_bar: beat,
                beats_per_bar: start_info.numerator,
                bpm: (start_info.bpm * speed * 10.0).round() / 10.0,
                is_accent: beat == 0,
                is_count_in: true,
                is_audible: config.metronome_mode != MetronomeMode::Off,
            });
            cur_ci_ms += count_in_beat_ms;
        }
    }
    let count_in_duration_ms = cur_ci_ms;

    // 2. Section metronome clicks (relative to section start: 0.0..section_duration_ms)
    let mut section_clicks = Vec::new();
    for bar_idx in (start_bar - 1)..=(end_bar - 1) {
        let b = &track.bars[bar_idx as usize];
        let b_start = (b.start_ms - section_raw_start) / speed;
        let b_len = (b.end_ms - b.start_ms).max(1.0) / speed;
        let step = b_len / (b.numerator.max(1) as f64);
        for beat in 0..b.numerator {
            let is_accent = beat == 0;
            let is_audible = match config.metronome_mode {
                MetronomeMode::AllBeats => true,
                MetronomeMode::DownbeatsOnly => is_accent,
                MetronomeMode::CountInOnly | MetronomeMode::Off => false,
            };
            section_clicks.push(ScheduledClickEvent {
                time_ms: b_start + (beat as f64) * step,
                bar: b.bar_number,
                beat_in_bar: beat,
                beats_per_bar: b.numerator,
                bpm: (b.bpm * speed * 10.0).round() / 10.0,
                is_accent,
                is_audible,
                is_count_in: false,
            });
        }
    }

    // 3. Section drum hits & raw target candidates
    let mut section_drums = Vec::new();
    let mut raw_targets: Vec<(f64, u32, f64, DrumLane, u8, f64)> = Vec::new();

    for ev in &track.events {
        if ev.bar < start_bar || ev.bar > end_bar {
            continue;
        }
        let rel_ms = (ev.time_ms - section_raw_start) / speed;
        if rel_ms < -0.5 || rel_ms >= section_duration_ms + 0.5 {
            continue;
        }
        let rel_ms = rel_ms.max(0.0);
        section_drums.push(ScheduledDrumHit {
            time_ms: rel_ms,
            lane: ev.lane,
            velocity: ev.velocity,
            bar: ev.bar,
            beat_in_bar: ev.beat_in_bar,
        });

        if config.target_lanes.contains(&ev.lane) && ev.velocity >= config.min_velocity {
            let bpm = track.bars[(ev.bar - 1) as usize].bpm * speed;
            raw_targets.push((rel_ms, ev.bar, ev.beat_in_bar, ev.lane, ev.velocity, bpm));
        }
    }

    // 4. Collapse simultaneous target hits (within <= 5.0 ms) into single TargetHits
    let section_targets = collapse_simultaneous_targets(raw_targets, 5.0);

    Ok(SectionPlan {
        count_in_duration_ms,
        section_duration_ms,
        start_bar,
        end_bar,
        count_in_clicks,
        section_clicks,
        section_drums,
        section_targets,
    })
}

/// Merges target hits within `merge_window_ms` (e.g. Kick + Crash on the same tick)
/// into a single TargetHit so 1-to-1 matching never counts a chorded drum hit as a miss.
fn collapse_simultaneous_targets(
    mut raw: Vec<(f64, u32, f64, DrumLane, u8, f64)>,
    merge_window_ms: f64,
) -> Vec<TargetHit> {
    raw.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<TargetHit> = Vec::new();

    for (time_ms, bar, beat_in_bar, lane, vel, bpm) in raw {
        if let Some(last) = out.last_mut() {
            if (time_ms - last.time_ms).abs() <= merge_window_ms {
                if !last.lanes.contains(&lane) {
                    last.lanes.push(lane);
                }
                if lane.priority() < last.primary_lane.priority() {
                    last.primary_lane = lane;
                }
                if vel > last.velocity {
                    last.velocity = vel;
                }
                continue;
            }
        }
        let idx = out.len();
        out.push(TargetHit {
            index: idx,
            time_ms,
            bar,
            beat_in_bar,
            primary_lane: lane,
            lanes: vec![lane],
            velocity: vel,
            bpm: (bpm * 10.0).round() / 10.0,
            loop_iteration: 0,
        });
    }

    out
}
