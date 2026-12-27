use super::{
    BakedTransferLut, MAX_CURVE_LOOKAHEAD_SAMPLES, curve_lookahead_samples,
    curve_lookahead_to_norm, finite_clamped, rate, unit,
};
use crate::{
    DcBlocker,
    fx::{flush_denormal, track_idle},
    oversample::{Biquad, BiquadCoeffs, Oversampler4x},
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum CurveDynamicsMode {
    #[default]
    Comp = 0,
    Shape = 1,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum CurvePolarityMode {
    #[default]
    Sym = 0,
    Asym = 1,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum DetectorFilterMode {
    #[default]
    Off = 0,
    Hp = 1,
    Bp = 2,
    Lp = 3,
}

/// Physical units except for link, RMS blend and mix (fractions).
#[derive(Clone, Copy, Debug)]
pub struct CurveBandParams {
    pub mode: CurveDynamicsMode,
    pub polarity: CurvePolarityMode,
    pub enabled: bool,
    pub solo: bool,
    pub mute: bool,
    pub sc_listen: bool,
    /// The detector arguments carry the external key instead of a copy of the input.
    pub external_sc: bool,
    pub sc_gain_db: f32,
    pub sc_filter: DetectorFilterMode,
    pub sc_freq_hz: f32,
    pub in_gain_db: f32,
    pub out_gain_db: f32,
    pub rms_blend: f32,
    pub stereo_link: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub lookahead_ms: f32,
    /// Optional wet output ceiling in dBFS, before parallel mixing.
    pub ceiling_db: Option<f32>,
    pub dc_block: bool,
    pub width_pct: f32,
    pub mix: f32,
}
impl Default for CurveBandParams {
    fn default() -> Self {
        Self {
            mode: CurveDynamicsMode::Comp,
            polarity: CurvePolarityMode::Sym,
            enabled: true,
            solo: false,
            mute: false,
            sc_listen: false,
            external_sc: false,
            sc_gain_db: 0.,
            sc_filter: DetectorFilterMode::Off,
            sc_freq_hz: 100.,
            in_gain_db: 0.,
            out_gain_db: 0.,
            rms_blend: 0.,
            stereo_link: 1.,
            attack_ms: 10.,
            release_ms: 100.,
            lookahead_ms: 0.,
            ceiling_db: None,
            dc_block: true,
            width_pct: 100.,
            mix: 1.,
        }
    }
}
impl CurveBandParams {
    pub fn latency_samples(&self, sr: f32) -> u32 {
        if self.enabled && self.mode == CurveDynamicsMode::Comp {
            curve_lookahead_samples(sr, curve_lookahead_to_norm(self.lookahead_ms))
        } else {
            0
        }
    }
}

const HISTORY: usize = 256;
/// Single writer. One atomic word per frame, 0.25 dB resolution.
pub struct CurveHistoryRing {
    frames: [AtomicU32; HISTORY],
    written: AtomicU32,
}
impl Default for CurveHistoryRing {
    fn default() -> Self {
        Self {
            frames: std::array::from_fn(|_| AtomicU32::new(0)),
            written: AtomicU32::new(0),
        }
    }
}
impl CurveHistoryRing {
    fn push(&self, input: f32, output: f32, gr: f32) {
        let pack = |v: f32| ((v + 160.) * 4.).round().clamp(0., 1023.) as u32;
        let i = self.written.load(Ordering::Relaxed);
        self.frames[i as usize % HISTORY].store(
            pack(input) | (pack(output) << 10) | (pack(gr) << 20),
            Ordering::Relaxed,
        );
        self.written.store(i.wrapping_add(1), Ordering::Release);
    }
    /// Zero is the newest frame. Returns input, output and reduction in dB.
    pub fn frame(&self, age: usize) -> Option<(f32, f32, f32)> {
        let n = self.written.load(Ordering::Acquire) as usize;
        if age >= HISTORY || age >= n {
            return None;
        }
        let word = self.frames[(n - 1 - age) % HISTORY].load(Ordering::Relaxed);
        let unpack = |shift: u32| ((word >> shift) & 1023) as f32 * 0.25 - 160.;
        Some((unpack(0), unpack(10), unpack(20)))
    }
}
pub struct CurveBandTelemetry {
    meters: [AtomicU32; 4],
    pub history: CurveHistoryRing,
}
impl Default for CurveBandTelemetry {
    fn default() -> Self {
        Self {
            meters: [-160_f32, -160., -160., 0.].map(|v| AtomicU32::new(v.to_bits())),
            history: CurveHistoryRing::default(),
        }
    }
}
impl CurveBandTelemetry {
    pub(crate) fn clear(&self) {
        for (meter, db) in self.meters.iter().zip([-160_f32, -160., -160., 0.]) {
            meter.store(db.to_bits(), Ordering::Relaxed);
        }
        self.history.written.store(0, Ordering::Release);
    }

    /// Positive (or linked) input, negative input, output and gain reduction in dB.
    pub fn levels_db(&self) -> [f32; 4] {
        std::array::from_fn(|i| f32::from_bits(self.meters[i].load(Ordering::Relaxed)))
    }
}

pub(super) type Stereo = [f32; 2];
pub(super) struct Delay {
    data: Box<[Stereo]>,
    head: usize,
}
impl Delay {
    pub(super) fn new(stages: usize) -> Self {
        Self {
            data: vec![[0.; 2]; MAX_CURVE_LOOKAHEAD_SAMPLES * stages].into_boxed_slice(),
            head: 0,
        }
    }
    pub(super) fn reset(&mut self) {
        self.data.fill([0.; 2]);
        self.head = 0;
    }
    pub(super) fn tap(&mut self, x: Stereo, samples: u32) -> Stereo {
        let mask = self.data.len() - 1;
        self.data[self.head] = x;
        let y = self.data[self.head.wrapping_sub(samples as usize) & mask];
        self.head = (self.head + 1) & mask;
        y
    }
}
pub(super) fn clean(x: f32) -> f32 {
    flush_denormal(x).clamp(-64., 64.)
}
pub(super) fn rail(x: f32) -> f32 {
    flush_denormal(x).clamp(-4., 4.)
}
fn db(x: f32) -> f32 {
    20. * x.max(1e-8).log10()
}
fn lin(db: f32) -> f32 {
    10_f32.powf(db * 0.05)
}
fn gain(x: f32) -> f32 {
    lin(finite_clamped(x, 0., -24., 24.))
}
fn blend(a: f32, b: f32, t: f32) -> f32 {
    a * (1. - t) + b * t
}
pub(super) fn mix(dry: Stereo, wet: Stereo, t: f32) -> Stereo {
    std::array::from_fn(|i| rail(blend(dry[i], wet[i], unit(t))))
}
fn shape(x: f32, polarity: CurvePolarityMode, lut: &BakedTransferLut) -> f32 {
    if x.abs() < 1e-8 {
        return 0.;
    }
    let level = db(x.abs());
    let y = if x < 0. && polarity == CurvePolarityMode::Asym {
        lut.eval_neg_db(level)
    } else {
        lut.eval_pos_db(level)
    };
    lin(y).copysign(x)
}

#[derive(Default)]
struct Detector {
    filters: [Biquad; 2],
    mode: DetectorFilterMode,
    hz: f32,
}
impl Detector {
    fn process(&mut self, x: Stereo, p: &CurveBandParams, sr: f32) -> Stereo {
        if self.mode != p.sc_filter {
            self.mode = p.sc_filter;
            self.hz = 0.;
            for filter in &mut self.filters {
                filter.reset();
            }
        }
        if self.mode == DetectorFilterMode::Off {
            return x;
        }
        let hz = finite_clamped(p.sc_freq_hz, 100., 20., 20000.).min(sr * 0.475);
        if hz != self.hz {
            self.hz = hz;
            let sr = sr as f64;
            let hz = hz as f64;
            let q = std::f64::consts::FRAC_1_SQRT_2;
            let coeffs = match self.mode {
                DetectorFilterMode::Hp => BiquadCoeffs::high_pass(sr, hz, q),
                DetectorFilterMode::Lp => BiquadCoeffs::low_pass(sr, hz, q),
                DetectorFilterMode::Bp => {
                    let mut c = BiquadCoeffs::low_pass(sr, hz, q);
                    c.b0 = (1. - c.a2) * 0.5;
                    c.b1 = 0.;
                    c.b2 = -c.b0;
                    c
                }
                DetectorFilterMode::Off => return x,
            };
            for filter in &mut self.filters {
                filter.set_coeffs(coeffs);
            }
        }
        std::array::from_fn(|i| clean(self.filters[i].process(x[i])))
    }
}

#[derive(Default)]
struct Envelope {
    power: f32,
    level: f32,
    gain_db: f32,
}
impl Envelope {
    fn update(
        &mut self,
        peak: f32,
        power: f32,
        rms: f32,
        rms_coeff: f32,
        attack: f32,
        release: f32,
        lut: &BakedTransferLut,
    ) {
        self.power = flush_denormal(blend(self.power, power, rms_coeff));
        let target = blend(peak, self.power.sqrt(), rms);
        self.level = flush_denormal(blend(
            self.level,
            target,
            if target > self.level { attack } else { release },
        ));
        let level = db(self.level).clamp(lut.floor.db(), 0.);
        let delta = lut.eval_pos_db(level) - level;
        let target_gain = if delta.abs() < 0.00002 { 0. } else { delta };
        let coeff = if target_gain < self.gain_db {
            attack
        } else {
            release
        };
        self.gain_db = flush_denormal(blend(self.gain_db, target_gain, coeff));
    }
}

pub struct CurveCompBand {
    sr: f32,
    controls: Option<[f32; 5]>,
    slew: f32,
    rms_coeff: f32,
    delay: Delay,
    listen_delay: Delay,
    detector: Detector,
    env: [Envelope; 2],
    os: [Oversampler4x; 2],
    dc: DcBlocker,
    mode: CurveDynamicsMode,
    idle: u32,
    window: u32,
    peaks: [f32; 3],
    pub telemetry: Arc<CurveBandTelemetry>,
}
impl CurveCompBand {
    pub fn new(sr: f32) -> Self {
        let sr = rate(sr);
        Self {
            sr,
            controls: None,
            slew: 1. - (-1000. / sr).exp(),
            // A 2.5 ms power average decays in amplitude with the minimum 5 ms release.
            rms_coeff: 1. - (-400. / sr).exp(),
            delay: Delay::new(1),
            listen_delay: Delay::new(1),
            detector: Detector::default(),
            env: Default::default(),
            // DcBlocker uses 2.5 Hz at its nominal rate. Scaling the rate gives 15 Hz.
            os: Default::default(),
            dc: DcBlocker::new(sr / 6.),
            mode: CurveDynamicsMode::Comp,
            idle: 0,
            window: 0,
            peaks: [0.; 3],
            telemetry: Arc::default(),
        }
    }
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = rate(sr);
        self.slew = 1. - (-1000. / self.sr).exp();
        self.rms_coeff = 1. - (-400. / self.sr).exp();
        self.dc.set_sample_rate(self.sr / 6.);
        self.reset();
    }
    fn reset_filters(&mut self) {
        self.os = Default::default();
        self.dc.reset();
        self.env = Default::default();
        self.detector = Default::default();
    }
    pub fn reset(&mut self) {
        self.delay.reset();
        self.listen_delay.reset();
        self.reset_filters();
        self.controls = None;
        self.idle = 0;
        self.window = 0;
        self.peaks = [0.; 3];
    }
    fn meter(
        &mut self,
        meters: Option<&CurveBandTelemetry>,
        input: Stereo,
        out: Stereo,
        asym: bool,
        gr: f32,
    ) {
        let [l, r] = input;
        let positive = if asym {
            l.max(r).max(0.)
        } else {
            l.abs().max(r.abs())
        };
        for (m, x) in
            self.peaks
                .iter_mut()
                .zip([positive, (-l).max(-r), out[0].abs().max(out[1].abs())])
        {
            *m = m.max(x);
        }
        self.window += 1;
        if self.window >= (self.sr * 0.01).round() as u32 {
            let [pos, neg, output] = self.peaks.map(db);
            let telemetry = meters.unwrap_or(&self.telemetry);
            for (meter, value) in telemetry.meters.iter().zip([pos, neg, output, gr]) {
                meter.store(value.to_bits(), Ordering::Relaxed);
            }
            telemetry.history.push(pos.max(neg), output, gr);
            self.window = 0;
            self.peaks = [0.; 3];
        }
    }
    pub fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        det_l: f32,
        det_r: f32,
        p: &CurveBandParams,
        lut: &BakedTransferLut,
    ) -> (f32, f32) {
        self.process_metered([in_l, in_r], [det_l, det_r], p, lut, None)
    }
    pub(crate) fn process_metered(
        &mut self,
        input: Stereo,
        key: Stereo,
        p: &CurveBandParams,
        lut: &BakedTransferLut,
        meters: Option<&CurveBandTelemetry>,
    ) -> (f32, f32) {
        let input = input.map(clean);
        let key = key.map(clean);
        let lat = p.latency_samples(self.sr);
        let dry = self.delay.tap(input, lat);
        if self.mode != p.mode {
            self.reset_filters();
            self.mode = p.mode;
        }
        let silent = track_idle(
            &mut self.idle,
            input[0].abs().max(key[0].abs()),
            input[1].abs().max(key[1].abs()),
        );
        let sleep = self.sr as u32;
        if silent && self.idle >= sleep {
            if self.idle == sleep {
                self.reset_filters();
                self.controls = None;
            }
            self.listen_delay.tap([0.; 2], lat);
            self.meter(meters, [0.; 2], [0.; 2], false, 0.);
            return (0., 0.);
        }
        // Seed at the initial setting, then smooth continuous controls over 1 ms.
        let target = [
            gain(p.in_gain_db),
            gain(p.sc_gain_db),
            gain(p.out_gain_db),
            finite_clamped(p.width_pct, 100., 0., 200.),
            unit(p.mix),
        ];
        let controls = self.controls.get_or_insert(target);
        for (v, t) in controls.iter_mut().zip(target) {
            *v = flush_denormal(*v + (t - *v) * self.slew);
        }
        let [drive, sc, trim, width, parallel] = *controls;
        let sc = sc * if p.external_sc { 1. } else { drive };
        let det = self.detector.process(key.map(|x| x * sc), p, self.sr);
        let listen = self.listen_delay.tap(det, lat);
        let driven = input.map(|x| x * drive);
        let mut gr = 0.;
        let wet = match p.mode {
            CurveDynamicsMode::Comp => {
                let attack =
                    1. - (-1000. / (self.sr * finite_clamped(p.attack_ms, 10., 0.1, 250.))).exp();
                let release =
                    1. - (-1000. / (self.sr * finite_clamped(p.release_ms, 100., 5., 2000.))).exp();
                let link = unit(p.stereo_link);
                let peak = det[0].abs().max(det[1].abs());
                let power = det.map(|x| x * x);
                let mean = (power[0] + power[1]) * 0.5;
                for (i, e) in self.env.iter_mut().enumerate() {
                    e.update(
                        blend(det[i].abs(), peak, link),
                        blend(power[i], mean, link),
                        unit(p.rms_blend),
                        self.rms_coeff,
                        attack,
                        release,
                        lut,
                    );
                }
                gr = -self.env[0].gain_db.min(self.env[1].gain_db);
                std::array::from_fn(|i| dry[i] * drive * lin(self.env[i].gain_db))
            }
            CurveDynamicsMode::Shape => {
                let shaped: Stereo = std::array::from_fn(|i| {
                    let x = if input[i].abs() < 1e-8 { 0. } else { driven[i] };
                    self.os[i].process_sample(x, |v| shape(v, p.polarity, lut))
                });
                let (l, r) = self.dc.process(shaped[0], shaped[1]);
                if p.dc_block { [l, r] } else { shaped }
            }
        };
        let mid = (wet[0] + wet[1]) * 0.5;
        let side = (wet[0] - wet[1]) * 0.005 * width;
        let ceiling = p
            .ceiling_db
            .map_or(4., |x| lin(finite_clamped(x, 0., -96., 0.)));
        let out = if p.mute {
            [0.; 2]
        } else if p.sc_listen {
            listen.map(rail)
        } else if !p.enabled {
            dry.map(rail)
        } else {
            mix(
                dry,
                [mid + side, mid - side].map(|x| (x * trim).clamp(-ceiling, ceiling)),
                parallel,
            )
        };
        let shaping = p.mode == CurveDynamicsMode::Shape;
        self.meter(
            meters,
            if shaping { driven } else { det },
            out,
            shaping && p.polarity == CurvePolarityMode::Asym,
            gr,
        );
        (out[0], out[1])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CurveFloorDb, TransferCurvePreset as Preset};
    fn table(p: Preset) -> BakedTransferLut {
        p.to_curve(CurveFloorDb::Db96).bake()
    }
    #[test]
    fn compression_and_external_key() {
        let mut p = CurveBandParams {
            attack_ms: 0.1,
            release_ms: 5.,
            external_sc: true,
            ..Default::default()
        };
        for (preset, reduction) in [
            (Preset::Linear1to1, 0.),
            (Preset::Glue4to1, 9.),
            (Preset::Brickwall, 12.),
        ] {
            let mut b = CurveCompBand::new(48000.);
            let lut = table(preset);
            let mut out = 0.;
            for _ in 0..960 {
                out = b.process_sample(0.1, 0.1, 1., 0., &p, &lut).1;
            }
            assert!((db(out / 0.1) + reduction).abs() < 0.01);
            assert!((b.telemetry.history.frame(1).unwrap().2 - reduction).abs() < 0.1);
            assert!(b.telemetry.history.frame(2).is_none());
            for _ in 0..6000 {
                out = b.process_sample(0.1, 0.1, 0., 0., &p, &lut).1;
            }
            assert!((out - 0.1).abs() < 0.001);
        }
        p.stereo_link = 0.;
        let mut b = CurveCompBand::new(48000.);
        let lut = table(Preset::Brickwall);
        for _ in 0..960 {
            b.process_sample(1., 1., 1., 0., &p, &lut);
        }
        let (l, r) = b.process_sample(1., 1., 1., 0., &p, &lut);
        assert!(l < 0.26 && r > 0.999);
    }
    #[test]
    fn rms_slow_attack_and_fast_release_across_rates() {
        let mut b = CurveCompBand::new(48000.);
        let p = CurveBandParams {
            rms_blend: 1.,
            attack_ms: 250.,
            release_ms: 5.,
            ..Default::default()
        };
        let lut = table(Preset::Brickwall);
        for sr in [44100., 96000.] {
            b.set_sample_rate(sr);
            for _ in 0..(sr * 0.25) as usize {
                b.process_sample(1., 1., 1., 1., &p, &lut);
            }
            assert!((b.env[0].level - 0.632).abs() < 0.01);
            for _ in 0..sr as usize {
                b.process_sample(1., 1., 1., 1., &p, &lut);
            }
            assert!(b.env[0].gain_db < -10.);
            for _ in 0..(sr * 0.005).round() as usize {
                b.process_sample(0., 0., 0., 0., &p, &lut);
            }
            assert!((b.env[0].power.sqrt() - 0.368).abs() < 0.005);
            // RMS amplitude and level each contribute a 5 ms pole.
            assert!((b.env[0].level - 0.736).abs() < 0.01);
            for _ in 0..(sr * 0.045) as usize {
                b.process_sample(0., 0., 0., 0., &p, &lut);
            }
            assert!(b.env[0].gain_db.abs() < 0.02);
        }
    }
    #[test]
    fn rms_power_safety_and_recovery() {
        let mut b = CurveCompBand::new(48000.);
        let p = CurveBandParams {
            rms_blend: 1.,
            attack_ms: 1.,
            ..Default::default()
        };
        let lut = table(Preset::Brickwall);
        for _ in 0..4800 {
            b.process_sample(1., 1., 1., 0., &p, &lut);
        }
        assert!((b.telemetry.levels_db()[3] - 8.99).abs() < 0.02);
        assert_eq!(
            b.process_sample(f32::NAN, f32::INFINITY, 0., 0., &p, &lut),
            (0., 0.)
        );
        for _ in 0..50000 {
            b.process_sample(0., 0., 0., 0., &p, &lut);
        }
        let (l, r) = b.process_sample(0.5, -0.5, 0., 0., &p, &lut);
        assert!((l - 0.5).abs() < 1e-5 && (r + 0.5).abs() < 1e-5);
    }
    #[test]
    fn selective_detector() {
        let lut = table(Preset::Linear1to1);
        let measure = |mode, hz: f32| {
            let mut b = CurveCompBand::new(48000.);
            let p = CurveBandParams {
                sc_filter: mode,
                sc_freq_hz: 1000.,
                sc_listen: true,
                ..Default::default()
            };
            let mut sum = 0.;
            for i in 0..4800 {
                let x = (std::f32::consts::TAU * hz * i as f32 / 48000.).sin();
                let y = b.process_sample(0., 0., x, x, &p, &lut).0;
                if i >= 2400 {
                    sum += y * y;
                }
            }
            sum
        };
        use DetectorFilterMode::*;
        for (mode, pass, stop) in [
            (Hp, 10000., 100.),
            (Lp, 100., 10000.),
            (Bp, 1000., 100.),
            (Bp, 1000., 10000.),
        ] {
            assert!(measure(mode, pass) > 30. * measure(mode, stop));
        }
    }
    #[test]
    fn comparator_and_asymmetric_harmonics() {
        let mut c = Preset::HardComparator.to_curve(CurveFloorDb::Db96);
        c.neg = Preset::Linear1to1.to_curve(c.floor).neg;
        let lut = c.bake();
        let mut p = CurveBandParams {
            mode: CurveDynamicsMode::Shape,
            dc_block: false,
            ..Default::default()
        };
        let mut b = CurveCompBand::new(48000.);
        for _ in 0..1000 {
            assert_eq!(b.process_sample(0., 1e-9, 0., 0., &p, &lut), (0., 0.));
        }
        assert_eq!(shape(-1.1e-8, p.polarity, &lut), -1.);
        let measure = |p: &CurveBandParams| {
            let mut b = CurveCompBand::new(48000.);
            let mut mean = 0.;
            let mut abs = 0.;
            let mut even = 0.;
            let mut max = f32::MIN;
            let mut min = f32::MAX;
            for i in 0..14400 {
                let phase = std::f32::consts::TAU * (i % 96) as f32 / 96.;
                let amplitude = if p.polarity == CurvePolarityMode::Sym {
                    0.01
                } else {
                    0.25
                };
                let x = amplitude * phase.sin();
                let y = b.process_sample(x, x, x, x, p, &lut).0;
                if i >= 9600 {
                    mean += y;
                    abs += y.abs();
                    even += y * (phase * 2.).cos();
                    max = max.max(y);
                    min = min.min(y);
                }
            }
            (mean / 4800., abs / 4800., even / 4800., max, min)
        };
        let (mean, abs, _, _, _) = measure(&p);
        assert!(mean.abs() < 0.01 && abs > 0.95);
        p.polarity = CurvePolarityMode::Asym;
        let (mean, _, even, max, min) = measure(&p);
        // The positive half is +1 and the negative half is a quarter-scale sine.
        // Allow for sampling the two discontinuities at finite oversampling.
        let expected_dc = 0.5 - 0.25 / std::f32::consts::PI;
        assert!((mean - expected_dc).abs() < 0.01, "mean {mean}");
        assert!(max > 0.95 && min > -0.5, "range {min}..{max}");
        assert!(even.abs() > 0.01);
        p.dc_block = true;
        assert!(measure(&p).0.abs() < 0.001);
    }
}
