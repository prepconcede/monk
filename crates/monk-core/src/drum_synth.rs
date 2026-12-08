use crate::models::DrumLane;

/// Decodes a 16-bit PCM or 32-bit IEEE float WAV buffer into mono f32 samples and resamples to `target_sr`.
pub fn decode_wav_mono(bytes: &[u8], target_sr: u32) -> Result<Vec<f32>, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Некорректный WAV-заголовок".into());
    }

    let mut pos = 12usize;
    let mut audio_format = 1u16;
    let mut channels = 1u16;
    let mut src_sr = 48_000u32;
    let mut bits_per_sample = 16u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if pos + size > bytes.len() {
            break;
        }
        if id == b"fmt " && size >= 16 {
            audio_format = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
            channels = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]).max(1);
            src_sr = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ])
            .max(8000);
            bits_per_sample = u16::from_le_bytes([bytes[pos + 14], bytes[pos + 15]]);
        } else if id == b"data" {
            data_slice = Some(&bytes[pos..pos + size]);
        }
        pos += size + (size & 1);
    }

    let data = data_slice.ok_or_else(|| "В WAV не найден data-чанк".to_string())?;
    let ch = channels as usize;
    let mut mono = Vec::new();

    match (audio_format, bits_per_sample) {
        (1, 16) => {
            let frame_bytes = 2 * ch;
            let frames = data.len() / frame_bytes;
            mono.reserve(frames);
            for f in 0..frames {
                let mut sum = 0.0_f32;
                for c in 0..ch {
                    let off = f * frame_bytes + c * 2;
                    let s = i16::from_le_bytes([data[off], data[off + 1]]) as f32 / 32768.0;
                    sum += s;
                }
                mono.push(sum / ch as f32);
            }
        }
        (3, 32) => {
            let frame_bytes = 4 * ch;
            let frames = data.len() / frame_bytes;
            mono.reserve(frames);
            for f in 0..frames {
                let mut sum = 0.0_f32;
                for c in 0..ch {
                    let off = f * frame_bytes + c * 4;
                    let s = f32::from_le_bytes([
                        data[off],
                        data[off + 1],
                        data[off + 2],
                        data[off + 3],
                    ]);
                    sum += s;
                }
                mono.push(sum / ch as f32);
            }
        }
        _ => {
            return Err(format!(
                "Неподдерживаемый формат WAV: format={audio_format}, bits={bits_per_sample}"
            ));
        }
    }

    if src_sr == target_sr || target_sr == 0 || mono.len() < 2 {
        return Ok(mono);
    }

    // Linear resampling to output stream sample rate
    let ratio = (src_sr as f64) / (target_sr as f64);
    let out_len = ((mono.len() as f64) / ratio).round().max(1.0) as usize;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = (i as f64) * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let a = mono[idx.min(mono.len() - 1)];
        let b = mono[(idx + 1).min(mono.len() - 1)];
        resampled.push(a + (b - a) * frac);
    }
    Ok(resampled)
}

/// Pre-decoded mono f32 drum kit ready for zero-allocation real-time playback.
#[derive(Clone)]
pub struct DrumKit {
    pub kick: Vec<f32>,
    pub snare: Vec<f32>,
    pub sidestick: Vec<f32>,
    pub hihat_closed: Vec<f32>,
    pub hihat_open: Vec<f32>,
    pub tom_high: Vec<f32>,
    pub tom_mid: Vec<f32>,
    pub tom_floor: Vec<f32>,
    pub crash: Vec<f32>,
    pub ride: Vec<f32>,
}

impl DrumKit {
    #[allow(clippy::too_many_arguments)]
    pub fn from_wav_slices(
        sample_rate: u32,
        kick: &[u8],
        snare: &[u8],
        sidestick: &[u8],
        hihat_closed: &[u8],
        hihat_open: &[u8],
        tom_high: &[u8],
        tom_mid: &[u8],
        tom_floor: &[u8],
        crash: &[u8],
        ride: &[u8],
    ) -> Result<Self, String> {
        Ok(Self {
            kick: decode_wav_mono(kick, sample_rate)?,
            snare: decode_wav_mono(snare, sample_rate)?,
            sidestick: decode_wav_mono(sidestick, sample_rate)?,
            hihat_closed: decode_wav_mono(hihat_closed, sample_rate)?,
            hihat_open: decode_wav_mono(hihat_open, sample_rate)?,
            tom_high: decode_wav_mono(tom_high, sample_rate)?,
            tom_mid: decode_wav_mono(tom_mid, sample_rate)?,
            tom_floor: decode_wav_mono(tom_floor, sample_rate)?,
            crash: decode_wav_mono(crash, sample_rate)?,
            ride: decode_wav_mono(ride, sample_rate)?,
        })
    }

