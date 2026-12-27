//! Stereo parametric equalizer. The graph and FIR designer share the IIR transfer functions.
use crate::fx::flush_denormal;
use rustfft::{
    Fft, FftPlanner,
    num_complex::{Complex32 as C, Complex64 as Z},
};
use std::{
    f64::consts::PI,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

pub const EQ_MAX_BANDS: usize = 16;
pub const EQ_SPECTRUM_BINS: usize = crate::spectrum::SPECTRUM_DISPLAY_BINS;
pub const EQ_FREQ_MIN_HZ: f32 = 10.;
pub const EQ_FREQ_MAX_HZ: f32 = 22000.;
pub const EQ_GAIN_MIN_DB: f32 = -30.;
pub const EQ_GAIN_MAX_DB: f32 = 30.;
pub const EQ_Q_MIN: f32 = 0.1;
pub const EQ_Q_MAX: f32 = 30.;
pub const EQ_SCALE_MIN: f32 = -2.;
pub const EQ_SCALE_MAX: f32 = 2.;
pub const EQ_OUT_GAIN_MIN_DB: f32 = -24.;
pub const EQ_OUT_GAIN_MAX_DB: f32 = 24.;
pub const EQ_LINPHASE_FFT_SIZE: usize = 4096;
const N: usize = EQ_LINPHASE_FFT_SIZE;
const HOP: usize = N / 4;
const LATENCY: usize = N / 2;
const ANALYSIS: usize = 4096;
pub fn eq_freq(n: f32) -> f32 {
    EQ_FREQ_MIN_HZ * (EQ_FREQ_MAX_HZ / EQ_FREQ_MIN_HZ).powf(n.clamp(0., 1.))
}
pub fn eq_freq_norm(hz: f32) -> f32 {
    (hz / EQ_FREQ_MIN_HZ)
        .log(EQ_FREQ_MAX_HZ / EQ_FREQ_MIN_HZ)
        .clamp(0., 1.)
}
pub fn eq_q(n: f32) -> f32 {
    EQ_Q_MIN * (EQ_Q_MAX / EQ_Q_MIN).powf(n.clamp(0., 1.))
}
pub fn eq_q_norm(q: f32) -> f32 {
    (q / EQ_Q_MIN).log(EQ_Q_MAX / EQ_Q_MIN).clamp(0., 1.)
}
pub use crate::spectrum::bin_hz as eq_bin_hz;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqShape {
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
    Notch,
    BandPass,
    TiltShelf,
    AllPass,
}
impl EqShape {
    pub fn has_gain(self) -> bool {
        matches!(
            self,
            Self::Bell | Self::LowShelf | Self::HighShelf | Self::TiltShelf
        )
    }
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqSlope {
    Db6,
    Db12,
    Db18,
    Db24,
    Db36,
    Db48,
    Db72,
    Db96,
}
impl EqSlope {
    pub fn order(self) -> usize {
        [1, 2, 3, 4, 6, 8, 12, 16][self as usize]
    }
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPlacement {
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPhaseMode {
    ZeroLatency,
    LinearPhase,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct EqBandParams {
    pub used: bool,
    pub enabled: bool,
    pub solo: bool,
    pub shape: EqShape,
    pub slope: EqSlope,
    pub placement: EqPlacement,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}
impl Default for EqBandParams {
    fn default() -> Self {
        Self {
            used: false,
            enabled: true,
            solo: false,
            shape: EqShape::Bell,
            slope: EqSlope::Db12,
            placement: EqPlacement::Stereo,
            freq_hz: 1000.,
            gain_db: 0.,
            q: 0.707,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EqSlotConfig {
    pub bands: [EqBandParams; EQ_MAX_BANDS],
    pub phase_mode: EqPhaseMode,
}
impl Default for EqSlotConfig {
    fn default() -> Self {
        Self {
            bands: [Default::default(); EQ_MAX_BANDS],
            phase_mode: EqPhaseMode::ZeroLatency,
        }
    }
}
type SparseEq = std::collections::BTreeMap<String, EqSlotConfig>;
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "SparseEq", into = "SparseEq")]
pub struct FxEqBank {
    slots: [EqSlotConfig; crate::NUM_FX_BUSES * crate::NUM_FX_SLOTS],
}
impl Default for FxEqBank {
    fn default() -> Self {
        Self {
            slots: [Default::default(); crate::NUM_FX_BUSES * crate::NUM_FX_SLOTS],
        }
    }
}
impl FxEqBank {
    pub fn slot(&self, bus: usize, slot: usize) -> &EqSlotConfig {
        &self.slots[bus * crate::NUM_FX_SLOTS + slot]
    }
    pub fn set(&mut self, bus: usize, slot: usize, config: EqSlotConfig) {
        self.slots[bus * crate::NUM_FX_SLOTS + slot] = config;
    }
}
impl From<FxEqBank> for SparseEq {
    fn from(bank: FxEqBank) -> Self {
        bank.slots
            .iter()
            .enumerate()
            .filter(|(_, c)| **c != EqSlotConfig::default())
            .map(|(i, c)| {
                (
                    format!("{}:{}", i / crate::NUM_FX_SLOTS, i % crate::NUM_FX_SLOTS),
                    *c,
                )
            })
            .collect()
    }
}
impl From<SparseEq> for FxEqBank {
    fn from(map: SparseEq) -> Self {
        let mut bank = Self::default();
        for (key, config) in map {
            if let Some((b, s)) = key.split_once(':')
                && let (Ok(b), Ok(s)) = (b.parse::<usize>(), s.parse::<usize>())
                && b < crate::NUM_FX_BUSES
                && s < crate::NUM_FX_SLOTS
            {
                bank.set(b, s, config);
            }
        }
        bank
    }
}
impl EqBandParams {
    pub fn normalized(&self, k: usize) -> f32 {
        match k {
            0 => eq_freq_norm(self.freq_hz),
            1 => self.gain_db / 60. + 0.5,
            _ => eq_q_norm(self.q),
        }
    }
    pub fn set_normalized(&mut self, k: usize, n: f32) {
        let n = n.clamp(0., 1.);
        match k {
            0 => self.freq_hz = eq_freq(n),
            1 => self.gain_db = (n - 0.5) * 60.,
            _ => self.q = eq_q(n),
        }
    }
}
pub fn apply_eq_mod_offsets(
    config: &EqSlotConfig,
    globals: [f32; 3],
    offset: impl Fn(usize) -> f32,
) -> EqProcessParams {
    let value = |i: usize| (globals[i] + offset(i)).clamp(0., 1.);
    let mut bands = config.bands;
    for (i, b) in bands.iter_mut().enumerate() {
        if b.used {
            for k in 0..3 {
                let delta = offset(3 + i * 3 + k);
                if delta != 0. {
                    b.set_normalized(k, b.normalized(k) + delta);
                }
            }
        }
    }
    EqProcessParams {
        bands,
        phase_mode: config.phase_mode,
        enabled: true,
        scale: value(0) * 4. - 2.,
        out_gain_db: value(1) * 48. - 24.,
        mix: value(2),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqProcessParams {
    pub bands: [EqBandParams; EQ_MAX_BANDS],
    pub scale: f32,
    pub out_gain_db: f32,
    pub mix: f32,
    pub phase_mode: EqPhaseMode,
    pub enabled: bool,
}
impl Default for EqProcessParams {
    fn default() -> Self {
        Self {
            bands: [Default::default(); EQ_MAX_BANDS],
            scale: 1.,
            out_gain_db: 0.,
            mix: 1.,
            phase_mode: EqPhaseMode::ZeroLatency,
            enabled: true,
        }
    }
}
impl EqPhaseMode {
    pub fn latency_samples(self) -> u32 {
        if self == Self::LinearPhase {
            LATENCY as u32
        } else {
            0
        }
    }
}
impl EqProcessParams {
    pub fn latency_samples(&self) -> u32 {
        self.phase_mode.latency_samples()
    }
    fn solo(&self) -> Option<usize> {
        self.bands
            .iter()
            .position(|b| b.used && b.enabled && b.solo)
    }
}

#[derive(Clone, Copy, Default)]
struct Coeff {
    b: [f64; 3],
    a: [f64; 2],
}
impl Coeff {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|v| v / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }
    fn response(self, z: Z) -> Z {
        (self.b[0] + z * (self.b[1] + z * self.b[2])) / (1. + z * (self.a[0] + z * self.a[1]))
    }
    fn tick(self, state: &mut [f64; 2], x: f64) -> f64 {
        let y = clean(self.b[0] * x + state[0]);
        state[0] = clean(self.b[1] * x - self.a[0] * y + state[1]);
        state[1] = clean(self.b[2] * x - self.a[1] * y);
        y
    }
}
fn clean(x: f64) -> f64 {
    if x.is_normal() { x } else { 0. }
}
fn sample(x: f32) -> f32 {
    if x.is_finite() { flush_denormal(x) } else { 0. }
}
#[derive(Clone, Copy, Default)]
struct Cascade {
    stages: [Coeff; 8],
    len: usize,
}
impl Cascade {
    fn push(&mut self, c: Coeff) {
        self.stages[self.len] = c;
        self.len += 1
    }
    fn design(b: EqBandParams, sr: f32, scale: f32) -> Self {
        use EqShape::*;
        let mut result = Self::default();
        if !b.used || !b.enabled {
            return result;
        }
        let w = 2. * PI * (b.freq_hz.clamp(10., sr * 0.499) as f64) / sr as f64;
        let (s, c) = w.sin_cos();
        let q = b.q.clamp(EQ_Q_MIN, EQ_Q_MAX) as f64;
        let gain = (b.gain_db * scale).clamp(-36., 36.) as f64;
        let a = 10f64.powf(gain / 40.);
        let alpha = s / (2. * q);
        let order = b.slope.order();
        // Bilinear transform with corner prewarping. Match the shelf midpoint at w.
        let shelf = |high: bool, a: f64, q: f64| {
            let sign = if high { 1. } else { -1. };
            let (p, m, t) = (a + 1., sign * (a - 1.), a.sqrt() * s / q);
            Coeff::new(
                [
                    a * (p + m * c + t),
                    -2. * a * (m + p * c),
                    a * (p + m * c - t),
                ],
                [p - m * c + t, 2. * (m - p * c), p - m * c - t],
            )
        };
        match b.shape {
            Bell => result.push(Coeff::new(
                [1. + alpha * a, -2. * c, 1. - alpha * a],
                [1. + alpha / a, -2. * c, 1. - alpha / a],
            )),
            LowShelf | HighShelf => result.push(shelf(b.shape == HighShelf, a, q)),
            TiltShelf => {
                let tq = q * (order as f64 / 2.).sqrt();
                result.push(shelf(false, 1. / a.sqrt(), tq));
                result.push(shelf(true, a.sqrt(), tq));
            }
            LowCut | HighCut => {
                let hp = b.shape == LowCut;
                if order % 2 == 1 {
                    let k = (w * 0.5).tan();
                    result.push(Coeff::new(
                        if hp { [1., -1., 0.] } else { [k, k, 0.] },
                        [1. + k, k - 1., 0.],
                    ));
                }
                for j in (0..order / 2).rev() {
                    let damping = ((2 * j + 1) as f64 * PI / (2. * order as f64)).sin()
                        * if j == 0 {
                            std::f64::consts::FRAC_1_SQRT_2 / q
                        } else {
                            1.
                        };
                    let v = if hp { (1. + c) / 2. } else { (1. - c) / 2. };
                    result.push(Coeff::new(
                        [v, if hp { -2. * v } else { 2. * v }, v],
                        [1. + s * damping, -2. * c, 1. - s * damping],
                    ));
                }
            }
            Notch | AllPass | BandPass => {
                let num = match b.shape {
                    Notch => [1., -2. * c, 1.],
                    AllPass => [1. - alpha, -2. * c, 1. + alpha],
                    _ => [alpha, 0., -alpha],
                };
                result.push(Coeff::new(num, [1. + alpha, -2. * c, 1. - alpha]));
            }
        }
        result
    }
    fn response(&self, z: Z) -> Z {
        self.stages[..self.len]
            .iter()
            .map(|c| c.response(z))
            .product()
    }
    fn tick(&self, state: &mut [[f64; 2]; 8], mut x: f64) -> f64 {
        for (c, s) in self.stages[..self.len].iter().zip(state) {
            x = c.tick(s, x)
        }
        x
    }
}

// Filtering a single projection leaves its orthogonal component untouched, except in solo.
fn route<T>(
    [l, r]: [T; 2],
    place: EqPlacement,
    solo: bool,
    mut filter: impl FnMut(usize, T) -> T,
) -> [T; 2]
where
    T: Copy
        + Default
        + std::ops::Add<Output = T>
        + std::ops::Sub<Output = T>
        + std::ops::Mul<f64, Output = T>,
{
    use EqPlacement::*;
    let bypass = |x| if solo { T::default() } else { x };
    match place {
        Stereo => [filter(0, l), filter(1, r)],
        Left => [filter(0, l), bypass(r)],
        Right => [bypass(l), filter(1, r)],
        Mid | Side => {
            let sign = if place == Mid { 1. } else { -1. };
            let wet = filter(0, (l + r * sign) * 0.5);
            let dry = bypass((l - r * sign) * 0.5);
            [wet + dry, (wet - dry) * sign]
        }
    }
}
#[derive(Default)]
struct Bank {
    bands: [Cascade; EQ_MAX_BANDS],
}
impl Bank {
    fn design(p: &EqProcessParams, sr: f32) -> Self {
        let solo = p.solo();
        Self {
            bands: std::array::from_fn(|i| {
                let mut b = p.bands[i];
                if let Some(index) = solo {
                    b.used = i == index;
                    b.shape = EqShape::BandPass
                }
                Cascade::design(b, sr, p.scale)
            }),
        }
    }
    fn transfer(&self, p: &EqProcessParams, z: Z, mut x: [Z; 2]) -> [Z; 2] {
        for (band, b) in self.bands.iter().zip(&p.bands) {
            if band.len == 0 {
                continue;
            }
            let h = band.response(z);
            let h = if p.phase_mode == EqPhaseMode::LinearPhase {
                Z::from(h.norm())
            } else {
                h
            };
            x = route(x, b.placement, b.solo, |_, v| v * h)
        }
        x
    }
}
pub fn evaluate_eq_response_db(
    p: &EqProcessParams,
    sample_rate: f32,
    freq_hz: f32,
    channel_mode: EqPlacement,
) -> f32 {
    EqResponse::new(p, sample_rate, channel_mode).db(freq_hz)
}

// The linear filter is truncated in time. Evaluate that windowed response,
// including the loss of resolution for very narrow bands near DC.
pub struct EqResponse {
    params: EqProcessParams,
    sr: f32,
    bank: Bank,
    axis: [f64; 2],
    symmetric: Option<Vec<f64>>,
}
impl EqResponse {
    /// UI only. Construct once per curve, outside the drawing loop.
    pub fn new(p: &EqProcessParams, sr: f32, channel: EqPlacement) -> Self {
        use EqPlacement::*;
        let axis = match channel {
            Left => [1., 0.],
            Right => [0., 1.],
            Side => [1., -1.],
            _ => [1., 1.],
        };
        let mut curve = Self {
            params: *p,
            sr,
            bank: Bank::design(p, sr),
            axis,
            symmetric: None,
        };
        if p.phase_mode == EqPhaseMode::LinearPhase {
            let mut taps = vec![C::default(); N];
            for i in 0..=N / 2 {
                let value = C::from(curve.projected(-2. * PI * i as f64 / N as f64).re as f32);
                taps[i] = value;
                taps[(N - i) % N] = value;
            }
            let mut inverse = Transform::new(FftPlanner::new().plan_fft_inverse(N));
            window_kernel(&mut inverse, &mut taps);
            curve.symmetric = Some(
                (0..=HOP)
                    .map(|k| {
                        if k == 0 {
                            taps[HOP].re as f64
                        } else {
                            (taps[HOP - k].re + taps[HOP + k].re) as f64
                        }
                    })
                    .collect(),
            );
        }
        curve
    }
    fn projected(&self, angle: f64) -> Z {
        let [l, r] = self.axis;
        let [a, b] =
            self.bank
                .transfer(&self.params, Z::from_polar(1., angle), [l.into(), r.into()]);
        (a * l + b * r) / (l * l + r * r)
    }
    pub fn db(&self, hz: f32) -> f32 {
        let angle = -2. * PI * hz as f64 / self.sr as f64;
        let magnitude = if let Some(h) = &self.symmetric {
            // Cosine series for the symmetric FIR, using Clenshaw recurrence.
            let c = angle.cos();
            let (mut a, mut b) = (0., 0.);
            for tap in h[1..].iter().rev() {
                (a, b) = (tap + 2. * c * a - b, a)
            }
            (h[0] + c * a - b).abs()
        } else {
            self.projected(angle).norm()
        };
        (20. * magnitude.max(1e-8).log10()) as f32
    }
}

struct Transform {
    plan: Arc<dyn Fft<f32>>,
    scratch: Vec<C>,
}
impl Transform {
    fn new(plan: Arc<dyn Fft<f32>>) -> Self {
        Self {
            scratch: vec![C::default(); plan.get_inplace_scratch_len()],
            plan,
        }
    }
    fn run(&mut self, data: &mut [C]) {
        self.plan.process_with_scratch(data, &mut self.scratch)
    }
}

fn window_kernel(inverse: &mut Transform, k: &mut [C]) {
    inverse.run(k);
    k.rotate_right(HOP);
    k[2 * HOP + 1..].fill(C::default());
    for (i, tap) in k[..=2 * HOP].iter_mut().enumerate() {
        let window = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / HOP as f32).cos();
        *tap = C::from(sample(tap.re * window / N as f32));
    }
}

// Two inputs by two outputs allows interleaved L/R and M/S filters in arbitrary order.
struct Linear {
    forward: Transform,
    inverse: Transform,
    kernels: [[Vec<C>; 2]; 2],
    input: [Vec<C>; 2],
    work: Vec<C>,
    overlap: Vec<[f32; 2]>,
    pos: usize,
    previous: Option<EqProcessParams>,
}
impl Linear {
    fn new(planner: &mut FftPlanner<f32>) -> Self {
        let buffer = || vec![C::default(); N];
        Self {
            forward: Transform::new(planner.plan_fft_forward(N)),
            inverse: Transform::new(planner.plan_fft_inverse(N)),
            kernels: std::array::from_fn(|_| [buffer(), buffer()]),
            input: [buffer(), buffer()],
            work: buffer(),
            overlap: vec![[0.; 2]; N],
            pos: 0,
            previous: None,
        }
    }
    fn reset(&mut self) {
        self.overlap.fill([0.; 2]);
        self.pos = 0;
    }
    fn update(&mut self, p: &EqProcessParams, sr: f32) {
        if self
            .previous
            .is_some_and(|old| old.bands == p.bands && old.scale == p.scale)
        {
            return;
        }
        self.previous = Some(*p);
        let bank = Bank::design(p, sr);
        for i in 0..=N / 2 {
            let z = Z::from_polar(1., -2. * PI * i as f64 / N as f64);
            for (source, kernels) in self.kernels.iter_mut().enumerate() {
                let mut x = [Z::default(); 2];
                x[source] = 1.0.into();
                for (kernel, h) in kernels.iter_mut().zip(bank.transfer(p, z, x)) {
                    let value = C::from(sample(h.re as f32));
                    kernel[i] = value;
                    kernel[(N - i) % N] = value;
                }
            }
        }
        // One hop for buffering plus one for the symmetric FIR group delay.
        // 2049 taps + 1024 input samples fit without circular aliasing.
        for k in self.kernels.iter_mut().flatten() {
            window_kernel(&mut self.inverse, k);
            self.forward.run(k);
        }
    }
    fn tick(&mut self, x: [f32; 2], p: &EqProcessParams, sr: f32) -> [f32; 2] {
        let y = self.overlap[self.pos];
        for (data, v) in self.input.iter_mut().zip(x) {
            data[self.pos] = C::from(v)
        }
        self.pos += 1;
        if self.pos == HOP {
            self.pos = 0;
            self.update(p, sr);
            self.overlap.rotate_left(HOP);
            self.overlap[N - HOP..].fill([0.; 2]);
            for data in &mut self.input {
                data[HOP..].fill(C::default());
                self.forward.run(data)
            }
            for ch in 0..2 {
                for (i, v) in self.work.iter_mut().enumerate() {
                    *v = self.input[0][i] * self.kernels[0][ch][i]
                        + self.input[1][i] * self.kernels[1][ch][i]
                }
                self.inverse.run(&mut self.work);
                for (out, v) in self.overlap.iter_mut().zip(&self.work) {
                    out[ch] = sample(out[ch] + v.re / N as f32)
                }
            }
        }
        y
    }
}

pub struct EqTelemetry {
    pub reported_latency: AtomicU32,
    pub pre_bins: [AtomicU32; EQ_SPECTRUM_BINS],
    pub post_bins: [AtomicU32; EQ_SPECTRUM_BINS],
    pub sample_rate: AtomicU32,
}
impl EqTelemetry {
    pub(crate) fn clear(&self) {
        self.reported_latency.store(0, Relaxed);
        for bin in self.pre_bins.iter().chain(&self.post_bins) {
            bin.store((-120f32).to_bits(), Relaxed);
        }
    }
}
impl Default for EqTelemetry {
    fn default() -> Self {
        let bins = || std::array::from_fn(|_| AtomicU32::new((-120f32).to_bits()));
        Self {
            reported_latency: AtomicU32::new(0),
            pre_bins: bins(),
            post_bins: bins(),
            sample_rate: AtomicU32::new(44100f32.to_bits()),
        }
    }
}
pub(crate) struct Analyzer {
    spectrum: crate::spectrum::SpectrumPlan,
    fft: Transform,
    ring: Vec<[C; 2]>,
    window: Vec<f32>,
    work: Vec<C>,
    pos: usize,
}
impl Analyzer {
    pub(crate) fn for_rate(sr: f32) -> Self {
        Self::new(&mut FftPlanner::new(), sr)
    }
    pub(crate) fn set_sample_rate(&mut self, sr: f32) {
        self.spectrum = crate::spectrum::SpectrumPlan::new(ANALYSIS, sr);
    }
    pub(crate) fn reset(&mut self) {
        self.ring.fill(Default::default());
        self.pos = 0;
    }
    pub(crate) fn analyze(&mut self, input: [f32; 2], out: [f32; 2], t: &EqTelemetry) {
        self.tick([C::new(input[0], input[1]), C::new(out[0], out[1])], t);
    }
    fn new(planner: &mut FftPlanner<f32>, sr: f32) -> Self {
        Self {
            spectrum: crate::spectrum::SpectrumPlan::new(ANALYSIS, sr),
            fft: Transform::new(planner.plan_fft_forward(ANALYSIS)),
            ring: vec![[C::default(); 2]; ANALYSIS],
            window: (0..ANALYSIS)
                .map(|i| 0.5 - 0.5 * (2. * std::f32::consts::PI * i as f32 / ANALYSIS as f32).cos())
                .collect(),
            work: vec![C::default(); ANALYSIS],
            pos: 0,
        }
    }
    fn tick(&mut self, x: [C; 2], t: &EqTelemetry) {
        self.ring[self.pos] = x;
        self.pos = (self.pos + 1) % ANALYSIS;
        if !self.pos.is_multiple_of(HOP) {
            return;
        }
        for (ch, bins) in [&t.pre_bins, &t.post_bins].into_iter().enumerate() {
            for (i, v) in self.work.iter_mut().enumerate() {
                *v = self.ring[(self.pos + i) % ANALYSIS][ch] * self.window[i]
            }
            self.fft.run(&mut self.work);
            // L and R share a complex FFT. Combine both halves to preserve side energy.
            let powers = self.spectrum.powers(|k| {
                (self.work[k].norm_sqr() + self.work[(ANALYSIS - k) % ANALYSIS].norm_sqr()) * 0.25
            });
            self.spectrum.publish(&powers, bins, HOP, true);
        }
    }
}

type History = [[[f64; 2]; 8]; 2];
pub struct ParametricEqStereo {
    sr: f32,
    linear: Linear,
    analyzer: Analyzer,
    dry: Vec<[f32; 2]>,
    pos: usize,
    history: [History; EQ_MAX_BANDS],
    bank: Bank,
    smooth: EqProcessParams,
    started: bool,
    step: f32,
    control_step: f32,
    control: usize,
}
fn approach(value: &mut f32, target: f32, step: f32) {
    let next = *value + (target - *value) * step;
    *value = if next == *value || !next.is_normal() {
        target
    } else {
        next
    }
}
impl ParametricEqStereo {
    pub fn new(sr: f32) -> Self {
        let mut planner = FftPlanner::new();
        Self {
            sr,
            linear: Linear::new(&mut planner),
            analyzer: Analyzer::new(&mut planner, sr),
            dry: vec![[0.; 2]; LATENCY],
            pos: 0,
            history: Default::default(),
            bank: Default::default(),
            smooth: Default::default(),
            started: false,
            step: 1. - (-1. / (sr * 0.007)).exp(),
            control_step: 1. - (-16. / (sr * 0.007)).exp(),
            control: 0,
        }
    }
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = sr;
        self.analyzer.set_sample_rate(sr);
        self.step = 1. - (-1. / (sr * 0.007)).exp();
        self.control_step = 1. - (-16. / (sr * 0.007)).exp();
        self.reset();
    }
    pub fn reset(&mut self) {
        self.started = false;
        self.analyzer.reset();
        self.linear.reset();
        self.history = Default::default();
        self.pos = 0;
        self.dry.fill([0.; 2]);
        self.control = 0
    }
    pub fn latency_samples(&self) -> u32 {
        self.smooth.latency_samples()
    }
    fn update(&mut self, p: &EqProcessParams) {
        if self.started && self.smooth.bands == p.bands && self.smooth.scale == p.scale {
            return;
        }
        let solo_changed = self.smooth.solo() != p.solo();
        for (i, (b, target)) in self.smooth.bands.iter_mut().zip(p.bands).enumerate() {
            if !self.started
                || solo_changed
                || b.used != target.used
                || b.enabled != target.enabled
                || b.shape != target.shape
                || b.slope != target.slope
                || b.placement != target.placement
            {
                self.history[i] = Default::default();
                *b = target;
            } else {
                approach(&mut b.freq_hz, target.freq_hz, self.control_step);
                approach(&mut b.gain_db, target.gain_db, self.control_step);
                approach(&mut b.q, target.q, self.control_step);
                b.solo = target.solo;
            }
        }
        approach(&mut self.smooth.scale, p.scale, self.control_step);
        if p.phase_mode == EqPhaseMode::ZeroLatency {
            self.bank = Bank::design(&self.smooth, self.sr)
        }
    }
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        p: &EqProcessParams,
        meters: &EqTelemetry,
    ) {
        self.process_optional(left, right, p, Some(meters))
    }
    pub(crate) fn process_optional(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        p: &EqProcessParams,
        meters: Option<&EqTelemetry>,
    ) {
        if let Some(m) = meters {
            m.sample_rate.store(self.sr.to_bits(), Relaxed);
        }
        if self.smooth.phase_mode != p.phase_mode {
            self.reset()
        }
        for (l, r) in left.iter_mut().zip(right) {
            if !self.started {
                self.smooth = *p
            }
            if self.control == 0 {
                self.update(p)
            }
            self.control = (self.control + 1) % 16;
            self.started = true;
            approach(&mut self.smooth.mix, p.mix, self.step);
            approach(&mut self.smooth.out_gain_db, p.out_gain_db, self.step);
            let input = [sample(*l), sample(*r)];
            let (dry, wet) = if p.phase_mode == EqPhaseMode::LinearPhase {
                let dry = self.dry[self.pos];
                self.dry[self.pos] = input;
                self.pos = (self.pos + 1) % LATENCY;
                (dry, self.linear.tick(input, &self.smooth, self.sr))
            } else {
                let mut y = input.map(f64::from);
                for ((c, b), h) in self
                    .bank
                    .bands
                    .iter()
                    .zip(&self.smooth.bands)
                    .zip(&mut self.history)
                {
                    if c.len > 0 {
                        y = route(y, b.placement, b.solo, |ch, v| c.tick(&mut h[ch], v))
                    }
                }
                (input, y.map(|v| sample(v as f32)))
            };
            let mix = if p.enabled {
                self.smooth.mix.clamp(0., 1.)
            } else {
                0.
            };
            let trim = 10f32.powf(self.smooth.out_gain_db / 20.);
            let blend = |a, b| {
                if mix == 0. {
                    a
                } else {
                    sample(a * (1. - mix) + b * trim * mix)
                }
            };
            *l = blend(dry[0], wet[0]);
            *r = blend(dry[1], wet[1]);
            if let Some(meters) = meters {
                self.analyzer
                    .tick([C::new(input[0], input[1]), C::new(*l, *r)], meters)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EqPlacement::*;
    use EqShape::*;
    fn params(shape: EqShape) -> EqProcessParams {
        let mut p = EqProcessParams::default();
        p.bands[0] = EqBandParams {
            used: true,
            shape,
            gain_db: 12.,
            ..Default::default()
        };
        p
    }
    fn db(p: &EqProcessParams, f: f32) -> f32 {
        evaluate_eq_response_db(p, 48000., f, Left)
    }
    #[test]
    fn cut_corner_magnitude_tracks_q() {
        use EqSlope::*;
        for shape in [LowCut, HighCut] {
            for slope in [Db12, Db24, Db48, Db96] {
                for q in [0.707, 10., 30.] {
                    let band = EqBandParams {
                        shape,
                        slope,
                        q,
                        used: true,
                        freq_hz: 1000.,
                        ..Default::default()
                    };
                    let h = Cascade::design(band, 48000., 1.)
                        .response(Z::from_polar(1., -2. * PI / 48.));
                    assert!(
                        (h.norm() - q as f64).abs() < 1e-8,
                        "{shape:?} {slope:?} {q}"
                    );
                }
            }
        }
    }
    #[test]
    fn responses() {
        for scale in [-1., 0., 1., 2.] {
            let mut p = params(Bell);
            p.scale = scale;
            assert!((db(&p, 1000.) - 12. * scale).abs() < 0.001);
        }
        assert!((db(&params(LowShelf), 10.) - 12.).abs() < 0.01);
        assert!((db(&params(HighShelf), 21000.) - 12.).abs() < 0.01);
        assert!(db(&params(Notch), 1000.) < -100.);
        for f in [20., 1000., 20000.] {
            assert!(db(&params(AllPass), f).abs() < 0.001)
        }
        use EqSlope::*;
        for slope in [Db6, Db12, Db18, Db24, Db36, Db48, Db72, Db96] {
            for shape in [LowCut, HighCut] {
                let mut p = params(shape);
                p.bands[0].slope = slope;
                assert!((db(&p, 1000.) + 3.01).abs() < 0.01);
                assert!(
                    db(&p, if shape == LowCut { 500. } else { 2000. })
                        < -5.9 * slope.order() as f32
                )
            }
        }
    }
    #[test]
    fn isolation_and_solo() {
        for (on, off) in [(Left, Right), (Right, Left), (Mid, Side), (Side, Mid)] {
            let mut p = params(Bell);
            p.bands[0].placement = on;
            let response = |p: &EqProcessParams, f, ch| evaluate_eq_response_db(p, 48000., f, ch);
            assert!((response(&p, 1000., on) - 12.).abs() < 0.001);
            assert!(response(&p, 1000., off).abs() < 0.001);
            p.bands[0].solo = true;
            assert!(response(&p, 1000., off) < -100.);
            assert!(response(&p, 1000., on).abs() < 0.001);
            assert!(response(&p, 20., on) < -25.);
        }
    }
    #[test]
    fn windowed_curve_matches_processed_impulse() {
        let mut p = params(Bell);
        p.phase_mode = EqPhaseMode::LinearPhase;
        p.bands[0].freq_hz = 60.;
        p.bands[0].q = 12.;
        let mut left = vec![0.; 4096];
        let mut right = left.clone();
        left[0] = 1.;
        ParametricEqStereo::new(48000.).process(&mut left, &mut right, &p, &Default::default());
        let curve = EqResponse::new(&p, 48000., Left);
        for hz in [30., 60., 90., 1000.] {
            let actual: Z = left
                .iter()
                .enumerate()
                .map(|(i, &y)| Z::from_polar(y as f64, -2. * PI * i as f64 * hz as f64 / 48000.))
                .sum();
            assert!((20. * actual.norm().log10() - curve.db(hz) as f64).abs() < 0.001)
        }
    }
    #[test]
    fn analyzer_preserves_side_energy() {
        let telemetry = EqTelemetry::default();
        let mut l: Vec<_> = (0..ANALYSIS)
            .map(|i| (2. * std::f32::consts::PI * i as f32 * 42. / ANALYSIS as f32).sin())
            .collect();
        let mut r: Vec<_> = l.iter().map(|&x| -x).collect();
        ParametricEqStereo::new(48000.).process(&mut l, &mut r, &Default::default(), &telemetry);
        for bins in [&telemetry.pre_bins, &telemetry.post_bins] {
            assert!(bins.iter().any(|b| f32::from_bits(b.load(Relaxed)) > -4.))
        }
    }
    #[test]
    fn aligned_parallel_impulse() {
        for mix in [0., 0.5, 1.] {
            let mut dsp = ParametricEqStereo::new(48000.);
            let p = EqProcessParams {
                phase_mode: EqPhaseMode::LinearPhase,
                mix,
                ..Default::default()
            };
            let mut l = vec![0.; 8192];
            l[0] = 1.;
            let mut r = l.clone();
            dsp.process(&mut l, &mut r, &p, &Default::default());
            assert_eq!(dsp.latency_samples(), 2048);
            for (i, &v) in l.iter().enumerate() {
                assert!((v - if i == 2048 { 1. } else { 0. }).abs() < 1e-6)
            }
        }
    }
    #[test]
    fn dry_and_stability() {
        for sr in [44100., 48000., 96000.] {
            let mut dsp = ParametricEqStereo::new(sr);
            let mut p = params(Bell);
            p.mix = 0.;
            let mut l = [0.123; 512];
            let mut r = l;
            dsp.process(&mut l, &mut r, &p, &Default::default());
            assert_eq!(l, [0.123; 512]);
            p.mix = 1.;
            for mode in [EqPhaseMode::ZeroLatency, EqPhaseMode::LinearPhase] {
                p.phase_mode = mode;
                for shape in [
                    Bell, LowShelf, HighShelf, LowCut, HighCut, Notch, BandPass, TiltShelf, AllPass,
                ] {
                    p.bands[0].shape = shape;
                    p.bands[0].freq_hz = 22000.;
                    p.bands[0].q = 30.;
                    l[..3].copy_from_slice(&[f32::NAN, f32::INFINITY, 1e-40]);
                    dsp.process(&mut l, &mut r, &p, &Default::default());
                    assert!(l.iter().chain(&r).all(|x| *x == 0. || x.is_normal()));
                }
            }
        }
    }
}
