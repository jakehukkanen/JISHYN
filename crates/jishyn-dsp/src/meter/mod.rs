//! Real-time analysis for the standalone meter. All display data flows through preallocated slots.
mod loudness;
mod oscilloscope;
mod spectrum;
mod telemetry;
use std::sync::Arc;
pub use telemetry::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecChannel {
    Stereo,
    Lr,
    MidSide,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecFftSize {
    Fft2048,
    Fft4096,
    Fft8192,
    Fft16384,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecSmooth {
    Off,
    Oct24,
    Oct12,
    Oct6,
    Oct3,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecTilt {
    Db0,
    Db1_5,
    Db3,
    Db4_5,
    Db6,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeChannel {
    Stereo,
    LrSplit,
    MidSide,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeTrigger {
    Free,
    Rising,
    Falling,
    Pitch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeSyncDiv {
    Div1_16,
    Div1_8,
    Div1_4,
    Div1_2,
    Bar1,
    Bar2,
    Bar4,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeAmp {
    X0_5,
    X1,
    X2,
    X4,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorscopeMode {
    Lissajous,
    Polar,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoudnessTarget {
    Stream14,
    Target16,
    Ebu23,
    Club9,
    Custom,
}

#[derive(Clone, Copy)]
pub struct MeterProcessParams {
    pub freeze: bool,
    pub ext_overlay: bool,
    pub spec_ch: SpecChannel,
    pub spec_fft: SpecFftSize,
    pub spec_avg_ms: f32,
    pub spec_smooth: SpecSmooth,
    pub spec_tilt: SpecTilt,
    pub spec_peak: bool,
    pub scope_ch: ScopeChannel,
    pub scope_trig: ScopeTrigger,
    pub scope_sync: bool,
    pub scope_time_ms: f32,
    pub scope_time_div: ScopeSyncDiv,
    pub scope_amp: ScopeAmp,
    pub scope_peak: bool,
    pub vec_mode: VectorscopeMode,
    pub loud_target: LoudnessTarget,
    pub loud_custom: f32,
    pub loud_auto_rst: bool,
    pub tempo: f64,
    pub playing: bool,
}
impl Default for MeterProcessParams {
    fn default() -> Self {
        Self {
            freeze: false,
            ext_overlay: false,
            spec_ch: SpecChannel::Stereo,
            spec_fft: SpecFftSize::Fft4096,
            spec_avg_ms: 1000.0,
            spec_smooth: SpecSmooth::Off,
            spec_tilt: SpecTilt::Db3,
            spec_peak: true,
            scope_ch: ScopeChannel::Stereo,
            scope_trig: ScopeTrigger::Rising,
            scope_sync: false,
            scope_time_ms: 20.0,
            scope_time_div: ScopeSyncDiv::Div1_4,
            scope_amp: ScopeAmp::X1,
            scope_peak: false,
            vec_mode: VectorscopeMode::Lissajous,
            loud_target: LoudnessTarget::Stream14,
            loud_custom: -14.0,
            loud_auto_rst: true,
            tempo: 120.,
            playing: false,
        }
    }
}
use std::sync::atomic::Ordering::AcqRel;
pub struct MeterEngine {
    telemetry: Arc<MeterTelemetry>,
    back: u8,
    sr: f32,
    elapsed: usize,
    playing: bool,
    frame: u64,
    scope: oscilloscope::Scope,
    spectrum: spectrum::Spectrum,
    loud: loudness::Loudness,
}
impl MeterEngine {
    pub fn new(sr: f32) -> Self {
        Self {
            telemetry: Arc::default(),
            back: 2,
            sr,
            elapsed: 0,
            playing: false,
            frame: 0,
            scope: oscilloscope::Scope::new(sr),
            spectrum: spectrum::Spectrum::new(),
            loud: loudness::Loudness::new(sr),
        }
    }
    pub fn telemetry(&self) -> Arc<MeterTelemetry> {
        self.telemetry.clone()
    }
    pub fn initialize(&mut self, sr: f32) {
        if sr != self.sr {
            self.scope = oscilloscope::Scope::new(sr);
        } else {
            self.scope.clear();
        }
        self.sr = sr;
        self.spectrum.last = None;
        self.elapsed = 0;
        self.playing = false;
        self.loud = loudness::Loudness::new(sr);
    }
    pub fn process(
        &mut self,
        left: &[f32],
        right: &[f32],
        aux: Option<(&[f32], &[f32])>,
        p: &MeterProcessParams,
    ) {
        let t = &self.telemetry;
        let start = p.playing && !self.playing && p.loud_auto_rst;
        self.playing = p.playing;
        if start {
            t.reset()
        }
        if p.freeze {
            return;
        }
        if t.reset_loudness.swap(false, AcqRel) {
            self.loud = loudness::Loudness::new(self.sr)
        }
        if t.reset_clips.swap(false, AcqRel) {
            self.loud.levels.clips = [0; 2]
        }
        if t.reset_peaks.swap(false, AcqRel) {
            self.spectrum.peaks = [[-150.; 320]; 2];
            self.scope.last = None;
        }
        let hop = (self.sr / 40.).round() as usize;
        for (i, (&l, &r)) in left.iter().zip(right).enumerate() {
            let (a, b) = aux.map_or((0., 0.), |(a, b)| {
                (
                    a.get(i).copied().unwrap_or_default(),
                    b.get(i).copied().unwrap_or_default(),
                )
            });
            let v = [l, r, a, b].map(|x| {
                if x.is_normal() {
                    x.clamp(-1e6, 1e6)
                } else {
                    0.
                }
            });
            self.loud.push([v[0], v[1]]);
            self.scope.push(v);
            self.elapsed += 1;
            if self.elapsed >= hop {
                self.elapsed = 0;
                self.frame = self.frame.wrapping_add(1);
                t.publish(&mut self.back, |s| {
                    s.frame = self.frame;
                    s.levels = self.loud.levels;
                    self.scope.render(self.sr, p, s);
                    self.spectrum.render(&self.scope, self.sr, hop, p, s);
                });
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    #[test]
    fn freeze_reset_and_sidechain() {
        let mut engine = MeterEngine::new(48000.);
        let mut p = MeterProcessParams {
            ext_overlay: true,
            ..Default::default()
        };
        let x = [1.1; 4800];
        let zero = [0.; 4800];
        let t = engine.telemetry();
        engine.process(&x, &x, Some((&x, &zero)), &p);
        t.read(|s| {
            assert_eq!(s.frame, 4);
            assert_eq!(s.points[1][511], [1.1, 0.]);
            assert_eq!(s.levels.clips, [2, 2]);
        });
        p.freeze = true;
        engine.process(&zero, &zero, None, &p);
        t.read(|s| assert_eq!(s.frame, 4));
        p.freeze = false;
        p.playing = true;
        engine.process(&zero, &zero, None, &p);
        t.read(|s| {
            assert_eq!(s.frame, 8);
            assert_eq!(s.levels.clips, [0, 0]);
            assert!(s.levels.plr().is_none());
        });
    }
    #[test]
    fn loudness_bs1770_1khz_calibration() {
        for sr in [44100, 48000] {
            for (amp, mono, expected) in [(1., false, 0.), (0.1, false, -20.), (1., true, -3.01)] {
                let mut l = loudness::Loudness::new(sr as f32);
                for i in 0..sr {
                    let x = amp * (TAU * 1000. * i as f32 / sr as f32).sin();
                    l.push([x, if mono { 0. } else { x }]);
                }
                assert!(
                    (l.levels.integrated - expected).abs() < 0.15,
                    "{}",
                    l.levels.integrated
                );
            }
        }
    }
    #[test]
    fn loudness_gating_and_lra() {
        let mut l = loudness::Loudness::new(48000.);
        for gain in [0., 0.001, 0.1, 0.] {
            for i in 0..288000 {
                l.push([gain * (TAU * (i % 48) as f32 / 48.).sin(); 2]);
            }
            if gain == 0. && l.levels.max[0].is_infinite() {
                assert!(l.levels.plr().is_none())
            }
        }
        assert!((l.levels.integrated + 20.).abs() < 0.5);
        assert!(l.levels.lra > 1.);
    }
    #[test]
    fn true_peak_intersample_overshoot() {
        let mut l = loudness::Loudness::new(48000.);
        // sin(pi/4 + n*pi/2) normalized to unit sample peak.
        for i in 0..4800 {
            l.push([if i % 4 < 2 { 1. } else { -1. }; 2]);
        }
        assert!((l.levels.max[0] - 3.01).abs() < 0.15, "{}", l.levels.max[0]);
    }
    #[test]
    fn oscilloscope_pitch_and_edge_trigger() {
        let mut scope = oscilloscope::Scope::new(48000.);
        let mut s = MeterSnapshot::default();
        let mut p = MeterProcessParams {
            scope_time_ms: 5.,
            ..Default::default()
        };
        for i in 0..48000 {
            scope.push([(TAU * 220. * i as f32 / 48000.).sin(); 4]);
            if i > 30000 && i % 337 == 0 {
                for t in [
                    ScopeTrigger::Rising,
                    ScopeTrigger::Falling,
                    ScopeTrigger::Pitch,
                ] {
                    p.scope_trig = t;
                    scope.render(48000., &p, &mut s);
                    assert!(s.wave[0][0][0].abs() < 0.001);
                    assert_eq!(s.wave[0][1][0] < 0., t == ScopeTrigger::Falling);
                }
            }
        }
        p.scope_sync = true;
        p.tempo = 100.;
        scope.render(48000., &p, &mut s);
        assert_eq!(s.samples, 28800);
        p.scope_time_div = ScopeSyncDiv::Bar4;
        scope.render(48000., &p, &mut s);
        assert_eq!(s.samples, 460800);
        assert!(s.wave[0].iter().any(|e| e[1] > 0.99999));
    }
    #[test]
    fn spectrum_tilt_smoothing_and_correlation() {
        let mut scope = oscilloscope::Scope::new(48000.);
        let mut spec = spectrum::Spectrum::new();
        let mut s = MeterSnapshot::default();
        let mut p = MeterProcessParams {
            spec_tilt: SpecTilt::Db0,
            ..Default::default()
        };
        for (phase, corr) in [(0., 1.), (0.5, -1.), (0.25, 0.)] {
            for i in 0..4096 {
                let t = (i % 32) as f32 / 32.;
                scope.push([(TAU * t).sin(), (TAU * (t + phase)).sin(), 0., 0.]);
            }
            scope.render(32000., &p, &mut s);
            assert!((s.correlation - corr).abs() < 0.001);
        }
        let bin = |f: f32| ((f / 20.).log10() * 319. / 3.).round() as usize;
        spec.render(&scope, 32000., 800, &p, &mut s);
        let k = bin(1000.);
        assert!(s.spectrum[0][k].abs() < 0.05);
        p.spec_tilt = SpecTilt::Db3;
        spec.render(&scope, 32000., 800, &p, &mut s);
        assert!(s.spectrum[0][k].abs() < 0.05);
        let side = s.spectrum[0][k + 3];
        p.spec_smooth = SpecSmooth::Oct3;
        spec.render(&scope, 32000., 800, &p, &mut s);
        assert!(s.spectrum[0][k + 3] > side + 10.);
        for i in 0..4096 {
            scope.push([(TAU * (i % 16) as f32 / 16.).sin(); 4])
        }
        spec.last = None;
        p.spec_smooth = SpecSmooth::Off;
        spec.render(&scope, 32000., 800, &p, &mut s);
        assert!((s.spectrum[0][bin(2000.)] - 3.).abs() < 0.06);
    }
    #[test]
    fn spectrum_low_frequencies_interpolate_smoothly_without_stair_steps() {
        let mut scope = oscilloscope::Scope::new(48000.);
        let mut spec = spectrum::Spectrum::new();
        let mut s = MeterSnapshot::default();
        for i in 0..8192 {
            let x = (TAU * 55. * i as f32 / 48000.).sin();
            scope.push([x, x, 0., 0.]);
        }
        for smooth in [SpecSmooth::Off, SpecSmooth::Oct12, SpecSmooth::Oct3] {
            let p = MeterProcessParams {
                spec_smooth: smooth,
                spec_tilt: SpecTilt::Db0,
                ..Default::default()
            };
            spec.last = None;
            spec.render(&scope, 48000., 1200, &p, &mut s);
            // Between 35 Hz and 90 Hz (multiple display bins per FFT bin), the main lobe
            // should rise and fall smoothly rather than forming flat nearest-neighbor plateaus.
            let lo = ((35f32 / 20.).log10() * 319. / 3.).round() as usize;
            let hi = ((90f32 / 20.).log10() * 319. / 3.).round() as usize;
            let slice = &s.spectrum[0][lo..=hi];
            let peak_idx = slice
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
            assert!(slice[peak_idx] > -3., "{smooth:?} peak={}", slice[peak_idx]);
            // Adjacent points along the rising/falling flank should not hold identical values.
            let flat_steps = slice
                .windows(2)
                .filter(|w| w[0] > -60. && (w[1] - w[0]).abs() < 1e-4)
                .count();
            assert!(
                flat_steps <= 1,
                "{smooth:?} had {flat_steps} flat stair-step segments in low frequencies"
            );
            // No sharp vertical cliffs between adjacent low-frequency display bins.
            let max_step = slice
                .windows(2)
                .filter(|w| w[0] > -60. && w[1] > -60.)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0f32, f32::max);
            assert!(
                max_step < 10.,
                "{smooth:?} max adjacent low-freq jump {max_step:.2} dB"
            );
        }
    }
    #[test]
    fn spectrum_integrated_power_stays_flat_up_to_nyquist() {
        let n = 4096usize;
        let nyquist = n / 2;
        let flat = vec![1.0_f32; nyquist + 1];
        for sr in [44100.0_f32, 32000.0_f32] {
            for width in [24.0_f32, 12.0, 6.0, 3.0] {
                let ratio = 2f32.powf(0.5 / width);
                for i in 0..320 {
                    let f = spectrum::frequency(i);
                    let bin = f * n as f32 / sr;
                    if bin > nyquist as f32 {
                        continue;
                    }
                    let p = spectrum::integrated_power(&flat, bin, ratio, nyquist);
                    let db = 10. * p.max(1e-16).log10();
                    assert!(
                        db.abs() < 0.01,
                        "sr={sr} width=1/{width} f={f:.1} Hz drifted to {db:.4} dB"
                    );
                }
            }
        }
    }
}
