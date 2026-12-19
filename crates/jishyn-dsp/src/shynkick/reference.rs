use super::{LoadedSample, SampleReceiver, SampleSwapQueue, decode_wav_file, flush_denormal};
use std::{path::Path, sync::Arc};

#[derive(Debug)]
pub struct ReferenceAnalysis {
    pub sample: LoadedSample,
    pub waveform_bins: [f32; 1024],
    pub pitch_trace: Vec<(f32, f32)>,
    pub peak_linear: f32,
}

pub fn analyze_reference_wav(path: &Path, target_sr: u32) -> Result<ReferenceAnalysis, String> {
    let sample = decode_wav_file(path, Some(target_sr))?;
    let mut waveform_bins = [0f32; 1024];
    let n = sample.samples_l.len();
    let bin_count = waveform_bins.len();
    let mono = |i: usize| (sample.samples_l[i] + sample.samples_r[i]) * 0.5;
    if n < bin_count {
        for (b, bin) in waveform_bins.iter_mut().enumerate() {
            *bin = mono(b * n / bin_count);
        }
    } else {
        for i in 0..n {
            let v = mono(i);
            let bin = &mut waveform_bins[i * bin_count / n];
            if v.abs() > bin.abs() {
                *bin = v;
            }
        }
    }
    let peak_linear = sample.preview_peaks.iter().copied().fold(0., f32::max);
    // Cache the full editable length so extending the envelope needs no new I/O.
    let channel = if sample.samples_l.iter().any(|v| v.abs() == peak_linear) {
        &sample.samples_l
    } else {
        &sample.samples_r
    };
    let pitch_trace = estimate_pitch_trace(channel, sample.sample_rate, 4000.);
    Ok(ReferenceAnalysis {
        sample,
        waveform_bins,
        peak_linear,
        pitch_trace,
    })
}

/// Normalized autocorrelation of two 20 ms windows centered symmetrically
/// around each timestamp. Lag context extends beyond the window for bass.
pub fn estimate_pitch_trace(samples: &[f32], sr: f32, global_len_ms: f32) -> Vec<(f32, f32)> {
    let mut trace = Vec::new();
    if !sr.is_finite() || sr < 4000. {
        return trace;
    }
    let stride = (sr / 12000.).floor().max(1.) as usize;
    let rate = sr / stride as f32;
    let data: Vec<f32> = samples
        .chunks_exact(stride)
        .take((rate * 4.1) as usize)
        .map(|s| s.iter().sum::<f32>() / stride as f32)
        .collect();
    let width = (rate * 0.020).round() as usize;
    let mut time = 10.;
    while time <= global_len_ms.min(4000.) {
        let center = (time * rate / 1000.).round() as usize;
        if center + width / 2 >= data.len() {
            break;
        }
        let score = |lag: usize| {
            let start = center.saturating_sub((width + lag) / 2);
            let end = (center + width.div_ceil(2))
                .saturating_sub(lag / 2)
                .min(data.len().saturating_sub(lag));
            if end < start + width / 2 {
                return 0.;
            }
            let mut dot = 0.;
            let mut power = 0.;
            for i in start..end {
                let a = data[i];
                let b = data[i + lag];
                dot += a * b;
                power += a * a + b * b;
            }
            2. * dot / power.max(1e-8)
        };
        let first = ((rate / 2000.).floor() as usize).max(2);
        let mut left = score(first - 1);
        let mut mid = score(first);
        for lag in first..=(rate / 20.).ceil() as usize {
            let right = score(lag + 1);
            if mid >= 0.65 && mid > left && mid >= right {
                let delta = 0.5 * (left - right) / (left - 2. * mid + right);
                let hz = rate / (lag as f32 + delta);
                if (19.9..=2010.).contains(&hz) {
                    trace.push((time, hz.clamp(20., 2000.)));
                }
                break;
            }
            left = mid;
            mid = right;
        }
        time += if time < 80. { 2.5 } else { 5. };
    }
    trace
}

