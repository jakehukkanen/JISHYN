//! Stereo-linked spectral pitch mapping and harmonic shaping.
use crate::{
    fx::{butterworth_allpass_coeffs, dynamics::Lr4BandFilter, flush_denormal},
    oversample::Biquad,
};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{
    f32::consts::{PI, TAU},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed},
    },
};

pub const COLOR_MAX_FFT: usize = 4096;
pub const COLOR_MAX_BINS: usize = COLOR_MAX_FFT / 2 + 1;
pub const COLOR_SPECTRUM_BINS: usize = 96;
const EPS: f32 = 1e-7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ColorResolution {
    Standard,
    #[default]
    High,
    Chord,
    ChordHq,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ColorMode {
    #[default]
    Remap,
    Color,
    Resonate,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ColorMidiMode {
    #[default]
    Off,
    Live,
    Latch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PitchClassState {
    #[default]
    Remap,
    Active,
    Suppress,
}
impl ColorResolution {
    fn plan_index(self) -> usize {
        match self {
            Self::Standard => 0,
            Self::High => 1,
            Self::Chord | Self::ChordHq => 2,
        }
    }
    pub fn fft_size(self) -> usize {
        1024 << self.plan_index()
    }
    pub fn overlap(self) -> usize {
        if self == Self::ChordHq { 8 } else { 4 }
    }
    pub fn hop_size(self) -> usize {
        self.fft_size() / self.overlap()
    }
    pub fn latency_samples(self) -> u32 {
        self.fft_size() as u32
    }
}
pub use crate::henshyn::{
    henshyn_hi_split_hz as color_hi_split_hz, henshyn_hi_split_norm as color_hi_split_norm,
    henshyn_lo_split_hz as color_lo_split_hz, henshyn_lo_split_norm as color_lo_split_norm,
};
#[derive(Clone, Copy, Debug)]
pub struct ColorProcessParams {
    pub enabled: bool,
    pub mode: ColorMode,
    pub resolution: ColorResolution,
    pub midi_mode: ColorMidiMode,
    pub notes: [PitchClassState; 12],
    pub pull: f32,
    pub focus: f32,
    pub glide: f32,
    pub shift_st: f32,
    pub formant_st: f32,
    pub formant_snap: bool,
    pub bloom: f32,
    pub tilt: f32,
    pub thresh_db: f32,
    pub gate_mute: bool,
    pub lo_split_hz: f32,
    pub hi_split_hz: f32,
    pub snap: f32,
    pub mix: f32,
    pub out_gain: f32,
}
impl ColorProcessParams {
    pub fn latency_samples(&self) -> u32 {
        if self.enabled {
            self.resolution.latency_samples()
        } else {
            0
        }
    }
}
impl Default for ColorProcessParams {
    fn default() -> Self {
        use PitchClassState::*;
        Self {
            enabled: true,
            mode: ColorMode::Remap,
            resolution: ColorResolution::High,
            midi_mode: ColorMidiMode::Off,
            notes: [
                Active, Remap, Active, Active, Remap, Active, Remap, Active, Active, Remap, Active,
                Remap,
            ],
            pull: 1.,
            focus: 0.,
            glide: 0.,
            shift_st: 0.,
            formant_st: 0.,
            formant_snap: false,
            bloom: 0.,
            tilt: 0.,
            thresh_db: -72.,
            gate_mute: true,
            lo_split_hz: 0.,
            hi_split_hz: 0.,
            snap: 0.30,
            mix: 1.,
            out_gain: 1.,
        }
    }
}
pub struct ColorTelemetry {
    pub spec_in: [AtomicU32; COLOR_SPECTRUM_BINS],
    pub spec_out: [AtomicU32; COLOR_SPECTRUM_BINS],
    pub note_energy: [AtomicU32; 12],
    pub effective_active_mask: AtomicU16,
    pub effective_suppress_mask: AtomicU16,
    pub peak_in: AtomicU32,
    pub peak_out: AtomicU32,
    pub midi_active: AtomicBool,
}
impl Default for ColorTelemetry {
    fn default() -> Self {
        Self {
            spec_in: std::array::from_fn(|_| AtomicU32::new(0)),
            spec_out: std::array::from_fn(|_| AtomicU32::new(0)),
            note_energy: Default::default(),
            effective_active_mask: Default::default(),
            effective_suppress_mask: Default::default(),
            peak_in: Default::default(),
            peak_out: Default::default(),
            midi_active: Default::default(),
        }
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1. - t) + b * t
}
#[cfg(test)]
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
    display_map: [DisplayBinMap; COLOR_SPECTRUM_BINS],
}
impl Plan {
    fn new(planner: &mut FftPlanner<f32>, n: usize, sr: f32) -> Self {
        // Match the scope's 25 Hz to 20 kHz log axis, including its endpoints.
        let last = (COLOR_SPECTRUM_BINS - 1) as f32;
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

    flux: f32,
}
impl Source {
    fn new() -> Self {
        Self {
            ring: vec![0.; COLOR_MAX_FFT + 4],
            previous: vec![0.; COLOR_MAX_BINS],
            bins: vec![Complex32::default(); COLOR_MAX_FFT],
            mag: vec![0.; COLOR_MAX_BINS],
            env: vec![0.; COLOR_MAX_BINS],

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

fn wrap(x: f32) -> f32 {
    (x + PI).rem_euclid(TAU) - PI
}
fn midi(hz: f32) -> f32 {
    69. + 12. * (hz.max(16.) / 440.).log2()
}
fn pc(note: f32) -> usize {
    (note.round() as i32).rem_euclid(12) as usize
}
fn nearest(note: f32, mask: u16) -> f32 {
    let mut best = 12.;
    for i in 0..12 {
        if mask & (1 << i) != 0 {
            let d = 6. - (note - i as f32 + 6.).rem_euclid(12.);
            if d.abs() < f32::abs(best) || (d.abs() == best.abs() && d > best) {
                best = d
            }
        }
    }
    best
}
fn gate(mag: f32, n: usize, threshold: f32) -> f32 {
    if threshold <= -71.5 {
        return 1.;
    }
    let db = 20. * (mag * 4. / n as f32).max(1e-6).log10();
    let t = ((db - threshold + 3.) / 6.).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
#[derive(Default, Clone, Copy)]
struct Mapping {
    dst: f32,
    gain: f32,
    ratio: f32,
    sweet: bool,
}
#[derive(Default, Clone, Copy)]
struct Bin {
    mag: f32,
    instant: f32,
    above: f32,
    owner: Option<usize>,
    shift: f32,
    map: Mapping,
}
struct Frame {
    bins: Vec<Bin>,
    peaks: Vec<usize>,
    scratch: Vec<Complex32>,
    work: Vec<Complex32>,
    glide_alpha: f32,
    level: f32,
}
impl Frame {
    fn analyze(
        &mut self,
        channels: &mut [Channel; 2],
        plan: &Plan,
        start: usize,
        sr: f32,
        p: &ColorProcessParams,
    ) {
        let n = plan.window.len();
        let half = n / 2;
        let cut = (0.002 * sr).round().clamp(6., (n / 16) as f32) as usize;
        for (c, ch) in channels.iter_mut().enumerate() {
            let a = &mut ch.source;
            a.analyze(plan, start, &mut self.scratch);
            a.envelope(plan, cut, &mut self.work[..n], &mut self.scratch);
            for (k, b) in self.bins[..=half].iter_mut().enumerate() {
                let phase = a.bins[k].arg();
                let step = TAU / p.resolution.overlap() as f32;
                if c == 0 || a.mag[k] > b.mag {
                    b.mag = a.mag[k];
                    b.instant = (k as f32 + wrap(phase - ch.phase[k] - step * k as f32) / step)
                        .clamp(0.5, half as f32);
                }
                ch.phase[k] = phase;
            }
        }
        self.level = (self.bins[..=half]
            .iter()
            .map(|b| b.mag * b.mag)
            .sum::<f32>()
            / (half + 1) as f32)
            .sqrt();
        self.peaks.clear();
        let bins = &self.bins;
        let radius = if n <= 1024 { 1 } else { 2 };
        for k in radius..=half - radius {
            let m = bins[k].mag;
            if m > 1e-6 * self.level
                && m >= bins[k - 1].mag
                && m > bins[k + 1].mag
                && (radius == 1 || (m >= bins[k - 2].mag && m >= bins[k + 2].mag))
            {
                self.peaks.push(k)
            }
        }
        let mut idx = 0;
        for (k, b) in self.bins[..=half].iter_mut().enumerate() {
            while idx + 1 < self.peaks.len() && 2 * k > self.peaks[idx] + self.peaks[idx + 1] {
                idx += 1;
            }
            b.owner = if p.mode == ColorMode::Resonate {
                Some(k)
            } else {
                self.peaks
                    .get(idx)
                    .copied()
                    .filter(|v| v.abs_diff(k) <= (n / 128).clamp(4, 16))
            };
            b.above = gate(b.mag, n, p.thresh_db);
        }
    }
    fn map(&mut self, p: &ColorProcessParams, sr: f32, active: u16, suppress: u16) {
        let n = p.resolution.fft_size();
        let alpha = if p.glide <= 0.001 {
            1.
        } else {
            let tau = 0.005 * 240.0_f32.powf(p.glide);
            1. - (-(p.resolution.hop_size() as f32) / (sr * tau)).exp()
        };
        for (k, b) in self.bins[..=n / 2].iter_mut().enumerate() {
            b.map = Mapping {
                dst: k as f32,
                gain: 1. - p.focus,
                ratio: 1.,
                sweet: false,
            };
            if b.owner != Some(k) {
                continue;
            }
            let note = midi(b.instant * sr / n as f32);
            if suppress & (1 << pc(note)) != 0 {
                b.map.gain = 1. - p.pull.max(p.focus);
                b.shift = 0.;
            } else if active != 0 {
                let d = nearest(note, active);
                if p.mode == ColorMode::Resonate {
                    b.shift = 0.;
                    let w = (-0.5 * (d / mix(0.42, 0.10, p.focus)).powi(2)).exp();
                    b.map.gain = mix(1., w * (1. + 0.65 * p.pull), p.pull);
                } else {
                    let target = d * p.pull + p.shift_st;
                    b.shift = if p.pull == 0. && p.shift_st == 0. {
                        0.
                    } else {
                        mix(b.shift, target, alpha)
                    };
                    let ratio = (b.shift / 12.).exp2();
                    let dst = (k as f32 * ratio).clamp(1., (n / 2 - 1) as f32);
                    b.map = Mapping {
                        dst,
                        ratio,
                        gain: 1.,
                        sweet: p.mode == ColorMode::Color && p.pull > 0.,
                    };
                }
            } else {
                b.shift = 0.;
            }
        }
        // Carry the peak trajectory into adjacent bins before the next analysis.
        for k in 0..=n / 2 {
            self.bins[k].shift = self.bins[k]
                .owner
                .map_or(0., |owner| self.bins[owner].shift);
        }
        self.glide_alpha = alpha;
    }
    fn render(
        &mut self,
        ch: &mut Channel,
        plan: &Plan,
        start: usize,
        sr: f32,
        p: &ColorProcessParams,
    ) {
        let n = plan.window.len();
        let half = n / 2;
        let a = &ch.source;
        let formant = if p.formant_snap {
            p.formant_st.round()
        } else {
            p.formant_st
        };
        let fr = (formant / 12.).exp2();
        let out = &mut self.work[..n];
        out.fill(Complex32::default());
        let overlap = p.resolution.overlap();
        let hop = n / overlap;
        // Track phase by source region so crossing a destination bin never resets it.
        for &k in &self.peaks {
            let b = self.bins[k];
            let phase = if b.map.ratio == 1. || !ch.prev_used[k] {
                ch.phase[k]
            } else {
                wrap(ch.synth[k] + TAU / overlap as f32 * b.instant * b.map.ratio)
            };
            ch.synth[k] = phase;
            ch.rotation[k] = Complex32::from_polar(1., phase - ch.phase[k]);
        }
        let sigma_bins = mix(6., 0.75, p.focus);
        let mut input = 0.;
        let mut retained = 0.;
        for k in 0..=half {
            let b = self.bins[k];
            let owner = b.owner.unwrap_or(k);
            let peak = self.bins[owner];
            let m = peak.map;
            input += a.mag[k].powi(2);
            ch.prev_used[k] = b.owner.is_some() && p.mode != ColorMode::Resonate;
            let rotation = if m.ratio == 1. {
                Complex32::new(1., 0.)
            } else {
                ch.rotation[owner]
            };
            if k != owner {
                ch.synth[k] = wrap(ch.phase[k] + ch.synth[owner] - ch.phase[owner]);
            }
            let dst_f = k as f32 + (m.dst - owner as f32);
            if dst_f != k as f32 && !(1.0..=(half - 1) as f32).contains(&dst_f) {
                continue;
            }
            let mut gain = m.gain;
            if p.mode == ColorMode::Resonate {
                gain = mix(ch.resonate_gain[k], gain, self.glide_alpha);
            } else {
                let dist = k.abs_diff(owner);
                if dist > 0 && p.focus > 0. {
                    let skirt = (-0.5 * (dist as f32 / sigma_bins).powi(2)).exp();
                    gain *= mix(1., skirt, p.focus);
                }
            }
            ch.resonate_gain[k] = gain;
            gain *= peak.above;
            retained += (a.mag[k] * gain.min(1.)).powi(2);
            if b.owner.is_some() && (dst_f != k as f32 || fr != 1.) {
                gain *= ((interpolate(&a.env[..=half], (dst_f / fr).min(half as f32)) + EPS)
                    / (a.env[k] + EPS))
                    .clamp(0.125, 8.);
            }
            if m.sweet && a.mag[k] > self.level * 0.001 {
                gain *= 1.
                    + (0.40 * peak.above * (self.level / (a.mag[k] + self.level)).powf(0.65))
                        .min(3.);
            }
            let dst_lo = dst_f.floor() as usize;
            let frac = dst_f.fract();
            let value = a.bins[k] * rotation * gain;
            if frac > 0. {
                // Align both contributions at the Hann window center. Adjacent
                // bins differ by pi there and would cancel halfway through a glide.
                let centered = value * Complex32::from_polar(1., PI * frac);
                out[dst_lo] += centered * (1. - frac);
                out[(dst_lo + 1).min(half - 1)] -= centered * frac;
            } else {
                out[dst_lo] += value;
            }
        }
        let decay = if p.bloom <= 0.001 {
            0.
        } else {
            (-(hop as f32) / (sr * 0.02 * 100_f32.powf(p.bloom))).exp()
        };
        let mut power = 0.;
        for (k, v) in out[..=half].iter_mut().enumerate() {
            let f = k.max(1) as f32 * sr / n as f32;
            *v *= (f / 1000.).powf(p.tilt * 0.45).clamp(0.25, 4.);
            let tail = ch.bloom[k]
                * decay
                * Complex32::from_polar(1., TAU / overlap as f32 * (k % overlap) as f32);
            if tail.norm_sqr() > v.norm_sqr() && tail.norm_sqr() > 1e-20 {
                *v = tail;
            }
            ch.bloom[k] = if decay == 0. {
                Complex32::default()
            } else {
                *v
            };
            power += v.norm_sqr();
        }
        let makeup = mix(
            1.,
            (retained / (power + 1e-20)).sqrt().clamp(0.5, 3.),
            retained / (input + 1e-20),
        );
        let snap = ((a.flux - 0.15) * 2.5).clamp(0., 0.85) * p.snap;
        for k in 0..=half {
            let dry = if p.gate_mute {
                0.
            } else {
                1. - self.bins[k].above
            };
            out[k] = (out[k] * makeup + a.bins[k] * dry) * (1. - snap) + a.bins[k] * snap;
            if k == 0 || k == half {
                out[k].im = 0.
            } else {
                out[n - k] = out[k].conj();
            }
            ch.output[k] = out[k].norm();
        }
        plan.inverse.process_with_scratch(out, &mut self.scratch);
        for (i, w) in plan.window.iter().enumerate() {
            ch.ola[(start + i) % n] += out[i].re * w / (0.375 * overlap as f32 * n as f32);
        }
    }
    fn publish(&self, channels: &[Channel; 2], plan: &Plan, sr: f32, t: &ColorTelemetry) {
        let n = plan.window.len();
        let norm = |m: f32| (1. + 20. * (m * 4. / n as f32).max(EPS).log10() / 72.).clamp(0., 1.);
        let update = |slot: &AtomicU32, m| {
            slot.store(
                mix(f32::from_bits(slot.load(Relaxed)), norm(m), 0.35).to_bits(),
                Relaxed,
            )
        };
        for (i, map) in plan.display_map.iter().enumerate() {
            let sample = |x: &[f32]| match *map {
                DisplayBinMap::Range(l, h) => x[l..=h].iter().copied().fold(0., f32::max),
                DisplayBinMap::Interp(j) => interpolate(x, j),
            };
            update(
                &t.spec_in[i],
                sample(&channels[0].source.mag).max(sample(&channels[1].source.mag)),
            );
            update(
                &t.spec_out[i],
                sample(&channels[0].output).max(sample(&channels[1].output)),
            );
        }
        let mut energy = [0_f32; 12];
        for b in &self.bins[1..=n / 2] {
            let e = &mut energy[pc(midi(b.instant * sr / n as f32))];
            *e = e.max(b.mag);
        }
        for (slot, m) in t.note_energy.iter().zip(energy) {
            update(slot, m)
        }
    }
}
struct Channel {
    source: Source,
    lo: Split,
    hi: Split,
    ola: Vec<f32>,
    phase: Vec<f32>,
    synth: Vec<f32>,
    resonate_gain: Vec<f32>,
    prev_used: Vec<bool>,
    rotation: Vec<Complex32>,
    bloom: Vec<Complex32>,
    output: Vec<f32>,
}
impl Channel {
    fn new() -> Self {
        Self {
            source: Source::new(),
            lo: Split::default(),
            hi: Split::default(),
            ola: vec![0.; COLOR_MAX_FFT],
            phase: vec![0.; COLOR_MAX_BINS],
            synth: vec![0.; COLOR_MAX_BINS],
            resonate_gain: vec![1.; COLOR_MAX_BINS],
            prev_used: vec![false; COLOR_MAX_BINS],
            rotation: vec![Complex32::default(); COLOR_MAX_BINS],
            bloom: vec![Complex32::default(); COLOR_MAX_BINS],
            output: vec![0.; COLOR_MAX_BINS],
        }
    }
    fn reset(&mut self) {
        self.source.ring.fill(0.);
        self.source.previous.fill(0.);
        self.ola.fill(0.);
        self.phase.fill(0.);
        self.synth.fill(0.);
        self.resonate_gain.fill(1.);
        self.prev_used.fill(false);
        self.bloom.fill(Complex32::default());
        self.lo = Split::default();
        self.hi = Split::default();
    }
}
impl ColorTelemetry {
    pub fn clear(&self) {
        for x in self
            .spec_in
            .iter()
            .chain(&self.spec_out)
            .chain(&self.note_energy)
            .chain([&self.peak_in, &self.peak_out])
        {
            x.store(0, Relaxed);
        }
        self.effective_active_mask.store(0, Relaxed);
        self.effective_suppress_mask.store(0, Relaxed);
        self.midi_active.store(false, Relaxed);
    }
}
pub fn notes_from_masks(active: u16, suppress: u16) -> [PitchClassState; 12] {
    std::array::from_fn(|i| {
        if suppress & (1 << i) != 0 {
            PitchClassState::Suppress
        } else if active & (1 << i) != 0 {
            PitchClassState::Active
        } else {
            PitchClassState::Remap
        }
    })
}
// The rack reserves the bottom of both split controls for OFF.
pub fn color_rack_split_hz(high: bool, v: f32) -> f32 {
    if v < 0.01 {
        return 0.;
    }
    let (min, ratio) = if high { (400., 45_f32) } else { (40., 100_f32) };
    min * ratio.powf((v - 0.01) / 0.99)
}
pub fn color_rack_split_norm(high: bool, hz: f32) -> f32 {
    if hz <= 0. {
        return 0.;
    }
    let (min, ratio) = if high { (400., 45_f32) } else { (40., 100_f32) };
    0.01 + 0.99 * (hz / min).log(ratio).clamp(0., 1.)
}
pub struct ColorMidiTracker {
    live_mask: u16,
    held_notes: [bool; 128],
    held_pc_counts: [u8; 12],
    held_total: u16,
    latched_mask: u16,
}
impl Default for ColorMidiTracker {
    fn default() -> Self {
        Self {
            live_mask: 0,
            held_notes: [false; 128],
            held_pc_counts: [0; 12],
            held_total: 0,
            latched_mask: 0,
        }
    }
}
impl ColorMidiTracker {
    pub fn masks(&self) -> (u16, u16) {
        (self.live_mask, self.latched_mask)
    }
    pub fn note_on(&mut self, note: u8) {
        let i = note as usize;
        if i >= 128 || self.held_notes[i] {
            return;
        }
        if self.held_total == 0 {
            self.latched_mask = 0;
        }
        self.held_notes[i] = true;
        self.held_pc_counts[i % 12] += 1;
        self.held_total += 1;
        self.live_mask |= 1 << (i % 12);
        self.latched_mask |= 1 << (i % 12);
    }
    pub fn note_off(&mut self, note: u8) {
        let i = note as usize;
        if i < 128 && self.held_notes[i] {
            self.held_notes[i] = false;
            self.held_pc_counts[i % 12] -= 1;
            self.held_total -= 1;
            if self.held_pc_counts[i % 12] == 0 {
                self.live_mask &= !(1 << (i % 12));
            }
        }
    }
    pub fn clear_midi(&mut self) {
        self.held_notes.fill(false);
        self.held_pc_counts.fill(0);
        self.held_total = 0;
        self.live_mask = 0;
        self.latched_mask = 0;
    }
}
pub struct ColorStereo {
    level_slew: f32,
    peak_decay: f32,
    sr: f32,
    plans: [Plan; 3],
    resolution: ColorResolution,
    frame: Frame,
    channels: [Channel; 2],
    cursor: usize,
    latency: u32,
    levels: Option<[f32; 3]>,
    midi: ColorMidiTracker,
}
impl ColorStereo {
    pub fn new(sample_rate: f32) -> Self {
        let mut planner = FftPlanner::new();
        let plans = std::array::from_fn(|i| Plan::new(&mut planner, 1024 << i, sample_rate));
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
            level_slew: 1. - (-1. / (sample_rate * 0.005)).exp(),
            peak_decay: (-1. / (sample_rate * 0.15)).exp(),
            sr: sample_rate,
            plans,
            resolution: ColorResolution::default(),
            frame: Frame {
                scratch: vec![Complex32::default(); len],
                work: vec![Complex32::default(); COLOR_MAX_FFT],
                bins: vec![Bin::default(); COLOR_MAX_BINS],
                peaks: Vec::with_capacity(COLOR_MAX_BINS),
                glide_alpha: 1.,
                level: 0.,
            },
            channels: std::array::from_fn(|_| Channel::new()),
            cursor: 0,
            levels: None,
            latency: 0,
            midi: Default::default(),
        }
    }
    pub fn note_on(&mut self, note: u8) {
        self.midi.note_on(note)
    }
    pub fn note_off(&mut self, note: u8) {
        self.midi.note_off(note)
    }
    pub fn clear_midi(&mut self) {
        self.midi.clear_midi()
    }
    pub fn set_sample_rate(&mut self, sr: f32) {
        if self.sr != sr {
            *self = Self::new(sr);
        }
    }
    fn reset_audio(&mut self) {
        for ch in &mut self.channels {
            ch.reset()
        }
        self.cursor = 0;
        self.levels = None;
        self.frame.bins.fill(Bin::default());
    }
    pub fn reset(&mut self) {
        self.reset_audio();
        self.clear_midi();
    }
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        p: &ColorProcessParams,
        t: &ColorTelemetry,
    ) {
        self.process_inner(left, right, p, Some(t), None);
    }
    pub fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: &ColorProcessParams,
        t: Option<&ColorTelemetry>,
        external_midi: Option<(u16, u16)>,
    ) -> (f32, f32) {
        let mut left = [in_l];
        let mut right = [in_r];
        self.process_inner(&mut left, &mut right, p, t, external_midi);
        (left[0], right[0])
    }
    // Block and rack callers share one kernel. Keep peak decay and setup per block.
    #[inline]
    fn process_inner(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        p: &ColorProcessParams,
        t: Option<&ColorTelemetry>,
        external_midi: Option<(u16, u16)>,
    ) {
        let (live, latch) = external_midi.unwrap_or_else(|| self.midi.masks());
        if self.latency != p.latency_samples() || self.resolution != p.resolution {
            self.resolution = p.resolution;
            self.reset_audio();
            self.latency = p.latency_samples();
        }
        let mut active = 0;
        let mut suppress = 0;
        match p.midi_mode {
            ColorMidiMode::Off => {
                for (i, state) in p.notes.iter().enumerate() {
                    match state {
                        PitchClassState::Active => active |= 1 << i,
                        PitchClassState::Suppress => suppress |= 1 << i,
                        _ => {}
                    }
                }
            }
            ColorMidiMode::Live => active = live,
            ColorMidiMode::Latch => active = latch,
        }
        if let Some(t) = t {
            t.effective_active_mask.store(active, Relaxed);
            t.effective_suppress_mask.store(suppress, Relaxed);
            t.midi_active
                .store(p.midi_mode != ColorMidiMode::Off && active != 0, Relaxed);
        }
        let hi = p.hi_split_hz;
        for ch in &mut self.channels {
            ch.lo.configure(
                self.sr,
                if hi > 0. {
                    p.lo_split_hz.min(hi)
                } else {
                    p.lo_split_hz
                },
            );
            ch.hi.configure(self.sr, hi);
        }
        let n = p.resolution.fft_size();
        let hop = p.resolution.hop_size();
        let plan = &self.plans[p.resolution.plan_index()];
        let targets = [
            p.mix,
            p.out_gain,
            if active != 0 || p.midi_mode == ColorMidiMode::Off {
                1.
            } else {
                0.
            },
        ];
        let levels = self.levels.get_or_insert(targets);
        let slew = self.level_slew;
        let mut peaks = [0_f32; 2];
        let len = left.len().min(right.len());
        for (l, r) in left.iter_mut().zip(right) {
            for (v, target) in levels.iter_mut().zip(targets) {
                *v += slew * (target - *v);
            }
            for (ch, sample) in self.channels.iter_mut().zip([l, r]) {
                let x = clean(*sample).clamp(-16., 16.);
                peaks[0] = peaks[0].max(x.abs());
                *sample = if p.enabled {
                    let mut dry = std::mem::replace(&mut ch.source.ring[self.cursor], x);
                    let mut delta = std::mem::take(&mut ch.ola[self.cursor]) - dry;
                    ch.lo.process(&mut dry, &mut delta, true);
                    ch.hi.process(&mut dry, &mut delta, false);
                    clean((dry + levels[0] * levels[2] * delta) * levels[1]).clamp(-16., 16.)
                } else {
                    x
                };
                peaks[1] = peaks[1].max(sample.abs());
            }
            if p.enabled {
                self.cursor = (self.cursor + 1) % n;
                if self.cursor.is_multiple_of(hop) {
                    self.frame
                        .analyze(&mut self.channels, plan, self.cursor, self.sr, p);
                    self.frame.map(p, self.sr, active, suppress);
                    for ch in &mut self.channels {
                        self.frame.render(ch, plan, self.cursor, self.sr, p);
                    }
                    if let Some(t) = t {
                        self.frame.publish(&self.channels, plan, self.sr, t);
                    }
                }
            }
        }
        if let Some(t) = t {
            let decay = if len == 1 {
                self.peak_decay
            } else {
                (-(len as f32) / (self.sr * 0.15)).exp()
            };
            for (slot, peak) in [&t.peak_in, &t.peak_out].into_iter().zip(peaks) {
                slot.store(
                    peak.max(f32::from_bits(slot.load(Relaxed)) * decay)
                        .to_bits(),
                    Relaxed,
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use PitchClassState::*;
    const MODES: [ColorMode; 3] = [ColorMode::Remap, ColorMode::Color, ColorMode::Resonate];
    fn params() -> ColorProcessParams {
        let mut notes = [Remap; 12];
        notes[0] = Active;
        notes[9] = Active;
        ColorProcessParams {
            notes,
            snap: 0.,
            glide: 0.,
            bloom: 0.,
            ..Default::default()
        }
    }
    #[test]
    fn rack_slew_and_peak_decay_follow_sample_rate_changes() {
        let mut engine = ColorStereo::new(48000.);
        let t = ColorTelemetry::default();
        for sr in [48000., 96000.] {
            engine.set_sample_rate(sr);
            let mut p = params();
            p.mix = 0.;
            engine.process_sample(1., 1., &p, Some(&t), None);
            p.mix = 1.;
            engine.process_sample(0., 0., &p, Some(&t), None);
            assert_eq!(engine.levels.unwrap()[0], 1. - (-1. / (sr * 0.005)).exp());
            assert_eq!(
                f32::from_bits(t.peak_in.load(Relaxed)),
                (-1. / (sr * 0.15)).exp()
            );
            engine.process(&mut [0.; 64], &mut [0.; 64], &p, &t);
            let peak = f32::from_bits(t.peak_in.load(Relaxed));
            assert!((peak - (-65. / (sr * 0.15)).exp()).abs() < 1e-6);
        }
    }

    fn sine(hz: f32, i: usize) -> f32 {
        (TAU * hz * i as f32 / 48000.).sin()
    }
    fn render(p: ColorProcessParams, hz: f32, amp: f32) -> Vec<f32> {
        let mut l: Vec<_> = (0..24000).map(|i| amp * sine(hz, i)).collect();
        let mut r = l.clone();
        ColorStereo::new(48000.).process(&mut l, &mut r, &p, &ColorTelemetry::default());
        assert_eq!(l, r);
        l.split_off(12000)
    }
    fn tone(x: &[f32], hz: f32) -> f32 {
        x.iter()
            .enumerate()
            .map(|(i, v)| Complex32::from_polar(*v, TAU * hz * i as f32 / 48000.))
            .sum::<Complex32>()
            .norm()
            * 2.
            / x.len() as f32
    }
    #[test]
    fn remap_snaps_off_pitch_sine_to_nearest_active_note() {
        for mode in &MODES[..2] {
            let x = render(
                ColorProcessParams {
                    mode: *mode,
                    ..params()
                },
                466.16,
                1.,
            );
            assert!(tone(&x, 440.) > 0.4 && tone(&x, 466.16) < 0.1);
        }
        assert_eq!(nearest(69., (1 << 8) | (1 << 10)), 1.);
    }
    #[test]
    fn suppress_state_attenuates_marked_pitch_class() {
        let mut p = params();
        let reference = render(p, 440., 1.);
        p.notes[9] = Suppress;
        assert!(rms(&render(p, 440., 1.)) < 0.05 * rms(&reference));
    }
    #[test]
    fn resonate_mode_shapes_active_and_rejects_suppressed() {
        let mut p = params();
        p.mode = ColorMode::Resonate;
        p.shift_st = 12.;
        assert!(tone(&render(p, 440., 1.), 440.) > 0.8);
        p.notes[9] = Suppress;
        assert!(rms(&render(p, 440., 1.)) < 0.05);
    }
    #[test]
    fn spectral_threshold_mute_and_dry_modes() {
        let mut p = params();
        p.thresh_db = -30.;
        for mute in [true, false] {
            p.gate_mute = mute;
            let quiet = render(p, 466.16, 0.001);
            if mute {
                assert!(rms(&quiet) < 1e-7)
            } else {
                assert!((tone(&quiet, 466.16) - 0.001).abs() < 1e-5)
            }
            assert!(tone(&render(p, 466.16, 1.), 440.) > 0.4);
        }
        assert!((gate(51.2, 2048, -20.) - 0.5).abs() < 1e-5);
    }
    #[test]
    fn midi_live_and_latch_state_machine() {
        let mut p = params();
        p.midi_mode = ColorMidiMode::Live;
        for (i, x) in render(p, 466.16, 1.).iter().enumerate() {
            assert_eq!(*x, sine(466.16, i + 12000 - 2048));
        }
        let mut e = ColorStereo::new(48000.);
        let t = ColorTelemetry::default();
        let mask = |e: &mut ColorStereo, p: &ColorProcessParams| {
            e.process(&mut [], &mut [], p, &t);
            t.effective_active_mask.load(Relaxed)
        };
        e.note_on(48);
        e.note_on(60);
        e.note_off(48);
        assert_eq!(mask(&mut e, &p), 1);
        e.note_on(64);
        e.note_off(60);
        e.note_off(64);
        assert_eq!(mask(&mut e, &p), 0);
        p.midi_mode = ColorMidiMode::Latch;
        assert_eq!(mask(&mut e, &p), 17);
        e.note_on(62);
        assert_eq!(mask(&mut e, &p), 4);
        e.reset();
        assert_eq!(mask(&mut e, &p), 0);
    }
    #[test]
    fn lo_and_hi_split_preserve_sub_and_air_bands() {
        let mut p = params();
        p.notes.fill(Remap);
        p.focus = 1.;
        p.lo_split_hz = 400.;
        p.hi_split_hz = 4000.;
        for f in [40., 16000.] {
            let wet = render(p, f, 1.);
            let dry = render(ColorProcessParams { mix: 0., ..p }, f, 1.);
            assert!(wet.iter().zip(dry).all(|(a, b)| (a - b).abs() < 0.01));
        }
        for v in [0., 0.2, 0.8, 1.] {
            assert!((color_lo_split_norm(color_lo_split_hz(v)) - v).abs() < 1e-5);
            assert!((color_hi_split_norm(color_hi_split_hz(v)) - v).abs() < 1e-5);
        }
    }
    #[test]
    fn bloom_extends_spectral_decay_and_silence_stays_silent() {
        for mode in MODES {
            let p = ColorProcessParams {
                mode,
                bloom: 0.9,
                ..params()
            };
            let mut l = [0.; 8192];
            let mut r = l;
            let t = ColorTelemetry::default();
            let mut e = ColorStereo::new(48000.);
            e.process(&mut l, &mut r, &p, &t);
            assert!(l.iter().all(|x| *x == 0.));
            l[123] = 1.;
            e.process(&mut l, &mut r, &p, &t);
            assert!(rms(&l[4096..]) > 1e-6);
        }
    }
    #[test]
    fn all_modes_finite_across_sample_rates() {
        for sr in [44100., 48000., 96000.] {
            let mut e = ColorStereo::new(sr);
            for mode in MODES {
                let mut l = [0.1; 8192];
                l[0] = f32::INFINITY;
                l[1] = f32::NAN;
                let mut r = l;
                e.process(
                    &mut l,
                    &mut r,
                    &ColorProcessParams {
                        mode,
                        ..Default::default()
                    },
                    &ColorTelemetry::default(),
                );
                assert!(l.iter().chain(&r).all(|x| x.is_finite()));
            }
        }
    }
    #[test]
    fn empty_mask_preserves_pitch_and_respects_focus() {
        for mode in MODES {
            let mut p = ColorProcessParams {
                mode,
                notes: [Remap; 12],
                focus: 0.6,
                shift_st: 12.,
                ..params()
            };
            assert!((tone(&render(p, 440., 1.), 440.) - 0.4).abs() < 0.01);
            p.notes[9] = Suppress;
            assert!(rms(&render(p, 440., 1.)) < 0.05);
        }
    }

    #[test]
    fn bypass_and_resolution_clear_audio_without_losing_held_notes() {
        let mut engine = ColorStereo::new(48000.);
        let t = ColorTelemetry::default();
        engine.note_on(60);
        let mut p = ColorProcessParams {
            midi_mode: ColorMidiMode::Live,
            ..params()
        };
        let mut l = [0.25; 4096];
        let mut r = l;
        engine.process(&mut l, &mut r, &p, &t);
        for (enabled, resolution) in [
            (true, ColorResolution::Standard),
            (false, ColorResolution::Standard),
            (true, ColorResolution::High),
        ] {
            p.enabled = enabled;
            p.resolution = resolution;
            l.fill(if enabled { 0. } else { 0.3 });
            r = l;
            engine.process(&mut l, &mut r, &p, &t);
            assert!(
                l.iter()
                    .chain(&r)
                    .all(|x| *x == if enabled { 0. } else { 0.3 })
            );
            assert_eq!(t.effective_active_mask.load(Relaxed), 1);
        }
    }

    #[test]
    fn neutral_reconstructs_delayed_input() {
        for mode in MODES {
            let p = ColorProcessParams {
                mode,
                pull: 0.,
                focus: 0.,
                ..params()
            };
            for (i, x) in render(p, 466.16, 1.).iter().enumerate() {
                assert!((*x - sine(466.16, i + 12000 - 2048)).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn hq_unity_and_latency() {
        let resolution = ColorResolution::ChordHq;
        assert_eq!(
            (
                resolution.overlap(),
                resolution.hop_size(),
                resolution.latency_samples()
            ),
            (8, 512, 4096)
        );
        let p = ColorProcessParams {
            resolution,
            pull: 0.,
            focus: 0.,
            ..params()
        };
        let mut l: Vec<_> = (0..16384).map(|i| sine(473., i)).collect();
        let mut r = l.clone();
        ColorStereo::new(48000.).process(&mut l, &mut r, &p, &ColorTelemetry::default());
        for (i, &sample) in l.iter().enumerate() {
            let expected = if i < 4096 { 0. } else { sine(473., i - 4096) };
            assert!(sample.is_finite() && (sample - expected).abs() < 1e-5);
            assert_eq!(sample, r[i]);
        }
    }
    #[test]
    fn focus_tapers_owned_skirts() {
        let mut p = ColorProcessParams {
            pull: 0.,
            focus: 0.,
            ..params()
        };
        let mut engine = ColorStereo::new(48000.);
        let t = ColorTelemetry::default();
        let mut skirt = |focus| {
            p.focus = focus;
            let mut l: Vec<_> = (0..8192).map(|i| sine(468.75, i)).collect();
            let mut r = l.clone();
            engine.process(&mut l, &mut r, &p, &t);
            assert_eq!(engine.frame.bins[21].owner, Some(20));
            let output = &engine.channels[0].output;
            output[21] / output[20]
        };
        assert!((skirt(0.) - 0.5).abs() < 0.001);
        assert!(skirt(1.) < 0.22);
    }
    #[test]
    fn glide_tracks_fractional_destinations_and_moving_peaks() {
        let mut engine = ColorStereo::new(48000.);
        let frame = &mut engine.frame;
        let p = ColorProcessParams {
            glide: 1.,
            pull: 0.,
            shift_st: 12.,
            ..params()
        };
        for k in 20..=21 {
            frame.bins[20].owner = Some(k);
            frame.bins[21].owner = Some(k);
            frame.map(&p, 48000., 1, 0);
            let shift = 12. * (1. - (-((k - 19) as f32) * 512. / (48000. * 1.2)).exp());
            assert!((frame.bins[k].shift - shift).abs() < 1e-5);
            assert!(frame.bins[k].map.dst.fract() > 0.);
        }
    }
    #[test]
    fn remap_glide_splits_a_partial_between_adjacent_bins() {
        let mut engine = ColorStereo::new(48000.);
        let frame = &mut engine.frame;
        let ch = &mut engine.channels[0];
        let p = ColorProcessParams {
            glide: 1.,
            pull: 0.,
            shift_st: 12.,
            ..params()
        };
        let k = 20;
        frame.peaks.push(k);
        frame.bins[k].owner = Some(k);
        frame.bins[k].above = 1.;
        frame.bins[k].instant = k as f32;
        ch.source.bins[k] = Complex32::new(1., 0.);
        ch.source.mag[k] = 1.;
        ch.source.env.fill(1.);
        let plan = &engine.plans[p.resolution.plan_index()];
        let mut last = 0.;
        for _ in 0..7 {
            frame.map(&p, 48000., 1, 0);
            frame.render(ch, plan, 0, 48000., &p);
            let sum = ch.output[k] + ch.output[k + 1];
            let fraction = ch.output[k + 1] / sum;
            assert!(fraction > last && fraction < 1.);
            assert!((fraction - frame.bins[k].map.dst.fract()).abs() < 1e-5);
            last = fraction;
        }
    }

    #[test]
    fn resonate_glide_slews_chord_changes() {
        let mut engine = ColorStereo::new(48000.);
        let mut p = ColorProcessParams {
            mode: ColorMode::Resonate,
            ..params()
        };
        let t = ColorTelemetry::default();
        let mut run = |p: &ColorProcessParams| {
            let mut l: Vec<_> = (0..512).map(|i| sine(468.75, i)).collect();
            let mut r = l.clone();
            engine.process(&mut l, &mut r, p, &t);
            engine.channels[0].resonate_gain[20]
        };
        p.notes = [Remap; 12];
        p.notes[10] = Active;
        for _ in 0..6 {
            run(&p);
        }
        let before = run(&p);
        p.glide = 1.;
        p.notes[10] = Remap;
        p.notes[0] = Active;
        let after = run(&p);
        assert!(before > 1. && after < before && after > before * 0.98);
        p.glide = 0.;
        assert!(run(&p) < 0.001);
    }
}
