use crate::transient::{detect_onsets, TransientDetectorConfig};

#[derive(Debug, Clone, Copy)]
pub struct LiveHitResult {
    pub delta_ms: Option<f64>,
    pub is_hit: bool,
    pub is_missed: bool,
}

/// Scores a single target hit in real time using the recorded input buffer so far.
pub fn score_live_target(
    samples: &[f32],
    sample_rate: u32,
    expected_audio_ms: f64,
    search_radius_ms: f64,
    tolerance_ms: f64,
    cfg: TransientDetectorConfig,
) -> LiveHitResult {
    if samples.is_empty() || sample_rate == 0 {
        return LiveHitResult {
            delta_ms: None,
            is_hit: false,
            is_missed: true,
        };
    }

    let sr = sample_rate as f64;
    let radius = search_radius_ms.clamp(20.0, 110.0);
    // Provide context before the window so HPF and local median settle properly
    let slice_start_ms = (expected_audio_ms - 320.0).max(0.0);
    let slice_end_ms = expected_audio_ms + radius + 40.0;
    let s0 = ((slice_start_ms / 1000.0) * sr).floor() as usize;
    let s1 = (((slice_end_ms / 1000.0) * sr).ceil() as usize).min(samples.len());
    if s0 >= s1 || s1 - s0 < cfg.window_size * 2 {
        return LiveHitResult {
            delta_ms: None,
            is_hit: false,
            is_missed: true,
        };
    }

    let onsets = detect_onsets(&samples[s0..s1], sample_rate, cfg);
    let rel_expected = expected_audio_ms - (s0 as f64 * 1000.0 / sr);

    let mut best_delta: Option<f64> = None;
    let mut max_strength = 0.0_f32;
    let mut cands: Vec<(f64, f32)> = Vec::new();
    for o in &onsets {
        let d = o.time_ms - rel_expected;
        if d.abs() <= radius {
            if o.strength > max_strength {
                max_strength = o.strength;
            }
            cands.push((d, o.strength));
        }
    }
    let floor = max_strength * 0.25;
    for (d, s) in cands {
        if s < floor {
            continue;
        }
        match best_delta {
            None => best_delta = Some(d),
            Some(prev) if d.abs() < prev.abs() => best_delta = Some(d),
            _ => {}
        }
    }

    if let Some(d) = best_delta {
        let rounded = (d * 10.0).round() / 10.0;
        LiveHitResult {
            delta_ms: Some(rounded),
            is_hit: rounded.abs() <= tolerance_ms,
            is_missed: false,
        }
    } else {
        LiveHitResult {
            delta_ms: None,
            is_hit: false,
            is_missed: true,
        }
    }
}