#[derive(Default)]
pub struct ReferenceAuditionState {
    receiver: SampleReceiver<ReferenceAnalysis>,
    current: Option<Arc<ReferenceAnalysis>>,
    position: Option<i64>,
    gain: f32,
}
impl ReferenceAuditionState {
    pub fn queue(&self) -> Arc<SampleSwapQueue<ReferenceAnalysis>> {
        self.receiver.queue()
    }
    pub fn begin_block(&mut self, playing: bool, enabled: bool) {
        self.receiver.install(|_, next| {
            std::mem::swap(&mut self.current, next);
            self.position = None;
        });
        if playing || !enabled {
            self.position = None;
        }
    }
    pub fn trigger(&mut self, offset_ms: f32, gain: f32) {
        if let Some(r) = &self.current {
            self.position =
                Some(-(offset_ms.clamp(-50., 100.) * r.sample.sample_rate / 1000.).round() as i64);
            self.gain = gain;
        }
    }
    pub fn active(&self) -> bool {
        self.position.is_some()
    }
    pub fn process_sample(&mut self, playing: bool, gain: f32, smoothing: f32) -> [f32; 2] {
        if playing {
            self.position = None;
        }
        let (Some(i), Some(r)) = (self.position, &self.current) else {
            return [0.; 2];
        };
        self.gain += (gain - self.gain) * smoothing;
        let s = &r.sample;
        self.position = (i + 1 < s.samples_l.len() as i64).then_some(i + 1);
        if i < 0 || i >= s.samples_l.len() as i64 {
            return [0.; 2];
        }
        [s.samples_l[i as usize], s.samples_r[i as usize]].map(|x| flush_denormal(x * self.gain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_wav_fills_every_waveform_bin() {
        let path = std::env::temp_dir().join(format!("reference-short-{}.wav", std::process::id()));
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..480 {
            writer.write_sample(-0.25f32).unwrap();
            writer.write_sample(-0.75f32).unwrap();
        }
        writer.finalize().unwrap();
        let analysis = analyze_reference_wav(&path, 48000).unwrap();
        std::fs::remove_file(path).unwrap();
        for (i, bin) in analysis.waveform_bins.iter().enumerate() {
            assert_eq!(*bin, -0.5, "bin {i}");
        }
    }

    #[test]
    fn sweep_wav() {
        let path = std::env::temp_dir().join(format!("reference-{}.wav", std::process::id()));
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        let mut phase = 0f64;
        let hz = |t: f32| 400. * (0.125f32).powf(t / 1000.);
        for i in 0..48000 {
            writer.write_sample(phase.sin() as f32).unwrap();
            phase += std::f64::consts::TAU * hz(i as f32 / 48.) as f64 / 48000.;
        }
        writer.finalize().unwrap();
        let r = analyze_reference_wav(&path, 48000).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(r.pitch_trace.len() > 195);
        for (t, f) in r.pitch_trace {
            assert!((f / hz(t) - 1.).abs() <= 0.05, "{t} ms: {f}");
        }
    }
    #[test]
    fn unvoiced_frames_are_omitted() {
        let mut seed = 123u32;
        let noise: Vec<_> = (0..4800)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as i32 as f32 / i32::MAX as f32
            })
            .collect();
        assert!(estimate_pitch_trace(&noise, 48000., 100.).is_empty());
        assert!(estimate_pitch_trace(&[0.; 4800], 48000., 100.).is_empty());
    }
    #[test]
    fn playing_cancels_reference() {
        let mut state = ReferenceAuditionState::default();
        state
            .queue()
            .enqueue(
                0,
                Some(Arc::new(ReferenceAnalysis {
                    sample: LoadedSample::new(vec![1.; 8], vec![1.; 8], 48000., String::new()),
                    waveform_bins: [1.; 1024],
                    peak_linear: 1.,
                    pitch_trace: vec![],
                })),
            )
            .unwrap();
        state.begin_block(false, true);
        state.trigger(0., 1.);
        assert_eq!(state.process_sample(false, 1., 1.), [1.; 2]);
        assert_eq!(state.process_sample(true, 1., 1.), [0.; 2]);
        assert_eq!(state.process_sample(false, 1., 1.), [0.; 2]);
    }
}