    #[inline]
    fn sample_for(&self, lane: DrumLane) -> &[f32] {
        match lane {
            DrumLane::Kick => &self.kick,
            DrumLane::Snare => &self.snare,
            DrumLane::Sidestick => &self.sidestick,
            DrumLane::HiHatClosed => &self.hihat_closed,
            DrumLane::HiHatOpen => &self.hihat_open,
            DrumLane::TomHigh => &self.tom_high,
            DrumLane::TomMid => &self.tom_mid,
            DrumLane::TomFloor => &self.tom_floor,
            DrumLane::Crash => &self.crash,
            DrumLane::Ride => &self.ride,
            DrumLane::Other => &self.sidestick,
        }
    }
}

#[derive(Clone, Copy)]
struct DrumVoice {
    lane: DrumLane,
    pos: usize,
    gain: f32,
    choke_gain: f32,
    choking: bool,
}

const MAX_DRUM_VOICES: usize = 24;

/// Zero-allocation polyphonic drum sampler with Hi-Hat choke group.
pub struct DrumSynth {
    kit: DrumKit,
    voices: [Option<DrumVoice>; MAX_DRUM_VOICES],
    choke_step: f32,
}

impl DrumSynth {
    pub fn new(kit: DrumKit, sample_rate: u32) -> Self {
        // 12 ms smooth choke fade for Open Hi-Hat when Closed Hi-Hat hits
        let choke_samples = ((0.012 * sample_rate as f32).round()).max(16.0);
        Self {
            kit,
            voices: [None; MAX_DRUM_VOICES],
            choke_step: 1.0 / choke_samples,
        }
    }

    #[inline]
    pub fn trigger(&mut self, lane: DrumLane, velocity: u8) {
        // Choke any ringing Open Hi-Hat when Closed Hi-Hat triggers
        if lane == DrumLane::HiHatClosed {
            for v in self.voices.iter_mut().flatten() {
                if v.lane == DrumLane::HiHatOpen {
                    v.choking = true;
                }
            }
        }

        let norm_vel = (velocity.clamp(1, 127) as f32) / 127.0;
        // Musical velocity curve + balanced lane mix
        let lane_trim = match lane {
            DrumLane::Kick => 1.0,
            DrumLane::Snare => 0.95,
            DrumLane::Sidestick => 0.72,
            DrumLane::HiHatClosed => 0.42,
            DrumLane::HiHatOpen => 0.48,
            DrumLane::Crash => 0.55,
            DrumLane::Ride => 0.48,
            DrumLane::TomHigh | DrumLane::TomMid | DrumLane::TomFloor => 0.85,
            DrumLane::Other => 0.55,
        };
        let gain = norm_vel.powf(1.5) * lane_trim;

        let new_voice = DrumVoice {
            lane,
            pos: 0,
            gain,
            choke_gain: 1.0,
            choking: false,
        };

        let mut target_idx = 0usize;
        let mut max_pos = 0usize;
        for (i, slot) in self.voices.iter().enumerate() {
            match slot {
                None => {
                    target_idx = i;
                    break;
                }
                Some(v) => {
                    if v.pos >= max_pos {
                        max_pos = v.pos;
                        target_idx = i;
                    }
                }
            }
        }
        self.voices[target_idx] = Some(new_voice);
    }

    #[inline]
    pub fn render_sample(&mut self) -> f32 {
        let mut sum = 0.0_f32;
        for slot in &mut self.voices {
            let Some(v) = slot.as_mut() else {
                continue;
            };
            let buf = self.kit.sample_for(v.lane);
            if v.pos >= buf.len() {
                *slot = None;
                continue;
            }
            let s = buf[v.pos] * v.gain * v.choke_gain;
            sum += s;
            v.pos += 1;
            if v.choking {
                v.choke_gain -= self.choke_step;
                if v.choke_gain <= 0.0 {
                    *slot = None;
                }
            } else if v.pos >= buf.len() {
                *slot = None;
            }
        }
        // Soft-clip master drum bus so simultaneous Kick+Snare+Crash never harshly clip
        (sum * 0.9).tanh()
    }

    #[inline]
    pub fn is_idle(&self) -> bool {
        self.voices.iter().all(|v| v.is_none())
    }
}
