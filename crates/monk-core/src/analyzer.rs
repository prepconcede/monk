use std::collections::BTreeMap;

use crate::models::{
    DrumLane, DrumMapPreset, ExtraHit, HitResult, LaneStats, TakeReport, TargetHit, WaveformSlice,
};
use crate::transient::{detect_onsets, TransientDetectorConfig};

/// Analyzes a recorded take against arbitrary non-uniform MIDI TargetHits.
/// - Uses adaptive non-overlapping search windows bounded by `0.45 * min(dt_prev, dt_next)`.
/// - Performs 1-to-1 matching so one attack cannot satisfy two drum targets.
/// - Collects unmatched transients inside the active section as `extra_hits`.
#[allow(clippy::too_many_arguments)]
pub fn analyze_take(
    targets: &[TargetHit],
    samples: &[f32],
    sample_rate: u32,
    latency_offset_ms: f64,
    tolerance_ms: f64,
    detector_cfg: TransientDetectorConfig,
    active_start_ms: f64,
    active_end_ms: f64,
    track_name: String,
    preset: DrumMapPreset,
    start_bar: u32,
    end_bar: u32,
    speed_ratio: f64,
    started_at: String,
) -> TakeReport {
    let onsets = detect_onsets(samples, sample_rate, detector_cfg);
    let mut onset_used = vec![false; onsets.len()];
    let mut results = Vec::with_capacity(targets.len());

    for (i, target) in targets.iter().enumerate() {
        let expected_audio_ms = target.time_ms + latency_offset_ms;

        // Adaptive non-overlapping left/right search radii based on neighbor spacing
        let dt_prev = if i > 0 {
            (target.time_ms - targets[i - 1].time_ms).max(1.0)
        } else {
            250.0
        };
        let dt_next = if i + 1 < targets.len() {
            (targets[i + 1].time_ms - target.time_ms).max(1.0)
        } else {
            250.0
        };

        let left_radius = (0.45 * dt_prev).min(100.0).max(tolerance_ms.min(0.49 * dt_prev));
        let right_radius = (0.45 * dt_next).min(100.0).max(tolerance_ms.min(0.49 * dt_next));

        let win_lo = expected_audio_ms - left_radius;
        let win_hi = expected_audio_ms + right_radius;

        // Collect unused onset candidates in [win_lo, win_hi]
        let mut candidates: Vec<(usize, f64, f32)> = Vec::new();
        let mut max_strength = 0.0_f32;
        for (oi, onset) in onsets.iter().enumerate() {
            if onset_used[oi] {
                continue;
            }
            if onset.time_ms >= win_lo && onset.time_ms <= win_hi {
                let delta = onset.time_ms - expected_audio_ms;
                if onset.strength > max_strength {
                    max_strength = onset.strength;
                }
                candidates.push((oi, delta, onset.strength));
            }
        }

        // Ignore weak fret-buzz candidates (< 25% of strongest onset in window)
        let strength_floor = max_strength * 0.25;
        let best = candidates
            .into_iter()
            .filter(|&(_, _, s)| s >= strength_floor)
            .min_by(|a, b| {
                a.1.abs()
                    .partial_cmp(&b.1.abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

        if let Some((oi, delta, _)) = best {
            onset_used[oi] = true;
            let o = onsets[oi];
            let rounded_delta = (delta * 10.0).round() / 10.0;
            let is_hit = rounded_delta.abs() <= tolerance_ms;
            results.push(HitResult {
                index: i,
                target_ms: target.time_ms,
                bar: target.bar,
                beat_in_bar: target.beat_in_bar,
                primary_lane: target.primary_lane,
                lanes: target.lanes.clone(),
                midi_velocity: target.velocity,
                bpm: target.bpm,
                loop_iteration: target.loop_iteration,
                detected_ms: Some(o.time_ms - latency_offset_ms),
                delta_ms: Some(rounded_delta),
                is_hit,
                is_missed: false,
                attack_peak_db: Some(o.attack_peak_db),
                short_rms_db: Some(o.short_rms_db),
                flux_strength: Some(o.strength),
            });
        } else {
            results.push(HitResult {
                index: i,
                target_ms: target.time_ms,
                bar: target.bar,
                beat_in_bar: target.beat_in_bar,
                primary_lane: target.primary_lane,
                lanes: target.lanes.clone(),
                midi_velocity: target.velocity,
                bpm: target.bpm,
                loop_iteration: target.loop_iteration,
                detected_ms: None,
                delta_ms: None,
                is_hit: false,
                is_missed: true,
                attack_peak_db: None,
                short_rms_db: None,
                flux_strength: None,
            });
        }
    }

    // Collect unmatched onsets inside the active section as extra_hits
    let mut extra_hits = Vec::new();
    for (oi, onset) in onsets.iter().enumerate() {
        if onset_used[oi] {
            continue;
        }
        let logical_ms = onset.time_ms - latency_offset_ms;
        if logical_ms >= active_start_ms - 15.0 && logical_ms <= active_end_ms + 15.0 {
            // Find nearest target bar for display
            let bar = targets
                .iter()
                .min_by(|a, b| {
                    (a.time_ms - logical_ms)
                        .abs()
                        .partial_cmp(&(b.time_ms - logical_ms).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|t| t.bar)
                .unwrap_or(start_bar);

            extra_hits.push(ExtraHit {
                time_ms: (logical_ms * 10.0).round() / 10.0,
                bar,
                attack_peak_db: onset.attack_peak_db,
                short_rms_db: onset.short_rms_db,
                flux_strength: onset.strength,
            });
        }
    }

    build_take_report(
        None,
        started_at,
        track_name,
        preset,
        start_bar,
        end_bar,
        speed_ratio,
        tolerance_ms,
        results,
        extra_hits,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_take_report(
    id: Option<i64>,
    started_at: String,
    track_name: String,
    preset: DrumMapPreset,
    start_bar: u32,
    end_bar: u32,
    speed_ratio: f64,
    tolerance_ms: f64,
    mut events: Vec<HitResult>,
    extra_hits: Vec<ExtraHit>,
) -> TakeReport {
    for ev in &mut events {
        if let Some(d) = ev.delta_ms {
            ev.is_hit = d.abs() <= tolerance_ms;
            ev.is_missed = false;
        } else {
            ev.is_hit = false;
            ev.is_missed = true;
        }
    }

    let total_targets = events.len();
    let hits = events.iter().filter(|e| e.is_hit).count();
    let missed = events.iter().filter(|e| e.is_missed).count();
    let hit_rate = if total_targets > 0 {
        (hits as f64) * 100.0 / (total_targets as f64)
    } else {
        0.0
    };

    let deltas: Vec<f64> = events.iter().filter_map(|e| e.delta_ms).collect();
    let (mean_offset_ms, std_dev_ms, early_pct, late_pct) = compute_delta_stats(&deltas);

    // Per-lane breakdown (by primary_lane)
    let mut by_lane_map: BTreeMap<DrumLane, Vec<&HitResult>> = BTreeMap::new();
    for ev in &events {
        by_lane_map.entry(ev.primary_lane).or_default().push(ev);
    }

    let by_lane: Vec<LaneStats> = by_lane_map
        .into_iter()
        .map(|(lane, list)| {
            let total = list.len();
            let l_hits = list.iter().filter(|e| e.is_hit).count();
            let l_missed = list.iter().filter(|e| e.is_missed).count();
            let l_deltas: Vec<f64> = list.iter().filter_map(|e| e.delta_ms).collect();
            let (mean, sd, _, _) = compute_delta_stats(&l_deltas);
            LaneStats {
                lane,
                total,
                hits: l_hits,
                missed: l_missed,
                hit_rate: if total > 0 {
                    ((l_hits as f64) * 1000.0 / (total as f64)).round() / 10.0
                } else {
                    0.0
                },
                mean_offset_ms: mean,
                std_dev_ms: sd,
            }
        })
        .collect();

    TakeReport {
        id,
        started_at,
        track_name,
        preset,
        start_bar,
        end_bar,
        speed_ratio,
        tolerance_ms,
        total_targets,
        hits,
        missed,
        extra_hits_count: extra_hits.len(),
        hit_rate: (hit_rate * 10.0).round() / 10.0,
        mean_offset_ms,
        std_dev_ms,
        early_pct,
        late_pct,
        by_lane,
        events,
        extra_hits,
    }
}

fn compute_delta_stats(deltas: &[f64]) -> (f64, f64, f64, f64) {
    if deltas.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let n = deltas.len() as f64;
    let mean = deltas.iter().sum::<f64>() / n;
    let var = deltas.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / n;
    let sd = var.sqrt();
    let early = deltas.iter().filter(|&&d| d < -1.0).count() as f64 * 100.0 / n;
    let late = deltas.iter().filter(|&&d| d > 1.0).count() as f64 * 100.0 / n;
    (
        (mean * 10.0).round() / 10.0,
        (sd * 10.0).round() / 10.0,
        (early * 10.0).round() / 10.0,
        (late * 10.0).round() / 10.0,
    )
}

/// Extracts normalized waveform peak envelope around `target_ms` for the mini-oscilloscope.
pub fn extract_waveform_slice(
    samples: &[f32],
    sample_rate: u32,
    latency_offset_ms: f64,
    target_ms: f64,
    detected_ms: Option<f64>,
    tolerance_ms: f64,
    window_ms: f64,
    bins: usize,
) -> WaveformSlice {
    let bins = bins.clamp(32, 400);
    let mut peaks = vec![0.0_f32; bins];
    if samples.is_empty() || sample_rate == 0 {
        return WaveformSlice {
            target_ms,
            detected_ms,
            tolerance_ms,
            window_ms,
            peaks,
        };
    }

    let sr = sample_rate as f64;
    let center_ms = target_ms + latency_offset_ms;
    let start_ms = center_ms - window_ms;
    let total_ms = window_ms * 2.0;

    let mut max_peak = 0.0_f32;
    for (b, slot) in peaks.iter_mut().enumerate() {
        let t0 = start_ms + (b as f64 / bins as f64) * total_ms;
        let t1 = start_ms + ((b + 1) as f64 / bins as f64) * total_ms;
        let s0 = ((t0 / 1000.0) * sr).floor() as isize;
        let s1 = ((t1 / 1000.0) * sr).ceil() as isize;
        if s1 <= 0 || s0 >= samples.len() as isize {
            continue;
        }
        let lo = s0.max(0) as usize;
        let hi = (s1 as usize).min(samples.len());
        let p = samples[lo..hi]
            .iter()
            .fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        *slot = p;
        if p > max_peak {
            max_peak = p;
        }
    }

    if max_peak > 1e-4 {
        for p in &mut peaks {
            *p = (*p / max_peak).clamp(0.0, 1.0);
        }
    }

    WaveformSlice {
        target_ms,
        detected_ms,
        tolerance_ms,
        window_ms,
        peaks,
    }
}
