//! Dual-input stereo spectral fusion. All FFT storage is provisioned at construction.
use crate::{
    fx::{
        butterworth_allpass_coeffs, butterworth_hp_coeffs, butterworth_lp_coeffs,
        dynamics::Lr4BandFilter, flush_denormal,
    },
    oversample::{Biquad, BiquadCoeffs},
};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{
    f32::consts::{PI, TAU},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};

pub const HENSHYN_MAX_FFT: usize = 4096;
pub const HENSHYN_MAX_BINS: usize = HENSHYN_MAX_FFT / 2 + 1;
pub const HENSHYN_OVERLAP: usize = 4;
pub const HENSHYN_SPECTRUM_BINS: usize = 96;
const EPS: f32 = 1e-7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HenshynMode {
    Cepstral,
    Geometric,
    Weave,
    Carve,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HenshynResolution {
    UltraTight,
    Tight,
    Standard,
    High,
    Chord,
}
impl HenshynResolution {
    pub fn fft_size(self) -> usize {
        256 << self as usize
    }
    pub fn hop_size(self) -> usize {
        self.fft_size() / HENSHYN_OVERLAP
    }
    pub fn latency_samples(self) -> u32 {
        self.fft_size() as u32
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HenshynScFilterType {
    Hp,
    Bp,
    Lp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HenshynScFilterSlope {
    Db12,
    Db24,
    Db36,
    Db48,
}

fn low_off_hz(norm: f32, min: f32, max: f32) -> f32 {
    if norm < 0.01 {
        0.
    } else {
        min * (max / min).powf((norm.min(1.) - 0.01) / 0.99)
    }
}
fn low_off_norm(hz: f32, min: f32, max: f32) -> f32 {
    if hz < min {
        0.
    } else {
        0.01 + 0.99 * ((hz.min(max) / min).ln() / (max / min).ln())
    }
}
pub fn henshyn_sc_flt_hz(norm: f32) -> f32 {
    low_off_hz(norm, 20., 16000.)
}
pub fn henshyn_sc_flt_norm(hz: f32) -> f32 {
    low_off_norm(hz, 20., 16000.)
}
pub fn henshyn_lo_split_hz(norm: f32) -> f32 {
    low_off_hz(norm, 40., 4000.)
}
pub fn henshyn_lo_split_norm(hz: f32) -> f32 {
    low_off_norm(hz, 40., 4000.)
}
pub fn henshyn_hi_split_hz(norm: f32) -> f32 {
    if norm > 0.99 {
        0.
    } else {
        500. * 40_f32.powf(norm.max(0.) / 0.99)
    }
}
pub fn henshyn_hi_split_norm(hz: f32) -> f32 {
    if hz <= 0. {
        1.
    } else {
        (0.99 * (hz.clamp(500., 20000.) / 500.).ln() / 40_f32.ln()).min(0.99)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HenshynProcessParams {
    pub enabled: bool,
    pub mode: HenshynMode,
    pub resolution: HenshynResolution,
    pub body: f32,
    pub grain: f32,
    pub pulse: f32,
    pub detail: f32,
    pub formant_st: f32,
    pub snap: f32,
    pub formant_snap: bool,
    pub lo_split_hz: f32,
    pub hi_split_hz: f32,
    pub sc_flt_type: HenshynScFilterType,
    pub sc_flt_slope: HenshynScFilterSlope,
    pub sc_flt_freq_hz: f32,
    /// Linear amplitude multipliers.
    pub a_gain: f32,
    pub sc_gain: f32,
    pub sc_listen: bool,
    pub mix: f32,
    pub out_gain: f32,
}
impl HenshynProcessParams {
    pub fn latency_samples(&self) -> u32 {
        if self.enabled {
            self.resolution.latency_samples()
        } else {
            0
        }
    }
}
impl Default for HenshynProcessParams {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: HenshynMode::Weave,
            resolution: HenshynResolution::Standard,
            body: 0.85,
            grain: 0.15,
            pulse: 0.25,
            detail: 0.75,
            formant_st: 0.,
            snap: 0.35,
            formant_snap: false,
            lo_split_hz: 0.,
            hi_split_hz: 0.,
            sc_flt_type: HenshynScFilterType::Hp,
            sc_flt_slope: HenshynScFilterSlope::Db48,
            sc_flt_freq_hz: 0.,
            a_gain: 1.,
            sc_gain: 1.,
            sc_listen: false,
            mix: 1.,
            out_gain: 1.,
        }
    }
}

type Spectrum = [AtomicU32; HENSHYN_SPECTRUM_BINS];
pub struct HenshynTelemetry {
    pub spec_a: Spectrum,
    pub spec_b: Spectrum,
    pub spec_out: Spectrum,
    pub peak_a: AtomicU32,
    pub peak_b: AtomicU32,
    pub peak_out: AtomicU32,
    pub sc_active: AtomicBool,
}
impl Default for HenshynTelemetry {
    fn default() -> Self {
        let empty = || std::array::from_fn(|_| AtomicU32::new(0));
        Self {
            spec_a: empty(),
            spec_b: empty(),
            spec_out: empty(),
            peak_a: 0.into(),
            peak_b: 0.into(),
            peak_out: 0.into(),
            sc_active: false.into(),
        }
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1. - t) + b * t
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}
fn interpolate(x: &[f32], index: f32) -> f32 {
    let i = index as usize;
    mix(x[i], x[(i + 1).min(x.len() - 1)], index.fract())
}
fn clean(x: f32) -> f32 {
    if x.is_finite() { flush_denormal(x) } else { 0. }
}

#[derive(Clone, Copy)]
enum DisplayBinMap {
    Range(usize, usize),
    Interp(f32),
}

struct Plan {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    display_map: [DisplayBinMap; HENSHYN_SPECTRUM_BINS],
}
impl Plan {
    fn new(planner: &mut FftPlanner<f32>, n: usize, sr: f32) -> Self {
        // Match the scope's 25 Hz to 20 kHz log axis, including its endpoints.
        let last = (HENSHYN_SPECTRUM_BINS - 1) as f32;
        let fft_bin = |j: f32| 25. * 800_f32.powf(j / last) * n as f32 / sr;
        let display_map = std::array::from_fn(|j| {
            let j = j as f32;
            let lo = fft_bin((j - 0.5).max(0.)).ceil() as usize;
            let hi = (fft_bin((j + 0.5).min(last)).floor() as usize).min(n / 2);
            if lo <= hi {
                DisplayBinMap::Range(lo, hi)
            } else {
                DisplayBinMap::Interp(fft_bin(j).clamp(0., (n / 2) as f32))
            }
        });
        Self {
            forward: planner.plan_fft_forward(n),
            inverse: planner.plan_fft_inverse(n),
            window: (0..n)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / n as f32).cos())
                .collect(),
            display_map,
        }
    }
}

struct Source {
    ring: Vec<f32>,
    previous: Vec<f32>,
    bins: Vec<Complex32>,
    mag: Vec<f32>,
    env: Vec<f32>,
    level: f32,
    flux: f32,
}
impl Source {
    fn new() -> Self {
        Self {
            ring: vec![0.; HENSHYN_MAX_FFT + 4],
            previous: vec![0.; HENSHYN_MAX_BINS],
            bins: vec![Complex32::default(); HENSHYN_MAX_FFT],
            mag: vec![0.; HENSHYN_MAX_BINS],
            env: vec![0.; HENSHYN_MAX_BINS],
            level: 0.,
            flux: 0.,
        }
    }
    fn analyze(&mut self, plan: &Plan, start: usize, scratch: &mut [Complex32]) {
        let n = plan.window.len();
        for (i, &w) in plan.window.iter().enumerate() {
            self.bins[i] = Complex32::new(self.ring[(start + i) % n] * w, 0.);
        }
        plan.forward
            .process_with_scratch(&mut self.bins[..n], scratch);
        let mut sum = EPS;
        let mut rise = 0.;
        for k in 0..=n / 2 {
            let m = self.bins[k].norm();
            self.mag[k] = m;
            sum += m;
            rise += (m - self.previous[k]).max(0.);
            self.previous[k] = m;
        }
        self.level = rms(&self.mag[..=n / 2]);
        self.flux = rise / sum;
    }

    fn envelope(
        &mut self,
        plan: &Plan,
        cut: usize,
        work: &mut [Complex32],
        scratch: &mut [Complex32],
    ) {
        let n = work.len();
        for (i, v) in work.iter_mut().enumerate() {
            *v = Complex32::new((self.mag[i.min(n - i)] + EPS).ln(), 0.);
        }
        plan.inverse.process_with_scratch(work, scratch);
        for (i, v) in work.iter_mut().enumerate() {
            let q = i.min(n - i);
            v.im = 0.;
            v.re *= if q < cut {
                0.5 * (1. + (PI * q as f32 / cut as f32).cos())
            } else {
                0.
            };
        }
        plan.forward.process_with_scratch(work, scratch);
        for (env, v) in self.env.iter_mut().zip(&work[..=n / 2]) {
            *env = (v.re / n as f32).clamp(-18., 18.).exp();
        }
    }
    fn fine(&self, k: usize) -> f32 {
        (self.mag[k] / (self.env[k] + EPS)).min(16.)
    }
}

#[derive(Default)]
struct SidechainFilter {
    settings: Option<(HenshynScFilterType, HenshynScFilterSlope, f32)>,
    stages: [Biquad; 4],
    count: usize,
}
impl SidechainFilter {
    fn configure(&mut self, sr: f32, p: &HenshynProcessParams) {
        let freq = p.sc_flt_freq_hz.min(sr * 0.449);
        let settings = (p.sc_flt_type, p.sc_flt_slope, freq);
        if self.settings == Some(settings) {
            return;
        }
        let count = if freq >= 20. {
            p.sc_flt_slope as usize + 1
        } else {
            0
        };
        if self.count != count || self.settings.is_some_and(|s| s.0 != p.sc_flt_type) {
            self.stages.fill(Biquad::default());
        }
        self.count = count;
        self.settings = Some(settings);
        if count == 0 {
            return;
        }
        let sr = sr as f64;
        let freq = freq as f64;
        let coeffs = match p.sc_flt_type {
            HenshynScFilterType::Hp => butterworth_hp_coeffs(sr, freq),
            HenshynScFilterType::Lp => butterworth_lp_coeffs(sr, freq),
            HenshynScFilterType::Bp => {
                // Constant peak gain band-pass with Butterworth Q.
                let omega = std::f64::consts::TAU * freq / sr;
                let alpha = omega.sin() * std::f64::consts::FRAC_1_SQRT_2;
                let inv = (1. + alpha).recip();
                BiquadCoeffs {
                    b0: alpha * inv,
                    b1: 0.,
                    b2: -alpha * inv,
                    a1: -2. * omega.cos() * inv,
                    a2: (1. - alpha) * inv,
                }
            }
        };
        for stage in &mut self.stages[..count] {
            stage.set_coeffs(coeffs);
        }
    }
    fn process(&mut self, mut x: f32) -> f32 {
        for stage in &mut self.stages[..self.count] {
            x = clean(stage.process(x));
        }
        x
    }
}

#[derive(Default)]
struct Split {
    freq: f32,
    band: Lr4BandFilter,
    phase: Biquad,
}
impl Split {
    fn configure(&mut self, sr: f32, freq: f32) {
        let freq = freq.min(sr * 0.449);
        if self.freq == freq {
            return;
        }
        self.freq = freq;
        if freq <= 0. {
            self.band.reset();
            self.phase.reset();
            return;
        }
        self.band.set_freq(sr as f64, freq as f64);
        self.phase
            .set_coeffs(butterworth_allpass_coeffs(sr as f64, freq as f64));
    }
    // The sum of the LR4 branches is a second-order all-pass. Apply that
    // phase to A and add only the selected band of the wet-minus-dry signal.
    fn process(&mut self, dry: &mut f32, delta: &mut f32, high_pass: bool) {
        if self.freq > 0. {
            *dry = clean(self.phase.process(*dry));
            let (lo, hi) = self.band.split(*delta);
            *delta = clean(if high_pass { hi } else { lo });
        }
    }
}

struct Channel {
    a: Source,
    b: Source,
    ola: Vec<f32>,
    lo: Split,
    hi: Split,
    sc: SidechainFilter,
}
impl Channel {
    fn new() -> Self {
        Self {
            a: Source::new(),
            b: Source::new(),
            ola: vec![0.; HENSHYN_MAX_FFT],
            lo: Split::default(),
            hi: Split::default(),
            sc: SidechainFilter::default(),
        }
    }
    fn reset(&mut self) {
        for source in [&mut self.a, &mut self.b] {
            source.ring.fill(0.);
            source.previous.fill(0.);
        }
        self.ola.fill(0.);
        self.lo = Split::default();
        self.hi = Split::default();
        self.sc = SidechainFilter::default();
    }
}

/// Scratch is reused sequentially across channels. The display accumulates stereo maxima.
struct Frame {
    scratch: Vec<Complex32>,
    work: Vec<Complex32>,
    warped: Vec<f32>,
    magnitude: Vec<f32>,
    display: [[f32; HENSHYN_SPECTRUM_BINS]; 3],
}
impl Frame {
    fn fuse(&mut self, a: &Source, b: &Source, p: &HenshynProcessParams, count: usize) {
        let body = p.body;
        let g = p.grain;
        let d = p.detail;
        let out = &mut self.magnitude[..count];
        let shift = if p.formant_snap {
            p.formant_st.round()
        } else {
            p.formant_st
        };
        let ratio = 2_f32.powf(shift / 12.);
        let src = |k: usize| (k as f32 / ratio).min((count - 1) as f32);
        for (k, v) in self.warped[..count].iter_mut().enumerate() {
            *v = interpolate(&b.mag[..count], src(k));
        }
        let gate = |r: f32| r / (r + 1e-4);
        let mask = |m: f32, r: f32| ((m / (r + EPS)).powf(0.5 + d) * gate(r)).min(12.);
        let pure_a = body == 0. && g == 0.;
        let pure_b = body == 1. && g == 1.;
        let silent_carve = p.mode == HenshynMode::Carve && b.level == 0.;
        for (k, v) in out.iter_mut().enumerate() {
            let ma = a.mag[k];
            let mb = self.warped[k];
            *v = if pure_a || silent_carve {
                ma
            } else if pure_b {
                mb
            } else {
                match p.mode {
                    HenshynMode::Cepstral | HenshynMode::Geometric => {
                        let eb = interpolate(&b.env[..count], src(k));
                        let env = |t: f32| a.env[k].powf(1. - t) * eb.powf(t);
                        if p.mode == HenshynMode::Cepstral {
                            env(body) * mix(a.fine(k), b.fine(k), g)
                        } else {
                            let shape = (env(body) / (env(g) + EPS)).clamp(0.125, 8.);
                            (ma + EPS).powf(1. - g)
                                * (mb + EPS).powf(g)
                                * shape.powf(0.35 + 0.65 * d)
                        }
                    }
                    HenshynMode::Weave => {
                        let at = |i: usize| self.warped[i.min(count - 1)];
                        let smooth = (at(k.saturating_sub(2))
                            + 2. * at(k.saturating_sub(1))
                            + 3. * mb
                            + 2. * at(k + 1)
                            + at(k + 2))
                            / 9.;
                        let m = mix(smooth, mb, d);
                        mix(
                            ma * mix(1., mask(m, b.level), body),
                            m * mix(mask(ma, a.level), 1., body),
                            g,
                        )
                    }
                    HenshynMode::Carve => {
                        let carve = |m: f32, amount: f32| {
                            1. - amount * (m / (ma + mb + EPS)).powf(1.5 - 0.8 * d)
                        };
                        mix(ma * carve(mb, body), mb * carve(ma, 1. - body), g)
                    }
                }
            };
        }
        if silent_carve || (pure_a && p.pulse == 0.) || (pure_b && p.pulse == 1.) {
            return;
        }
        let mut current = rms(out);
        let mut gain = 1.;
        if p.mode == HenshynMode::Weave && current > 1e-6 {
            let mut comp = (mix(a.level, b.level, g) / current).clamp(0.5, 6.);
            if body > 0. && g < 0.99 {
                comp *= gate(b.level);
            }
            gain = mix(1., comp, mix(body, 1. - body, g));
            current *= gain;
        }
        let target = mix(a.level, b.level, p.pulse);
        let scale = if target < 1e-6 || current < EPS {
            0.
        } else {
            (target / current).min(6.)
        };
        // Bring in contour matching continuously as the pad leaves the A texture edge.
        gain *= mix(1., scale, p.pulse.max(g));
        let flux = mix(a.flux, b.flux, p.pulse);
        // Avoid reintroducing A on attacks when a fully masked Weave has no carrier.
        let transient_gate = if p.mode == HenshynMode::Weave {
            mix(1., gate(b.level), body)
        } else {
            1.
        };
        let t = ((flux - 0.15) * 2.5).clamp(0., 0.85) * p.snap * transient_gate;
        for (k, v) in out.iter_mut().enumerate() {
            let transient = mix(a.mag[k], b.mag[k], p.pulse) * (1. + 0.35 * t);
            *v = mix(*v * gain, transient, t);
        }
    }

    fn render(
        &mut self,
        ch: &mut Channel,
        plan: &Plan,
        start: usize,
        p: &HenshynProcessParams,
        sr: f32,
    ) {
        let n = plan.window.len();
        let cut = (0.0004 * 20_f32.powf(p.detail) * sr)
            .round()
            .clamp(4., (n / 4) as f32) as usize;
        for source in [&mut ch.a, &mut ch.b] {
            source.analyze(plan, start, &mut self.scratch);
            if matches!(p.mode, HenshynMode::Cepstral | HenshynMode::Geometric) {
                source.envelope(plan, cut, &mut self.work[..n], &mut self.scratch);
            }
        }
        self.fuse(&ch.a, &ch.b, p, n / 2 + 1);
        for (trace, mag) in self
            .display
            .iter_mut()
            .zip([&ch.a.mag, &ch.b.mag, &self.magnitude])
        {
            let mag = &mag[..=n / 2];
            for (peak, &map) in trace.iter_mut().zip(&plan.display_map) {
                let value = match map {
                    DisplayBinMap::Range(lo, hi) => mag[lo..=hi].iter().copied().fold(0., f32::max),
                    DisplayBinMap::Interp(k) => interpolate(mag, k),
                };
                *peak = peak.max(value);
            }
        }
        for k in 0..=n / 2 {
            let m = self.magnitude[k];
            let carrier = if (1. - p.grain) * ch.a.mag[k] >= p.grain * ch.b.mag[k] {
                &ch.a
            } else {
                &ch.b
            };
            let phase = if k == 0 || k == n / 2 {
                Complex32::new(carrier.bins[k].re.signum(), 0.)
            } else if carrier.mag[k] > 0. {
                carrier.bins[k] / carrier.mag[k]
            } else {
                Complex32::new(1., 0.)
            };
            self.work[k] = phase * m;
            if k > 0 && k < n / 2 {
                self.work[n - k] = self.work[k].conj();
            }
        }
        plan.inverse
            .process_with_scratch(&mut self.work[..n], &mut self.scratch);
        for (i, w) in plan.window.iter().enumerate() {
            ch.ola[(start + i) % n] += self.work[i].re * w / (1.5 * n as f32);
        }
    }

    fn publish(&mut self, t: &HenshynTelemetry, n: usize) {
        for (trace, slots) in self
            .display
            .iter_mut()
            .zip([&t.spec_a, &t.spec_b, &t.spec_out])
        {
            for (v, slot) in trace.iter_mut().zip(slots) {
                let norm = (1. + 20. * (*v * 4. / n as f32).max(EPS).log10() / 72.).clamp(0., 1.);
                slot.store(
                    mix(f32::from_bits(slot.load(Relaxed)), norm, 0.35).to_bits(),
                    Relaxed,
                );
                *v = 0.;
            }
        }
    }
}

pub struct HenshynStereo {
    sr: f32,
    plans: [Plan; 5],
    frame: Frame,
    channels: [Channel; 2],
    cursor: usize,
    latency: u32,
    hold: usize,
    levels: Option<[f32; 4]>,
    slew: f32,
}
impl HenshynStereo {
    pub fn new(sample_rate: f32) -> Self {
        let mut planner = FftPlanner::new();
        let plans = std::array::from_fn(|i| Plan::new(&mut planner, 256 << i, sample_rate));
        let len = plans
            .iter()
            .flat_map(|p| {
                [
                    p.forward.get_inplace_scratch_len(),
                    p.inverse.get_inplace_scratch_len(),
                ]
            })
            .max()
            .unwrap();
        Self {
            sr: sample_rate,
            plans,
            frame: Frame {
                scratch: vec![Complex32::default(); len],
                work: vec![Complex32::default(); HENSHYN_MAX_FFT],
                warped: vec![0.; HENSHYN_MAX_BINS],
                magnitude: vec![0.; HENSHYN_MAX_BINS],
                display: [[0.; HENSHYN_SPECTRUM_BINS]; 3],
            },
            channels: std::array::from_fn(|_| Channel::new()),
            cursor: 0,
            latency: 0,
            hold: 0,
            levels: None,
            slew: 1. - (-1. / (sample_rate * 0.005)).exp(),
        }
    }
    pub fn reset(&mut self) {
        for ch in &mut self.channels {
            ch.reset();
        }
        self.cursor = 0;
        self.hold = 0;
        self.levels = None;
    }

    /// In-place stereo block. Empty aux slices mean silence. A single channel is duplicated.
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        aux: &[&mut [f32]],
        p: &HenshynProcessParams,
        t: &HenshynTelemetry,
    ) {
        if self.latency != p.latency_samples() {
            self.reset();
            self.latency = p.latency_samples();
        }
        let hi = p.hi_split_hz;
        let lo = if hi > 0. {
            p.lo_split_hz.min(hi)
        } else {
            p.lo_split_hz
        };
        for ch in &mut self.channels {
            ch.sc.configure(self.sr, p);
            ch.lo.configure(self.sr, lo);
            ch.hi.configure(self.sr, hi);
        }
        let n = p.resolution.fft_size();
        let mut peaks = [0_f32; 3];
        let len = left.len().min(right.len());
        let targets = [p.a_gain, p.sc_gain, p.mix, p.out_gain];
        let levels = self.levels.get_or_insert(targets);
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            for (value, target) in levels.iter_mut().zip(targets) {
                *value += self.slew * (target - *value);
            }
            let [a_gain, sc_gain, blend, out_gain] = *levels;
            for (c, sample) in [l, r].into_iter().enumerate() {
                let a = clean(*sample * a_gain);
                let b = clean(
                    aux.get(c)
                        .or_else(|| aux.first())
                        .and_then(|buf| buf.get(i))
                        .copied()
                        .unwrap_or_default()
                        * sc_gain,
                );
                let ch = &mut self.channels[c];
                let b = ch.sc.process(b);
                if p.enabled {
                    let wet = std::mem::take(&mut ch.ola[self.cursor]);
                    // Reading before overwriting makes the analysis rings exact N-sample delays.
                    let dry = std::mem::replace(&mut ch.a.ring[self.cursor], a);
                    let listen = std::mem::replace(&mut ch.b.ring[self.cursor], b);
                    let mut phase_dry = dry;
                    let mut delta = wet - dry;
                    ch.lo.process(&mut phase_dry, &mut delta, true);
                    ch.hi.process(&mut phase_dry, &mut delta, false);
                    let result = if p.sc_listen {
                        listen
                    } else if lo <= 0. && hi <= 0. {
                        mix(dry, wet, blend)
                    } else {
                        phase_dry + blend * delta
                    };
                    *sample = clean(result * out_gain).clamp(-16., 16.);
                } else if !sample.is_finite() {
                    *sample = 0.;
                }
                for (peak, value) in peaks.iter_mut().zip([a, b, *sample]) {
                    *peak = peak.max(value.abs());
                }
            }
            if p.enabled {
                self.cursor = (self.cursor + 1) % n;
                if self.cursor.is_multiple_of(p.resolution.hop_size()) {
                    for ch in &mut self.channels {
                        self.frame.render(
                            ch,
                            &self.plans[p.resolution as usize],
                            self.cursor,
                            p,
                            self.sr,
                        );
                    }
                    self.frame.publish(t, n);
                }
            }
        }
        let decay = (-(len as f32) / (self.sr * 0.15)).exp();
        for (slot, peak) in [&t.peak_a, &t.peak_b, &t.peak_out].into_iter().zip(peaks) {
            slot.store(
                peak.max(f32::from_bits(slot.load(Relaxed)) * decay)
                    .to_bits(),
                Relaxed,
            );
        }
        self.hold = if peaks[1] > 2.5e-4 {
            (0.3 * self.sr) as usize
        } else {
            self.hold.saturating_sub(len)
        };
        t.sc_active.store(self.hold > 0, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HenshynMode::*;
    use HenshynResolution::*;
    const SR: f32 = 48000.;
    fn params(mode: HenshynMode) -> HenshynProcessParams {
        HenshynProcessParams {
            mode,
            body: 1.,
            grain: 0.,
            pulse: 0.,
            snap: 0.,
            ..Default::default()
        }
    }
    fn sine(hz: f32, i: usize) -> f32 {
        (TAU * hz * i as f32 / SR).sin()
    }
    fn render(
        p: HenshynProcessParams,
        a: impl Fn(usize) -> f32,
        b: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let mut dsp = HenshynStereo::new(SR);
        let mut l: Vec<_> = (0..16384).map(a).collect();
        let mut r = l.clone();
        let mut sc: Vec<_> = (0..l.len()).map(b).collect();
        dsp.process(&mut l, &mut r, &[&mut sc], &p, &HenshynTelemetry::default());
        assert_eq!(l, r);
        assert!(l.iter().all(|x| x.is_finite()));
        l
    }
    fn spectrum(
        sr: f32,
        resolution: HenshynResolution,
        mut l: Vec<f32>,
    ) -> [f32; HENSHYN_SPECTRUM_BINS] {
        let mut dsp = HenshynStereo::new(sr);
        let mut r = l.clone();
        let t = HenshynTelemetry::default();
        let p = HenshynProcessParams {
            resolution,
            ..params(Weave)
        };
        dsp.process(&mut l, &mut r, &[], &p, &t);
        std::array::from_fn(|j| f32::from_bits(t.spec_a[j].load(Relaxed)))
    }

    #[test]
    fn spectrum_peaks_follow_the_log_grid_at_every_resolution() {
        // Both tones fall on FFT bins even at N=256, isolating display mapping
        // from the frequency quantization of the analysis itself.
        let sr = 51_200.;
        for resolution in [UltraTight, Tight, Standard, High, Chord] {
            for hz in [200_f32, 1000.] {
                let input = (0..16384)
                    .map(|i| (TAU * hz * i as f32 / sr).sin())
                    .collect();
                let bins = spectrum(sr, resolution, input);
                let peak = (0..bins.len())
                    .max_by(|&a, &b| bins[a].total_cmp(&bins[b]))
                    .unwrap();
                let expected =
                    ((hz / 25.).ln() / 800_f32.ln() * (bins.len() - 1) as f32).round() as usize;
                assert_eq!(peak, expected, "{resolution:?} {hz} Hz");
            }
        }
    }

    #[test]
    fn short_ffts_leave_no_gaps_in_the_spectrum() {
        for sr in [44_100., 48_000.] {
            for resolution in [UltraTight, Tight] {
                let n = resolution.fft_size();
                // A centered impulse has equal magnitude at every frequency.
                let mut input = vec![0.; n];
                input[n / 2] = 1.;
                let bins = spectrum(sr, resolution, input);
                assert!(bins.iter().all(|&v| v > 0.), "{sr} {resolution:?}");
            }
        }
    }

    #[test]
    fn impulse_cola() {
        for mode in [Cepstral, Geometric, Weave, Carve] {
            for resolution in [UltraTight, Tight, Standard, High, Chord] {
                let p = HenshynProcessParams {
                    resolution,
                    body: 0.,
                    ..params(mode)
                };
                let y = render(p, |i| f32::from(i == 117), |_| 0.);
                for (i, v) in y.iter().enumerate() {
                    assert!((v - f32::from(i == 117 + resolution.fft_size())).abs() < 1e-3);
                }
            }
        }
    }
    fn tone(x: &[f32], hz: f32) -> f32 {
        let mut sum = Complex32::default();
        for (i, &v) in x.iter().enumerate() {
            sum += Complex32::from_polar(v, TAU * hz * i as f32 / SR);
        }
        sum.norm() * 2. / x.len() as f32
    }
    fn noise(i: usize) -> f32 {
        let x = (i as u32).wrapping_mul(2654435761);
        (x ^ (x >> 16)).wrapping_mul(2246822519) as f32 / u32::MAX as f32 - 0.5
    }
    fn chord(i: usize) -> f32 {
        0.25 * (sine(750., i) + sine(1125., i) + sine(1500., i))
    }
    #[test]
    fn weave_and_carve() {
        let a = |i| 0.3 * noise(i) + 0.15 * sine(750., i) + 0.15 * sine(3000., i);
        let woven = render(params(Weave), a, chord);
        let carved = render(params(Carve), a, chord);
        let w = &woven[8192..];
        let c = &carved[8192..];
        assert!(rms(w) > 0.08 && tone(w, 750.) > 4. * tone(w, 3000.));
        assert!(tone(c, 750.) < 0.12 && tone(c, 3000.) > 0.13);
    }
    #[test]
    fn formant_shift_moves_energy() {
        let shifted = |formant_st| {
            render(
                HenshynProcessParams {
                    formant_st,
                    detail: 0.4,
                    ..params(Cepstral)
                },
                noise,
                chord,
            )
        };
        let up = shifted(12.);
        let down = shifted(-12.);
        let energy = |y: &[f32], lo: usize, hi: usize| {
            (lo..hi)
                .map(|k| tone(&y[8192..], k as f32 * SR / 8192.).powi(2))
                .sum::<f32>()
        };
        assert!(energy(&up, 240, 560) > energy(&down, 240, 560));
        assert!(energy(&down, 50, 145) > energy(&up, 50, 145));
    }
    #[test]
    fn geometric_morph() {
        let mut last = 0.;
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let y = render(
                HenshynProcessParams {
                    body: t,
                    grain: t,
                    pulse: t,
                    ..params(Geometric)
                },
                |i| 0.1 * sine(750., i) + 0.01 * sine(1500., i),
                |i| 0.01 * sine(750., i) + 0.1 * sine(1500., i),
            );
            let v = tone(&y[8192..], 1500.);
            assert!(v > last && v - last < 0.06);
            last = v;
        }
    }
    #[test]
    fn carve_gain_is_continuous_at_zero_grain() {
        let tone = |i| sine(750., i);
        let mut p = params(Carve);
        let level = |p| rms(&render(p, tone, tone)[8192..]);
        let mut previous = level(p);
        // Equal inputs at full BODY lose roughly half their amplitude to CARVE.
        assert!((0.3..0.36).contains(&previous));
        for step in 1..=10 {
            p.grain = step as f32 * 0.001;
            let current = level(p);
            assert!((current - previous).abs() < 0.002, "grain = {}", p.grain);
            previous = current;
        }
    }

    #[test]
    fn lo_split() {
        for mode in [Weave, Carve] {
            let y = render(
                HenshynProcessParams {
                    grain: 1.,
                    pulse: 1.,
                    lo_split_hz: 120.,
                    ..params(mode)
                },
                |i| sine(55., i),
                |i| sine(1000., i),
            );
            assert!(tone(&y[4384..], 55.) > 0.9);
        }
    }
    #[test]
    fn routing_and_silence() {
        let mut p = params(Weave);
        p.snap = 1.;
        assert!(render(p, chord, |_| 0.).iter().all(|x| *x == 0.));
        p.sc_listen = true;
        let y = render(p, chord, noise);
        assert_eq!(y[1024], noise(0));
        assert_eq!(y[2024], noise(1000));
        p.enabled = false;
        assert_eq!(render(p, chord, noise)[123], chord(123));
        let mut dsp = HenshynStereo::new(SR);
        let mut left = [0.1; 4096];
        let mut right = left;
        dsp.process(
            &mut left,
            &mut right,
            &[],
            &params(Carve),
            &HenshynTelemetry::default(),
        );
        assert!(left[1024..].iter().all(|x| (x - 0.1).abs() < 1e-4));
    }
    #[test]
    fn stereo_listen_hold_and_reenable() {
        let mut dsp = HenshynStereo::new(SR);
        let telemetry = HenshynTelemetry::default();
        let mut p = HenshynProcessParams {
            sc_listen: true,
            resolution: Standard,
            ..params(Carve)
        };
        let mut l = [0.; 1024];
        let mut r = l;
        let mut sc_l = [0.25; 1024];
        let mut sc_r = [-0.5; 1024];
        dsp.process(&mut l, &mut r, &[&mut sc_l, &mut sc_r], &p, &telemetry);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
        dsp.process(&mut l, &mut r, &[], &p, &telemetry);
        assert_eq!((l[0], r[0]), (0.25, -0.5));
        assert!(telemetry.sc_active.load(Relaxed));
        for _ in 0..14 {
            dsp.process(&mut l, &mut r, &[], &p, &telemetry);
        }
        assert!(!telemetry.sc_active.load(Relaxed));
        dsp.process(&mut l, &mut r, &[&mut sc_l], &p, &telemetry);
        p.enabled = false;
        dsp.process(&mut l, &mut r, &[], &p, &telemetry);
        p.enabled = true;
        dsp.process(&mut l, &mut r, &[], &p, &telemetry);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }

    #[test]
    fn lo_split_roundtrip() {
        assert_eq!(henshyn_lo_split_hz(0.009), 0.);
        for i in 1..=100 {
            let x = i as f32 / 100.;
            assert!((henshyn_lo_split_norm(henshyn_lo_split_hz(x)) - x).abs() < 1e-5);
        }
    }

    #[test]
    fn filter_responses_and_audition() {
        use HenshynScFilterSlope::*;
        use HenshynScFilterType::*;
        for kind in [Hp, Bp, Lp] {
            let mut last = 1.;
            for slope in [Db12, Db24, Db36, Db48] {
                let p = HenshynProcessParams {
                    sc_flt_type: kind,
                    sc_flt_slope: slope,
                    sc_flt_freq_hz: 1000.,
                    sc_listen: true,
                    ..params(Weave)
                };
                let b = |i| sine(240., i) + sine(1000., i) + sine(4000., i);
                let y = render(p, |_| 0., b);
                let pass = match kind {
                    Hp => 4000.,
                    Bp => 1000.,
                    Lp => 240.,
                };
                let stop = if kind == Lp { 4000. } else { 240. };
                let level = tone(&y[4384..], stop);
                assert!(level < last * 0.5 && tone(&y[4384..], pass) > 0.9);
                if kind == Bp {
                    assert!(tone(&y[4384..], 4000.) < 0.4);
                }
                last = level;
                let wet = render(
                    HenshynProcessParams {
                        sc_listen: false,
                        grain: 1.,
                        pulse: 1.,
                        ..p
                    },
                    |_| 0.,
                    b,
                );
                assert!(wet.iter().zip(y).all(|(a, b)| (a - b).abs() < 1e-4));
            }
        }
    }
    #[test]
    fn splits_keep_dry_edges_and_wet_middle() {
        let p = HenshynProcessParams {
            lo_split_hz: 250.,
            hi_split_hz: 4000.,
            grain: 1.,
            pulse: 1.,
            ..params(Weave)
        };
        let a = |i| sine(50., i) + sine(12000., i) + sine(1500., i);
        let y = render(p, a, |i| sine(1000., i));
        for hz in [50., 1000., 12000.] {
            assert!(tone(&y[4384..], hz) > 0.95);
        }
        assert!(tone(&y[4384..], 1500.) < 0.04);
        let same = render(p, a, a);
        for hz in [50., 1500., 12000.] {
            assert!((tone(&same[4384..], hz) - 1.).abs() < 0.01);
        }
        let crossed = render(
            HenshynProcessParams {
                lo_split_hz: 4000.,
                hi_split_hz: 500.,
                ..p
            },
            a,
            noise,
        );
        assert_eq!(
            crossed,
            render(
                HenshynProcessParams {
                    lo_split_hz: 500.,
                    hi_split_hz: 500.,
                    ..p
                },
                a,
                noise
            )
        );
    }
    #[test]
    fn formant_snap_rounds_automation() {
        let shifted = |formant_st, formant_snap| {
            render(
                HenshynProcessParams {
                    formant_st,
                    formant_snap,
                    ..params(Cepstral)
                },
                noise,
                chord,
            )
        };
        assert_eq!(shifted(-4.6, true), shifted(-5., false));
        assert_ne!(shifted(-4.6, false), shifted(-5., false));
    }
    #[test]
    fn frequency_ranges() {
        assert_eq!(henshyn_hi_split_hz(1.), 0.);
        assert_eq!(henshyn_hi_split_norm(0.), 1.);
        assert_eq!(henshyn_sc_flt_hz(0.), 0.);
        for i in 0..=99 {
            let x = i as f32 / 100.;
            assert!((henshyn_hi_split_norm(henshyn_hi_split_hz(x)) - x).abs() < 1e-5);
            assert!((henshyn_sc_flt_norm(henshyn_sc_flt_hz(x)) - x).abs() < 1e-5);
        }
    }
}
