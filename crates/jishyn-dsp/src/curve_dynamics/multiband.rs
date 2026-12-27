use super::{
    BakedTransferLut, CurveBandParams, CurveCompBand,
    band::{Delay, Stereo, clean, mix, rail},
    finite_clamped, rate, unit,
};
use crate::{
    fx::{butterworth_allpass_coeffs, dynamics::Lr4BandFilter, flush_denormal, track_idle},
    oversample::Biquad,
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MbBandCount {
    #[default]
    Three = 0,
    Four = 1,
}
impl MbBandCount {
    fn len(self) -> usize {
        if self == Self::Three { 3 } else { 4 }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct MbCurveCompParams {
    pub count: MbBandCount,
    pub xover_hz: [f32; 3],
    pub bands: [CurveBandParams; 4],
    pub master: CurveBandParams,
    pub mix: f32,
}
impl Default for MbCurveCompParams {
    fn default() -> Self {
        Self {
            count: MbBandCount::Three,
            xover_hz: [160., 1000., 4500.],
            bands: [CurveBandParams::default(); 4],
            master: CurveBandParams::default(),
            mix: 1.,
        }
    }
}
impl MbCurveCompParams {
    pub fn ordered_hz(&self, sr: f32) -> [f32; 3] {
        let [a, b, c] = self.xover_hz;
        let top = rate(sr) * 0.475;
        let lo = finite_clamped(a, 160., 40., 1000.);
        let mid = finite_clamped(b, 1000., 200., 6000.).clamp(lo + 40., top - 40.);
        let hi = finite_clamped(c, 4500., 1000., 16000.).clamp(mid + 40., top);
        [lo, mid, hi]
    }
    fn band_latency(&self, sr: f32) -> u32 {
        self.bands[..self.count.len()]
            .iter()
            .map(|b| b.latency_samples(sr))
            .max()
            .unwrap_or(0)
    }
    pub fn latency_samples(&self, sr: f32) -> u32 {
        self.band_latency(sr) + self.master.latency_samples(sr)
    }
}

#[derive(Default)]
struct Crossover {
    split: [Lr4BandFilter; 3],
    low_phase: Biquad,
    high_phase: Biquad,
}
impl Crossover {
    fn configure(&mut self, sr: f32, hz: [f32; 3]) {
        for (filter, f) in self.split.iter_mut().zip(hz) {
            filter.set_freq(sr as f64, f as f64);
        }
        // Each LR4 pair sums to a second-order allpass. Apply the other
        // half's phase response before the second split.
        self.low_phase
            .set_coeffs(butterworth_allpass_coeffs(sr as f64, hz[2] as f64));
        self.high_phase
            .set_coeffs(butterworth_allpass_coeffs(sr as f64, hz[0] as f64));
    }
    fn process(&mut self, x: f32, count: MbBandCount) -> [f32; 4] {
        let (lo, hi) = self.split[1].split(x);
        let hi = self.high_phase.process(hi);
        let (lo, c, d) = if count == MbBandCount::Four {
            let (c, d) = self.split[2].split(hi);
            (self.low_phase.process(lo), c, d)
        } else {
            (lo, hi, 0.)
        };
        let (a, b) = self.split[0].split(lo);
        [a, b, c, d].map(flush_denormal)
    }
    fn reset(&mut self) {
        for split in &mut self.split {
            split.reset();
        }
        self.low_phase.reset();
        self.high_phase.reset();
    }
}

#[derive(Default)]
pub struct MbCompTelemetry {
    pub bands: [std::sync::Arc<super::CurveBandTelemetry>; 5],
    pub spectrum: crate::EqTelemetry,
}
impl MbCompTelemetry {
    pub(crate) fn clear(&self) {
        self.spectrum.clear();
        for meter in &self.bands {
            meter.clear();
        }
    }
}

pub struct MultibandCurveComp {
    analyzer: crate::parametric_eq::Analyzer,
    gain: Option<f32>,
    sr: f32,
    mix_state: Option<f32>,
    slew: f32,
    count: MbBandCount,
    hz: [f32; 3],
    filters: [Crossover; 4],
    idle: u32,
    pub bands: [CurveCompBand; 4],
    pub master: CurveCompBand,
    align: [Delay; 4],
    dry: Delay,
    key: Delay,
}
impl MultibandCurveComp {
    pub fn new(sr: f32) -> Self {
        let sr = rate(sr);
        Self {
            sr,
            analyzer: crate::parametric_eq::Analyzer::for_rate(sr),
            gain: None,
            mix_state: None,
            slew: 1. - (-1000. / sr).exp(),
            count: MbBandCount::Three,
            hz: [0.; 3],
            filters: Default::default(),
            idle: 0,
            bands: std::array::from_fn(|_| CurveCompBand::new(sr)),
            master: CurveCompBand::new(sr),
            align: std::array::from_fn(|_| Delay::new(1)),
            dry: Delay::new(2),
            key: Delay::new(1),
        }
    }
    pub fn reset(&mut self) {
        self.analyzer.reset();
        self.gain = None;
        self.idle = 0;
        self.mix_state = None;
        for f in &mut self.filters {
            f.reset();
        }
        for delay in &mut self.align {
            delay.reset();
        }
        self.dry.reset();
        self.key.reset();
        for b in &mut self.bands {
            b.reset();
        }
        self.master.reset();
    }
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = rate(sr);
        self.analyzer.set_sample_rate(self.sr);
        self.slew = 1. - (-1000. / self.sr).exp();
        self.hz = [0.; 3];
        for b in &mut self.bands {
            b.set_sample_rate(sr);
        }
        self.master.set_sample_rate(sr);
        self.reset();
    }
    pub fn latency_samples(&self, p: &MbCurveCompParams) -> u32 {
        p.latency_samples(self.sr)
    }
    /// Indices 0 through 3 correspond to the numbered bands. Index 4 is always MASTER.
    pub fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        det_l: f32,
        det_r: f32,
        p: &MbCurveCompParams,
        luts: [&BakedTransferLut; 5],
    ) -> (f32, f32) {
        self.process_metered([in_l, in_r], [det_l, det_r], p, luts, 1., None)
    }
    pub fn process_metered(
        &mut self,
        input: Stereo,
        key: Stereo,
        p: &MbCurveCompParams,
        luts: [&BakedTransferLut; 5],
        gain: f32,
        meters: Option<&MbCompTelemetry>,
    ) -> (f32, f32) {
        let [in_l, in_r] = input;
        let [det_l, det_r] = key;
        if self.count != p.count {
            self.count = p.count;
            self.bands[3].reset();
            self.align[3].reset();
            for f in &mut self.filters {
                f.split[2].reset();
                f.low_phase.reset();
            }
        }
        let hz = p.ordered_hz(self.sr);
        if self.hz != hz {
            self.hz = hz;
            for f in &mut self.filters {
                f.configure(self.sr, hz);
            }
        }
        let [l, r, dl, dr] = [in_l, in_r, det_l, det_r].map(clean);
        track_idle(&mut self.idle, l.abs().max(dl.abs()), r.abs().max(dr.abs()));
        if self.idle == self.sr as u32 {
            for f in &mut self.filters {
                f.reset();
            }
        }
        let [left, right, key_l, key_r] =
            std::array::from_fn(|i| self.filters[i].process([l, r, dl, dr][i], p.count));
        let bands = &p.bands[..p.count.len()];
        let solo = bands.iter().any(|b| b.solo);
        let listen = bands.iter().any(|b| b.sc_listen);
        let latency = p.band_latency(self.sr);
        let mut sum: Stereo = [0.; 2];
        let mut dry: Stereo = [0.; 2];
        for (i, b) in bands.iter().enumerate() {
            let (x, y) = (left[i], right[i]);
            let (kl, kr) = if b.external_sc {
                (key_l[i], key_r[i])
            } else {
                (x, y)
            };
            let (a, c) = self.bands[i].process_metered(
                [x, y],
                [kl, kr],
                b,
                luts[i],
                meters.map(|m| m.bands[i].as_ref()),
            );
            let aligned = self.align[i].tap([a, c], latency - b.latency_samples(self.sr));
            let audible = if listen { b.sc_listen } else { !solo || b.solo };
            if b.mute || !audible {
                continue;
            }
            for ch in 0..2 {
                sum[ch] += aligned[ch];
                // The parallel tap must carry the same crossover phase as the wet path.
                dry[ch] += [x, y][ch];
            }
        }
        let dry = self
            .dry
            .tap(dry, latency + p.master.latency_samples(self.sr));
        let key = self.key.tap([dl, dr], latency);
        let [kl, kr] = if p.master.external_sc { key } else { sum };
        // Keep MASTER running during audition so its filters and delays stay current.
        let (a, b) = self.master.process_metered(
            sum,
            [kl, kr],
            &p.master,
            luts[4],
            meters.map(|m| m.bands[4].as_ref()),
        );
        let target = unit(p.mix);
        let parallel = if self.idle >= self.sr as u32 {
            self.mix_state = None;
            target
        } else {
            let state = self.mix_state.get_or_insert(target);
            *state = flush_denormal(*state + (target - *state) * self.slew);
            *state
        };
        let [l, r] = if listen && !p.master.sc_listen {
            sum.map(rail)
        } else if p.master.sc_listen || p.master.mute {
            [a, b]
        } else {
            mix(dry, [a, b], parallel)
        };
        let level = self.gain.get_or_insert(gain);
        *level += (gain - *level) * self.slew;
        let out = [clean(l * *level), clean(r * *level)];
        if let Some(m) = meters {
            m.spectrum
                .sample_rate
                .store(self.sr.to_bits(), std::sync::atomic::Ordering::Relaxed);
            self.analyzer.analyze(input.map(clean), out, &m.spectrum);
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CurveDynamicsMode, TransferCurve};
    #[test]
    fn global_mix_step_takes_one_millisecond_per_time_constant() {
        let lut = TransferCurve::default().bake();
        let mut mb = MultibandCurveComp::new(48000.);
        let mut p = MbCurveCompParams::default();
        p.master.ceiling_db = Some(-96.);
        for sr in [44100., 96000.] {
            mb.set_sample_rate(sr);
            p.mix = 0.;
            for _ in 0..4800 {
                mb.process_sample(1., 1., 0., 0., &p, [&lut; 5]);
            }
            p.mix = 1.;
            for i in 1..=(sr * 0.001).round() as usize {
                let y = mb.process_sample(1., 1., 0., 0., &p, [&lut; 5]).0;
                let expected = (-1000. * i as f32 / sr).exp();
                assert!((y - expected).abs() < 0.001, "{sr} {i} {y}");
            }
        }
    }
    #[test]
    fn flat_reconstruction() {
        let lut = TransferCurve::default().bake();
        let mut p = MbCurveCompParams::default();
        let mut mb = MultibandCurveComp::new(48000.);
        for sr in [44100., 48000., 96000.] {
            mb.set_sample_rate(sr);
            let frames = (sr * 0.1) as usize;
            for count in [MbBandCount::Three, MbBandCount::Four] {
                p.count = count;
                for hz in [30., 160., 500., 1000., 2500., 4500., 10000., 18000.] {
                    mb.reset();
                    let mut power = 0.;
                    for i in 0..2 * frames {
                        let x = (std::f64::consts::TAU * hz * i as f64 / sr as f64).sin() as f32;
                        let y = mb.process_sample(x, x, 0., 0., &p, [&lut; 5]).0;
                        if i >= frames {
                            power += y * y;
                        }
                    }
                    assert!(
                        (10. * (2. * power / frames as f32).log10()).abs() < 0.05,
                        "{sr} {count:?} {hz} {power}"
                    );
                }
            }
        }
    }
    #[test]
    fn mixed_mode_alignment_and_master() {
        let mut p = MbCurveCompParams::default();
        p.bands[1].mode = CurveDynamicsMode::Shape;
        p.bands[1].lookahead_ms = 10.;
        p.bands[3].lookahead_ms = 10.;
        p.mix = 0.65;
        let mut delayed = p;
        delayed.bands[0].lookahead_ms = 5.;
        delayed.master.lookahead_ms = 2.;
        let lut = TransferCurve::default().bake();
        let mut a = MultibandCurveComp::new(48000.);
        let mut b = MultibandCurveComp::new(48000.);
        for (sr, latency) in [(44100., 309), (48000., 336), (96000., 672)] {
            a.set_sample_rate(sr);
            b.set_sample_rate(sr);
            assert_eq!(a.latency_samples(&p), 0);
            assert_eq!(b.latency_samples(&delayed), latency);
            for i in 0..3000 {
                let x = if i == latency { 0.5 } else { 0. };
                let y = if i == 0 { 0.5 } else { 0. };
                let reference = a.process_sample(x, x, 0., 0., &p, [&lut; 5]);
                let actual = b.process_sample(y, y, 0., 0., &delayed, [&lut; 5]);
                assert!(
                    (reference.0 - actual.0).abs() < 1e-6,
                    "{sr} {i} {actual:?} {reference:?}"
                );
            }
        }
    }
    #[test]
    fn reactivating_band_four_discards_old_audio() {
        let lut = TransferCurve::default().bake();
        let mut mb = MultibandCurveComp::new(48000.);
        let mut p = MbCurveCompParams::default();
        p.count = MbBandCount::Four;
        p.bands[3].lookahead_ms = 5.;
        p.bands[3].solo = true;
        mb.process_sample(1., 1., 0., 0., &p, [&lut; 5]);
        p.count = MbBandCount::Three;
        for _ in 0..4800 {
            mb.process_sample(0., 0., 0., 0., &p, [&lut; 5]);
        }
        p.count = MbBandCount::Four;
        for _ in 0..480 {
            let (l, r) = mb.process_sample(0., 0., 0., 0., &p, [&lut; 5]);
            assert!(l.abs().max(r.abs()) < 1e-6);
        }
    }
    #[test]
    fn ordering_toggle_and_audition() {
        let lut = TransferCurve::default().bake();
        let mut mb = MultibandCurveComp::new(48000.);
        let mut p = MbCurveCompParams {
            xover_hz: [1000., 200., 1000.],
            ..Default::default()
        };
        assert_eq!(p.ordered_hz(48000.), [1000., 1040., 1080.]);
        p.xover_hz = [160., 1000., 4500.];
        let mut run = |p: &MbCurveCompParams, hz: f32| {
            let mut power = 0.;
            for i in 0..4800 {
                let x = (std::f32::consts::TAU * hz * i as f32 / 48000.).sin();
                let y = mb.process_sample(x, x, 0.25, 0.25, p, [&lut; 5]).0;
                if i >= 2400 {
                    power += y * y;
                }
            }
            power / 2400.
        };
        for i in 0..2 {
            p.bands[i].solo = true;
            let hz = [40., 400.][i];
            for count in [MbBandCount::Three, MbBandCount::Four, MbBandCount::Three] {
                p.count = count;
                assert!(run(&p, hz) > 0.38);
                assert!(run(&p, 6000.) < 0.001);
            }
            p.bands[i].solo = false;
        }
        p.bands[0].mute = true;
        assert!(run(&p, 40.) < 0.001);
        p.bands[0].mute = false;
        p.bands[0].external_sc = true;
        p.bands[0].sc_listen = true;
        p.bands[0].sc_gain_db = 6.;
        assert!((run(&p, 6000.) - 0.249).abs() < 0.002);
        p.mix = 0.;
        p.master.mode = CurveDynamicsMode::Shape;
        p.master.ceiling_db = Some(-24.);
        assert!((run(&p, 6000.) - 0.249).abs() < 0.002);
        p.master.mute = true;
        assert!((run(&p, 6000.) - 0.249).abs() < 0.002);
    }
}
