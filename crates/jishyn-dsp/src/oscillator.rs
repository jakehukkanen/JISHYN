use std::f32::consts::FRAC_PI_2;

use crate::adaa::TanhAdaa2;
use crate::waveshaper::{
    DistortionMode, distortion_drive_db, distortion_drive_gain, shape_sample, shape_soft_clip,
    tube_saturate,
};
use crate::wavetable::Wavetable;

pub const MAX_UNISON: usize = 8;

/// Fast, lock-free `xorshift32` PRNG returning values in `[0.0, 1.0)`.
#[inline]
pub fn xorshift32_next(state: &mut u32) -> f32 {
    let mut x = if *state == 0 { 0x9E37_79B9 } else { *state };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpMode {
    None = 0,
    BendMinus = 1,
    BendPlus = 2,
    Spectrum = 3,
    Fm1 = 4,
    Fm2 = 5,
    Fm3 = 6,
    Fm4 = 7,
    Rm1 = 8,
    Rm2 = 9,
    Rm3 = 10,
    Rm4 = 11,
    SoftClip = 12,
    HardClip = 13,
    Tube = 14,
    Diode = 15,
    LinearFold = 16,
    SineFold = 17,
    Bitcrush = 18,
    FmNoise = 19,
    RmNoise = 20,
}

impl WarpMode {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::BendMinus,
            2 => Self::BendPlus,
            3 => Self::Spectrum,
            4 => Self::Fm1,
            5 => Self::Fm2,
            6 => Self::Fm3,
            7 => Self::Fm4,
            8 => Self::Rm1,
            9 => Self::Rm2,
            10 => Self::Rm3,
            11 => Self::Rm4,
            12 => Self::SoftClip,
            13 => Self::HardClip,
            14 => Self::Tube,
            15 => Self::Diode,
            16 => Self::LinearFold,
            17 => Self::SineFold,
            18 => Self::Bitcrush,
            19 => Self::FmNoise,
            20 => Self::RmNoise,
            _ => Self::None,
        }
    }

    #[inline]
    pub const fn mod_source_osc_index(self) -> Option<usize> {
        match self {
            Self::Fm1 | Self::Rm1 => Some(0),
            Self::Fm2 | Self::Rm2 => Some(1),
            Self::Fm3 | Self::Rm3 => Some(2),
            Self::Fm4 | Self::Rm4 => Some(3),
            Self::None
            | Self::BendMinus
            | Self::BendPlus
            | Self::Spectrum
            | Self::SoftClip
            | Self::HardClip
            | Self::Tube
            | Self::Diode
            | Self::LinearFold
            | Self::SineFold
            | Self::FmNoise
            | Self::RmNoise
            | Self::Bitcrush => None,
        }
    }

    #[inline]
    pub const fn is_fm(self) -> bool {
        matches!(
            self,
            Self::Fm1 | Self::Fm2 | Self::Fm3 | Self::Fm4 | Self::FmNoise
        )
    }

    #[inline]
    pub const fn is_rm(self) -> bool {
        matches!(
            self,
            Self::Rm1 | Self::Rm2 | Self::Rm3 | Self::Rm4 | Self::RmNoise
        )
    }

    #[inline]
    pub const fn uses_noise(self) -> bool {
        matches!(self, Self::FmNoise | Self::RmNoise)
    }

    #[inline]
    pub const fn is_shape(self) -> bool {
        matches!(
            self,
            Self::SoftClip
                | Self::HardClip
                | Self::Tube
                | Self::Diode
                | Self::LinearFold
                | Self::SineFold
                | Self::Bitcrush
        )
    }

    /// Returns the exact pre-gain in dB (`0.0..=36.0 dB`) for gain-based oscillator waveshaper
    /// warp modes, or `None` for `Bitcrush` and all non-shape warp modes.
    #[inline]
    pub fn drive_gain_db(self, amount: f32) -> Option<f32> {
        match self {
            Self::SoftClip
            | Self::HardClip
            | Self::Tube
            | Self::Diode
            | Self::LinearFold
            | Self::SineFold => Some(distortion_drive_db(amount)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineMode {
    Vintage2007 = 0,
    Hq = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OscPitchMode {
    #[default]
    Semitones = 0,
    Ratio = 1,
}

/// Unison detune distribution curve or pitch-locked musical/harmonic chord stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnisonStack {
    #[default]
    Linear = 0,
    Exp = 1,
    Center = 2,
    Super = 3,
    Octave = 4,
    SubOct = 5,
    Power = 6,
    Major = 7,
    Minor = 8,
    Maj7 = 9,
    Min7 = 10,
    Harmonic = 11,
    OddHarm = 12,
}

impl UnisonStack {
    /// Returns `(stack_semitones, curve_norm_pos)` for voice `u` at symmetric `norm_pos` in `[-1.0, 1.0]`.
    #[inline]
    pub fn voice_pitch_offset(self, u: usize, norm_pos: f32) -> (f32, f32) {
        let idx = u.min(MAX_UNISON - 1);
        match self {
            Self::Linear => (0.0, norm_pos),
            Self::Exp => (0.0, norm_pos.signum() * norm_pos.abs().powf(1.8)),
            Self::Center => (0.0, norm_pos.signum() * norm_pos.abs().sqrt()),
            Self::Super => {
                // Classic supersaw non-uniform spacing: tight core + emphasized outer pairs.
                let a = norm_pos.abs().clamp(0.0, 1.0);
                let shaped = if a <= (1.0 / 3.0) {
                    (a * 3.0) * 0.18
                } else if a <= (2.0 / 3.0) {
                    0.18 + ((a - 1.0 / 3.0) * 3.0) * 0.40
                } else {
                    0.58 + ((a - 2.0 / 3.0) * 3.0) * 0.42
                };
                (0.0, norm_pos.signum() * shaped)
            }
            Self::Octave => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 12.0, -12.0, 24.0, -24.0, 12.0, -12.0, 0.0];
                (SEMI[idx], norm_pos)
            }
            Self::SubOct => {
                const SEMI: [f32; MAX_UNISON] = [0.0, -12.0, -12.0, -24.0, 12.0, -12.0, -24.0, 0.0];
                (SEMI[idx], norm_pos)
            }
            Self::Power => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 7.0, 12.0, -12.0, 19.0, 7.0, 24.0, -5.0];
                (SEMI[idx], norm_pos)
            }
            Self::Major => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 4.0, 7.0, 12.0, 16.0, 19.0, -12.0, 24.0];
                (SEMI[idx], norm_pos)
            }
            Self::Minor => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 3.0, 7.0, 12.0, 15.0, 19.0, -12.0, 24.0];
                (SEMI[idx], norm_pos)
            }
            Self::Maj7 => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 4.0, 7.0, 11.0, 12.0, 16.0, 19.0, 23.0];
                (SEMI[idx], norm_pos)
            }
            Self::Min7 => {
                const SEMI: [f32; MAX_UNISON] = [0.0, 3.0, 7.0, 10.0, 12.0, 15.0, 19.0, 22.0];
                (SEMI[idx], norm_pos)
            }
            Self::Harmonic => {
                // 1x..8x harmonic series: 12 * log2(u + 1)
                const SEMI: [f32; MAX_UNISON] = [
                    0.0, 12.0, 19.01955, 24.0, 27.86314, 31.01955, 33.68826, 36.0,
                ];
                (SEMI[idx], norm_pos)
            }
            Self::OddHarm => {
                // Odd harmonics 1x, 3x, 5x, ..., 15x: 12 * log2(2*u + 1)
                const SEMI: [f32; MAX_UNISON] = [
                    0.0, 19.01955, 27.86314, 33.68826, 38.039_1, 41.51318, 44.40528, 46.88269,
                ];
                (SEMI[idx], norm_pos)
            }
        }
    }
}

/// Detune spread range scaling for unison voices (`Fine = ±1.0 st`, `Wide = ±24.0 st`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnisonRange {
    #[default]
    Fine = 0,
    Wide = 1,
}

impl UnisonRange {
    #[inline]
    pub const fn max_semitones(self) -> f32 {
        match self {
            Self::Fine => 1.0,
            Self::Wide => 24.0,
        }
    }
}

/// Maps normalized `[0.0, 1.0]` to symmetrically skewed `[-1000.0, +1000.0] Hz` (bias near `0.1–20 Hz`).
#[inline]
pub fn osc_hz_offset_from_norm(norm: f32) -> f32 {
    let d = (norm.clamp(0.0, 1.0) - 0.5) * 2.0;
    d.signum() * d.abs().powf(4.0) * 1000.0
}

/// Maps `[-1000.0, +1000.0] Hz` back into normalized `[0.0, 1.0]`.
#[inline]
pub fn osc_hz_offset_to_norm(hz: f32) -> f32 {
    let s = (hz / 1000.0).clamp(-1.0, 1.0);
    0.5 + 0.5 * s.signum() * s.abs().powf(0.25)
}

/// Per-oscillator control-rate / sample-rate parameters.
#[derive(Debug, Clone, Copy)]
pub struct OscParams {
    pub enabled: bool,
    pub wt_pos: f32,
    pub pitch_mode: OscPitchMode,
    pub pitch_semitones: f32,
    pub coarse_semitones: f32,
    pub ratio: f32,
    pub hz_offset: f32,
    /// Normalized phase offset `[0.0, 1.0)` corresponding to `0°..360°`.
    pub phase_offset: f32,
    pub retrig: bool,
    pub warp1_mode: WarpMode,
    pub warp1_amount: f32,
    pub warp2_mode: WarpMode,
    pub warp2_amount: f32,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub unison_stack: UnisonStack,
    pub unison_range: UnisonRange,
    pub unison_blend: f32,
    pub unison_wt_spread: f32,
    pub unison_warp_spread: f32,
    pub unison_rand: bool,
    pub pan: f32,
    pub level: f32,
    pub keytrack: bool,
}

impl Default for OscParams {
    fn default() -> Self {
        Self {
            enabled: true,
            wt_pos: 0.0,
            pitch_mode: OscPitchMode::Semitones,
            pitch_semitones: 0.0,
            coarse_semitones: 0.0,
            ratio: 1.0,
            hz_offset: 0.0,
            phase_offset: 0.0,
            retrig: true,
            warp1_mode: WarpMode::None,
            warp1_amount: 0.0,
            warp2_mode: WarpMode::None,
            warp2_amount: 0.0,
            unison: 1,
            detune: 0.2,
            spread: 0.5,
            unison_stack: UnisonStack::Linear,
            unison_range: UnisonRange::Fine,
            unison_blend: 0.75,
            unison_wt_spread: 0.0,
            unison_warp_spread: 0.0,
            unison_rand: false,
            pan: 0.0,
            level: 0.0,
            keytrack: true,
        }
    }
}

/// Stateless per-sample oscillator waveshaper evaluation (used by `EngineMode::Vintage2007` and
/// `WavetableScope` preview). Includes a smooth `0%..5%` dry-to-wet ramp so non-identity curves
/// stay click-free when swept across `0%`.
#[inline]
pub fn evaluate_osc_shape(mode: WarpMode, x: f32, amount: f32) -> f32 {
    let d = amount.clamp(0.0, 1.0);
    if d <= 1e-5 || !mode.is_shape() {
        return x;
    }
    let wet = match mode {
        WarpMode::SoftClip => shape_soft_clip(x, d),
        WarpMode::HardClip => shape_sample(DistortionMode::HardClip, x, d, 0.0),
        WarpMode::Tube => tube_saturate(x, d),
        WarpMode::Diode => shape_sample(DistortionMode::DiodeA, x, d, 0.0),
        WarpMode::LinearFold => shape_sample(DistortionMode::LinearFold, x, d, 0.0),
        WarpMode::SineFold => shape_sample(DistortionMode::SineFold, x, d, 0.0),
        WarpMode::Bitcrush => {
            let levels = 2.0_f32.powf(11.0 - d * 8.5);
            (x.clamp(-1.5, 1.5) * levels).round() / levels
        }
        _ => x,
    };
    let fade = (d * 20.0).min(1.0);
    let y = x + (wet - x) * fade;
    if y.is_finite() { y } else { 0.0 }
}

const ADAA1_TOL: f64 = 1.0e-5;

/// Pre-allocated per-warp-slot waveshaper state across all unison voices (zero heap allocations).
#[derive(Debug, Clone, Copy)]
pub struct OscShapeSlotState {
    adaa_tanh: [TanhAdaa2; MAX_UNISON],
    prev_u: [f64; MAX_UNISON],
    prev_ad1: [f64; MAX_UNISON],
    primed: [bool; MAX_UNISON],
    crush_phase: [f32; MAX_UNISON],
    crush_hold: [f32; MAX_UNISON],
    last_mode: WarpMode,
}

impl Default for OscShapeSlotState {
    fn default() -> Self {
        Self::new()
    }
}

impl OscShapeSlotState {
    pub fn new() -> Self {
        Self {
            adaa_tanh: [TanhAdaa2::default(); MAX_UNISON],
            prev_u: [0.0; MAX_UNISON],
            prev_ad1: [0.0; MAX_UNISON],
            primed: [false; MAX_UNISON],
            crush_phase: [1.0; MAX_UNISON],
            crush_hold: [0.0; MAX_UNISON],
            last_mode: WarpMode::None,
        }
    }

    pub fn reset(&mut self) {
        for a in &mut self.adaa_tanh {
            a.reset();
        }
        self.prev_u = [0.0; MAX_UNISON];
        self.prev_ad1 = [0.0; MAX_UNISON];
        self.primed = [false; MAX_UNISON];
        self.crush_phase = [1.0; MAX_UNISON];
        self.crush_hold = [0.0; MAX_UNISON];
        self.last_mode = WarpMode::None;
    }

    #[inline]
    pub fn reset_unison(&mut self, u: usize) {
        if u < MAX_UNISON {
            self.adaa_tanh[u].reset();
            self.prev_u[u] = 0.0;
            self.prev_ad1[u] = 0.0;
            self.primed[u] = false;
            self.crush_phase[u] = 1.0;
            self.crush_hold[u] = 0.0;
        }
    }

    #[inline]
    fn eval_adaa1(
        &mut self,
        u: usize,
        u_val: f64,
        f: impl Fn(f64) -> f64,
        f1: impl Fn(f64) -> f64,
    ) -> f32 {
        let ad1 = f1(u_val);
        let wet = if !self.primed[u] {
            self.primed[u] = true;
            f(u_val)
        } else {
            let diff = u_val - self.prev_u[u];
            if diff.abs() < ADAA1_TOL {
                f(0.5 * (u_val + self.prev_u[u]))
            } else {
                (ad1 - self.prev_ad1[u]) / diff
            }
        };
        self.prev_u[u] = u_val;
        self.prev_ad1[u] = ad1;
        wet as f32
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        u: usize,
        mode: WarpMode,
        x: f32,
        amount: f32,
        engine_mode: EngineMode,
        sample_rate: f32,
    ) -> f32 {
        if mode != self.last_mode {
            self.reset();
            self.last_mode = mode;
        }
        if !mode.is_shape() {
            return x;
        }
        let d = amount.clamp(0.0, 1.0);
        if d <= 1e-5 {
            self.reset_unison(u);
            return x;
        }
        if engine_mode == EngineMode::Vintage2007 && mode != WarpMode::Bitcrush {
            self.reset_unison(u);
            return evaluate_osc_shape(mode, x, d);
        }

        let g = distortion_drive_gain(d) as f64;
        let wet = match mode {
            WarpMode::SoftClip => self.adaa_tanh[u].process(x as f64 * g) as f32,
            WarpMode::Tube => {
                let tb = (d * 0.08) as f64;
                (self.adaa_tanh[u].process(x as f64 * g + tb) - tb.tanh()) as f32
            }
            WarpMode::HardClip => self.eval_adaa1(
                u,
                x as f64 * g,
                |v| v.clamp(-1.0, 1.0),
                |v| {
                    if v.abs() <= 1.0 {
                        0.5 * v * v
                    } else {
                        v.abs() - 0.5
                    }
                },
            ),
            WarpMode::Diode => self.eval_adaa1(
                u,
                x as f64 * g,
                |v| {
                    if v >= 0.0 {
                        (0.72 * v) / (0.32 + v)
                    } else {
                        (0.88 * v) / (0.42 - v)
                    }
                },
                |v| {
                    if v >= 0.0 {
                        0.72 * (v - 0.32 * (v / 0.32).ln_1p())
                    } else {
                        0.88 * (-v - 0.42 * (-v / 0.42).ln_1p())
                    }
                },
            ),
            WarpMode::LinearFold => self.eval_adaa1(
                u,
                x as f64 * g,
                |v| {
                    let r = (v + 1.0).rem_euclid(4.0);
                    if r <= 2.0 { r - 1.0 } else { 3.0 - r }
                },
                |v| {
                    let r = (v + 1.0).rem_euclid(4.0);
                    if r <= 2.0 {
                        0.5 * r * r - r
                    } else {
                        let t = r - 2.0;
                        t - 0.5 * t * t
                    }
                },
            ),
            WarpMode::SineFold => {
                let gf = g * FRAC_PI_2 as f64;
                self.eval_adaa1(u, x as f64 * gf, f64::sin, |v| -v.cos())
            }
            WarpMode::Bitcrush => {
                let sr = sample_rate.max(1000.0);
                let step = ((48_000.0 / sr) / (1.0 + d * d * 31.0)).min(1.0);
                let levels = 2.0_f32.powf(11.0 - d * 8.5);
                self.crush_phase[u] += step;
                if self.crush_phase[u] >= 1.0 {
                    self.crush_phase[u] = self.crush_phase[u].fract();
                    self.crush_hold[u] = (x.clamp(-1.5, 1.5) * levels).round() / levels;
                }
                self.crush_hold[u]
            }
            _ => x,
        };

        let fade = (d * 20.0).min(1.0);
        let y = x + (wet - x) * fade;
        if y.is_finite() { y } else { 0.0 }
    }
}

/// Pre-allocated per-voice, per-oscillator state (zero heap allocations).
#[derive(Debug, Clone)]
pub struct OscillatorState {
    pub phases: [f32; MAX_UNISON],
    /// 1-pole low-pass dampener state per warp slot for backward/self cross-modulation feedback.
    pub fb_lp_state: [f32; 2],
    /// Simple 1-pole DC blocker state for feedback stability.
    pub fb_dc_x1: f32,
    pub fb_dc_y1: f32,
    /// Per-slot waveshaper state (`WARP1`, `WARP2`) across all unison voices.
    pub shape_state: [OscShapeSlotState; 2],
}

impl Default for OscillatorState {
    fn default() -> Self {
        Self::new()
    }
}

impl OscillatorState {
    pub fn new() -> Self {
        Self {
            phases: [0.0; MAX_UNISON],
            fb_lp_state: [0.0; 2],
            fb_dc_x1: 0.0,
            fb_dc_y1: 0.0,
            shape_state: [OscShapeSlotState::new(); 2],
        }
    }

    pub fn reset(&mut self) {
        self.phases = [0.0; MAX_UNISON];
        self.fb_lp_state = [0.0; 2];
        self.fb_dc_x1 = 0.0;
        self.fb_dc_y1 = 0.0;
        self.reset_shape_state();
    }

    #[inline]
    pub fn reset_shape_state(&mut self) {
        self.shape_state[0].reset();
        self.shape_state[1].reset();
    }

    /// Handles oscillator phase initialization on NoteOn.
    /// - When `retrig` is `true` and `uni_rand` is `false`: resets `phases[0]` to `0.0` (and small
    ///   deterministic spread offsets for unison voices `1..MAX_UNISON`) and clears feedback state.
    /// - When `retrig` is `true` and `uni_rand` is `true`: keeps `phases[0]` locked at `0.0` for
    ///   consistent attack transients while scattering `phases[1..MAX_UNISON]` uniformly in `[0.0, 1.0)`.
    /// - When `retrig` is `false`: keeps phases free-running and offsets each unison voice using
    ///   `xorshift32` in `[0.0, 1.0)` so chords/unison voices have natural phase randomization.
    pub fn on_note_on(&mut self, retrig: bool, uni_rand: bool, rng_state: &mut u32) {
        self.reset_shape_state();
        if retrig {
            self.fb_lp_state = [0.0; 2];
            self.fb_dc_x1 = 0.0;
            self.fb_dc_y1 = 0.0;
            self.phases[0] = 0.0;
            if uni_rand {
                for phase in self.phases.iter_mut().skip(1) {
                    *phase = xorshift32_next(rng_state);
                }
            } else {
                for (i, phase) in self.phases.iter_mut().enumerate().skip(1) {
                    // Deterministic symmetric unison phase spread around 0.0
                    let spread_offset = (i as f32 / MAX_UNISON as f32) * 0.12;
                    *phase = spread_offset.fract();
                }
            }
        } else {
            for phase in &mut self.phases {
                let rand_offset = xorshift32_next(rng_state);
                *phase = (*phase + rand_offset).fract();
            }
        }
    }

    /// Processes one sample for this oscillator.
    ///
    /// Returns `(raw_mono, out_left, out_right)` where `raw_mono` is the pre-`Level`, pre-`Pan`
    /// output used as the cross-modulation tap for other oscillators.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample(
        &mut self,
        osc_idx: usize,
        params: &OscParams,
        wavetable: &Wavetable,
        base_note_hz: f32,
        sample_rate: f32,
        engine_mode: EngineMode,
        mod_signals: [f32; 2],
        is_feedback_mod: [bool; 2],
    ) -> (f32, f32, f32) {
        let _ = osc_idx;
        let sr = sample_rate.max(1000.0);

        let osc_hz = match params.pitch_mode {
            OscPitchMode::Semitones => {
                // Combined pitch (-48..=+48) + coarse (-64..=+64) + modulation.
                // Explicitly allows exceeding Nyquist internally so high-pitched FM/PM aliases back.
                let semitone_offset =
                    (params.pitch_semitones + params.coarse_semitones).clamp(-160.0, 160.0);
                base_note_hz * (2.0_f32).powf(semitone_offset / 12.0)
            }
            OscPitchMode::Ratio => {
                (base_note_hz * params.ratio.max(0.0) + params.hz_offset).max(0.0)
            }
        };
        let raw_base_inc = osc_hz / sr;
        let base_inc = if raw_base_inc.is_finite() {
            raw_base_inc.clamp(0.0, 64.0)
        } else {
            0.0
        };

        // Condition modulation signals per warp slot (apply 1-pole feedback filter for B >= A)
        let slot_modes = [params.warp1_mode, params.warp2_mode];
        if slot_modes[0].mod_source_osc_index().is_none()
            && slot_modes[1].mod_source_osc_index().is_none()
        {
            self.fb_dc_x1 = 0.0;
            self.fb_dc_y1 = 0.0;
        }
        let mut conditioned_mods = [0.0_f32; 2];
        for s in 0..2 {
            if slot_modes[s].uses_noise() {
                conditioned_mods[s] = mod_signals[s];
                self.fb_lp_state[s] = 0.;
            } else if slot_modes[s].mod_source_osc_index().is_none() {
                self.fb_lp_state[s] = 0.0;
            } else if is_feedback_mod[s] {
                self.fb_lp_state[s] += 0.5 * (mod_signals[s] - self.fb_lp_state[s]);
                if !self.fb_lp_state[s].is_finite() {
                    self.fb_lp_state[s] = 0.0;
                }
                conditioned_mods[s] = self.fb_lp_state[s].clamp(-2.0, 2.0);
            } else {
                self.fb_lp_state[s] = 0.0;
                conditioned_mods[s] = mod_signals[s];
            }
        }

        let phase_offset = params.phase_offset.rem_euclid(1.0).fract();

        let unison_count = params.unison.clamp(1, MAX_UNISON);
        let max_detune_semi = params.detune.clamp(0.0, 1.0) * params.unison_range.max_semitones();
        let uni_wt_spread = params.unison_wt_spread.clamp(0.0, 1.0);
        let uni_warp_spread = params.unison_warp_spread.clamp(0.0, 1.0);
        let spread = params.spread.clamp(0.0, 1.0);

        for (s, mode) in [params.warp1_mode, params.warp2_mode]
            .into_iter()
            .enumerate()
        {
            if !mode.is_shape() && self.shape_state[s].last_mode != WarpMode::None {
                self.shape_state[s].reset();
            }
        }

        // Precompute per-voice blend weights and energy-preserving RMS normalization.
        let mut voice_weights = [1.0_f32; MAX_UNISON];
        let uni_norm = if unison_count == 1 {
            1.0_f32
        } else {
            let uni_blend = params.unison_blend.clamp(0.0, 1.0);
            let w_center = 1.0 - (uni_blend - 0.5).max(0.0) * 1.4;
            let w_side = (uni_blend * 2.0).min(1.0);
            let min_dist = if unison_count.is_multiple_of(2) {
                1.0 / (unison_count - 1) as f32
            } else {
                0.0
            };
            let mut sum_sq = 0.0_f32;
            for (u, weight) in voice_weights[..unison_count].iter_mut().enumerate() {
                let norm_pos = (u as f32 / (unison_count - 1) as f32) * 2.0 - 1.0;
                let center_dist = norm_pos.abs();
                let rel_dist = if unison_count == 2 {
                    0.0
                } else {
                    ((center_dist - min_dist) / (1.0 - min_dist)).clamp(0.0, 1.0)
                };
                let w = w_center + (w_side - w_center) * rel_dist;
                *weight = w;
                sum_sq += w * w;
            }
            1.0 / sum_sq.sqrt().max(1e-6)
        };

        let mut mono_sum = 0.0_f32;
        let mut left_sum = 0.0_f32;
        let mut right_sum = 0.0_f32;

        for (u, phase) in self.phases[..unison_count].iter_mut().enumerate() {
            let norm_pos = if unison_count == 1 {
                0.0_f32
            } else {
                (u as f32 / (unison_count - 1) as f32) * 2.0 - 1.0
            };

            let (detune_ratio, uni_pan, v_wt_pos, v_w1_amt, v_w2_amt) = if unison_count == 1 {
                (
                    1.0_f32,
                    0.0_f32,
                    params.wt_pos,
                    params.warp1_amount,
                    params.warp2_amount,
                )
            } else {
                let (stack_semi, curve_pos) = params.unison_stack.voice_pitch_offset(u, norm_pos);
                let detune_semi = curve_pos * max_detune_semi;
                let ratio = (2.0_f32).powf((stack_semi + detune_semi) / 12.0);
                let pan = norm_pos * spread;
                let wt = (params.wt_pos + norm_pos * uni_wt_spread * 0.5).clamp(0.0, 1.0);
                let w1 = if params.warp1_mode != WarpMode::None {
                    (params.warp1_amount + norm_pos * uni_warp_spread * 0.5).clamp(0.0, 1.0)
                } else {
                    params.warp1_amount
                };
                let w2 = if params.warp2_mode != WarpMode::None {
                    (params.warp2_amount + norm_pos * uni_warp_spread * 0.5).clamp(0.0, 1.0)
                } else {
                    params.warp2_amount
                };
                (ratio, pan, wt, w1, w2)
            };

            let fm1_offset = if params.warp1_mode.is_fm() {
                conditioned_mods[0] * v_w1_amt.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let fm2_offset = if params.warp2_mode.is_fm() {
                conditioned_mods[1] * v_w2_amt.clamp(0.0, 1.0)
            } else {
                0.0
            };

            let raw_inc = base_inc * detune_ratio;
            let inc = if raw_inc.is_finite() {
                raw_inc.clamp(0.0, 64.0)
            } else {
                0.0
            };
            let p_raw = (*phase + phase_offset).rem_euclid(1.0);

            let mut sample = sample_with_dual_warp(
                wavetable,
                v_wt_pos,
                p_raw,
                inc,
                params.warp1_mode,
                v_w1_amt,
                fm1_offset,
                params.warp2_mode,
                v_w2_amt,
                fm2_offset,
                engine_mode,
            );

            // Amplitude-domain WARP1 -> WARP2 stages (RM and Shape) per unison voice.
            for (s, (mode, amt)) in [(params.warp1_mode, v_w1_amt), (params.warp2_mode, v_w2_amt)]
                .into_iter()
                .enumerate()
            {
                if mode.is_rm() {
                    let depth = amt.clamp(0.0, 1.0);
                    let rm_gain = (1.0 - depth) + depth * conditioned_mods[s];
                    sample *= rm_gain;
                } else if mode.is_shape() {
                    sample =
                        self.shape_state[s].process_sample(u, mode, sample, amt, engine_mode, sr);
                }
            }

            *phase = (*phase + inc).rem_euclid(1.0);

            let weighted = sample * voice_weights[u];
            mono_sum += weighted;

            // Constant-power-ish pan per unison voice
            let u_pan = uni_pan.clamp(-1.0, 1.0);
            let l_gain = ((1.0 - u_pan) * 0.5).sqrt();
            let r_gain = ((1.0 + u_pan) * 0.5).sqrt();
            left_sum += weighted * l_gain;
            right_sum += weighted * r_gain;
        }

        // Keep inactive unison phases advancing so raising Unison mid-note stays smooth,
        // and keep inactive unison shaper state unprimed so newly added voices start cleanly.
        for (idx, phase) in self.phases[unison_count..MAX_UNISON].iter_mut().enumerate() {
            *phase = (*phase + base_inc).rem_euclid(1.0);
            let u = unison_count + idx;
            self.shape_state[0].reset_unison(u);
            self.shape_state[1].reset_unison(u);
        }

        let raw_mono = mono_sum * uni_norm;
        let stereo_l = left_sum * uni_norm;
        let stereo_r = right_sum * uni_norm;

        // Apply oscillator Pan and Level to stereo output only (raw_mono remains pre-fader!)
        let osc_pan = params.pan.clamp(-1.0, 1.0);
        let pan_l = ((1.0 - osc_pan) * 0.5).sqrt();
        let pan_r = ((1.0 + osc_pan) * 0.5).sqrt();
        let lvl = params.level.clamp(0.0, 1.0);

        let out_l = stereo_l * pan_l * lvl;
        let out_r = stereo_r * pan_r * lvl;

        (raw_mono, out_l, out_r)
    }
}

#[inline]
fn sample_wavetable_mode(
    wavetable: &Wavetable,
    wt_pos: f32,
    phase: f32,
    phase_inc: f32,
    mode: EngineMode,
) -> f32 {
    match mode {
        EngineMode::Vintage2007 => wavetable.sample_2007(wt_pos, phase),
        EngineMode::Hq => wavetable.sample_hq(wt_pos, phase, phase_inc),
    }
}

/// Applies symmetric center-pinch (`Bend+`) or end-stretch (`Bend-`) phase warping around `0.5`.
#[inline]
pub fn warp_phase_bend(phase: f32, warp_mode: WarpMode, warp_amount: f32) -> f32 {
    let amt = warp_amount.clamp(0.0, 1.0);
    if amt <= 1e-5 {
        return phase;
    }
    let u = (phase - 0.5) * 2.0;
    let exp = match warp_mode {
        WarpMode::BendPlus => 1.0 + amt * 2.5,
        WarpMode::BendMinus => 1.0 / (1.0 + amt * 2.5),
        _ => return phase,
    };
    let u_w = u.signum() * u.abs().powf(exp);
    (0.5 + 0.5 * u_w).clamp(0.0, 1.0)
}

#[inline]
fn apply_warp_stage(
    branches: &mut [(f32, f32, f32); 4],
    len: &mut usize,
    mode: WarpMode,
    amount: f32,
    fm_offset: f32,
) {
    let amt = amount.clamp(0.0, 1.0);
    if amt <= 1e-5 || mode == WarpMode::None || mode.is_rm() || mode.is_shape() {
        return;
    }
    match mode {
        WarpMode::BendMinus | WarpMode::BendPlus => {
            for b in &mut branches[..*len] {
                b.0 = warp_phase_bend(b.0, mode, amt);
            }
        }
        WarpMode::Fm1 | WarpMode::Fm2 | WarpMode::Fm3 | WarpMode::Fm4 | WarpMode::FmNoise => {
            for b in &mut branches[..*len] {
                b.0 = (b.0 + fm_offset).rem_euclid(1.0);
            }
        }
        WarpMode::Spectrum => {
            // Harmonic multiplication warp preserving fundamental pitch:
            // Crossfade between adjacent integer cycle multipliers n0 and n1
            // so phase=0/1 wraps stay 100% click-free.
            let k = 1.0 + amt * 7.0;
            let n0 = k.floor();
            let n1 = n0 + 1.0;
            let frac = k - n0;
            let mut next = [(0.0_f32, 1.0_f32, 0.0_f32); 4];
            let mut next_len = 0usize;
            for &(p, inc_mult, w) in &branches[..*len] {
                if frac <= 1e-5 {
                    next[next_len] = ((p * n0).fract(), inc_mult * n0, w);
                    next_len += 1;
                } else {
                    next[next_len] = ((p * n0).fract(), inc_mult * n0, w * (1.0 - frac));
                    next_len += 1;
                    next[next_len] = ((p * n1).fract(), inc_mult * n1, w * frac);
                    next_len += 1;
                }
            }
            *branches = next;
            *len = next_len;
        }
        WarpMode::None
        | WarpMode::Rm1
        | WarpMode::Rm2
        | WarpMode::Rm3
        | WarpMode::Rm4
        | WarpMode::RmNoise
        | WarpMode::SoftClip
        | WarpMode::HardClip
        | WarpMode::Tube
        | WarpMode::Diode
        | WarpMode::LinearFold
        | WarpMode::SineFold
        | WarpMode::Bitcrush => {}
    }
}

/// Applies serial dual-stage phase warp (`WARP1 -> WARP2`) across phase-domain modes
/// (`Bend-`, `Bend+`, `Spectrum`, `FM 1..4`) and samples the wavetable.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn sample_with_dual_warp(
    wavetable: &Wavetable,
    wt_pos: f32,
    phase: f32,
    phase_inc: f32,
    warp1_mode: WarpMode,
    warp1_amount: f32,
    fm1_offset: f32,
    warp2_mode: WarpMode,
    warp2_amount: f32,
    fm2_offset: f32,
    engine_mode: EngineMode,
) -> f32 {
    let mut branches = [(0.0_f32, 1.0_f32, 0.0_f32); 4];
    branches[0] = (phase, 1.0, 1.0);
    let mut len = 1usize;

    apply_warp_stage(
        &mut branches,
        &mut len,
        warp1_mode,
        warp1_amount,
        fm1_offset,
    );
    apply_warp_stage(
        &mut branches,
        &mut len,
        warp2_mode,
        warp2_amount,
        fm2_offset,
    );

    let mut sum = 0.0_f32;
    for &(p, inc_mult, w) in &branches[..len] {
        sum += sample_wavetable_mode(wavetable, wt_pos, p, phase_inc * inc_mult, engine_mode) * w;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wavetable::{FactoryWavetable, WavetableBank};

    #[test]
    fn coarse_and_above_nyquist_pm_wraps_cleanly_in_both_modes() {
        let bank = WavetableBank::new();
        let wt = bank.factory_table(FactoryWavetable::BasicShapes);
        let sr = 48_000.0_f32;
        let base_hz = 261.625_58_f32; // C3

        for engine_mode in [EngineMode::Vintage2007, EngineMode::Hq] {
            let mut mod_osc = OscillatorState::new();
            let mut car_osc = OscillatorState::new();
            let mod_p = OscParams {
                enabled: true,
                wt_pos: 0.33,           // sine frame in BasicShapes
                pitch_semitones: 48.0,  // oct +4
                coarse_semitones: 64.0, // coarse +64 -> +112 st (~168.8 kHz > Nyquist)
                level: 0.0,
                ..OscParams::default()
            };
            let car_p = OscParams {
                enabled: true,
                wt_pos: 0.33,
                warp1_mode: WarpMode::Fm2,
                warp1_amount: 0.75,
                level: 1.0,
                ..OscParams::default()
            };

            let mut mod_osc_clamped = OscillatorState::new();
            let mut car_osc_clamped = OscillatorState::new();
            let mod_p_sub = OscParams {
                pitch_semitones: 48.0,
                coarse_semitones: 0.0,
                ..mod_p
            };

            let mut max_diff = 0.0_f32;
            let mut energy = 0.0_f32;
            for _ in 0..512 {
                let (m_raw, _, _) = mod_osc.process_sample(
                    1,
                    &mod_p,
                    wt,
                    base_hz,
                    sr,
                    engine_mode,
                    [0.0; 2],
                    [false; 2],
                );
                let (c_raw, l, r) = car_osc.process_sample(
                    0,
                    &car_p,
                    wt,
                    base_hz,
                    sr,
                    engine_mode,
                    [m_raw, 0.0],
                    [true, false],
                );
                assert!(m_raw.is_finite() && c_raw.is_finite() && l.is_finite() && r.is_finite());
                assert!(mod_osc.phases[0] >= 0.0 && mod_osc.phases[0] < 1.0);
                energy += l * l;

                let (m_sub, _, _) = mod_osc_clamped.process_sample(
                    1,
                    &mod_p_sub,
                    wt,
                    base_hz,
                    sr,
                    engine_mode,
                    [0.0; 2],
                    [false; 2],
                );
                let (_, l_sub, _) = car_osc_clamped.process_sample(
                    0,
                    &car_p,
                    wt,
                    base_hz,
                    sr,
                    engine_mode,
                    [m_sub, 0.0],
                    [true, false],
                );
                max_diff = max_diff.max((l - l_sub).abs());
            }
            assert!(energy > 1.0, "above-Nyquist FM output must be non-silent");
            assert!(
                max_diff > 0.05,
                "coarse +64 above-Nyquist FM must diverge from sub-Nyquist FM"
            );
        }
    }

    fn goertzel_mag(samples: &[f32], freq_hz: f32, sr: f32) -> f32 {
        let w = 2.0 * std::f32::consts::PI * freq_hz / sr;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
        for &x in samples {
            let s0 = x + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        power.sqrt() / (samples.len() as f32 * 0.5)
    }

    #[test]
    fn unison_musical_stacks_produce_exact_pitch_locked_intervals_at_zero_detune() {
        let bank = WavetableBank::new();
        // BasicShapes frame 0.0 is a pure sine wave, ideal for exact spectral verification.
        let wt = bank.factory_table(FactoryWavetable::BasicShapes);
        let sr = 48_000.0_f32;
        let base_hz = 200.0_f32;
        let n = 4096usize;

        let cases: &[(UnisonStack, usize, &[f32])] = &[
            (UnisonStack::Octave, 2, &[0.0, 12.0]),
            (UnisonStack::Power, 2, &[0.0, 7.0]),
            (UnisonStack::Major, 3, &[0.0, 4.0, 7.0]),
            (UnisonStack::Harmonic, 3, &[0.0, 12.0, 19.01955]),
            (UnisonStack::OddHarm, 3, &[0.0, 19.01955, 27.86314]),
        ];

        for &(stack, voices, expected_semis) in cases {
            let mut osc = OscillatorState::new();
            let params = OscParams {
                enabled: true,
                wt_pos: 0.0,
                unison: voices,
                detune: 0.0,
                unison_stack: stack,
                unison_blend: 0.5, // equal weights across all voices
                level: 1.0,
                ..OscParams::default()
            };
            let mut buf = Vec::with_capacity(n);
            for _ in 0..n {
                let (mono, _, _) = osc.process_sample(
                    0,
                    &params,
                    wt,
                    base_hz,
                    sr,
                    EngineMode::Hq,
                    [0.0; 2],
                    [false; 2],
                );
                buf.push(mono);
            }
            for &semi in expected_semis {
                let target_hz = base_hz * 2.0_f32.powf(semi / 12.0);
                let mag = goertzel_mag(&buf, target_hz, sr);
                assert!(
                    mag > 0.2,
                    "stack {stack:?} missing expected pitch at +{semi} st ({target_hz:.1} Hz): mag={mag}"
                );
            }
        }
    }

    #[test]
    fn unison_range_fine_vs_wide_scales_detune_spread() {
        let bank = WavetableBank::new();
        let wt = bank.factory_table(FactoryWavetable::BasicShapes);
        let sr = 48_000.0_f32;
        let base_hz = 220.0_f32;
        let n = 4096usize;

        for (range, expected_semi) in [(UnisonRange::Fine, 1.0_f32), (UnisonRange::Wide, 24.0_f32)]
        {
            let mut osc = OscillatorState::new();
            let params = OscParams {
                enabled: true,
                wt_pos: 0.0,
                unison: 2,
                detune: 1.0,
                unison_stack: UnisonStack::Linear,
                unison_range: range,
                unison_blend: 0.5,
                level: 1.0,
                ..OscParams::default()
            };
            let mut buf = Vec::with_capacity(n);
            for _ in 0..n {
                let (mono, _, _) = osc.process_sample(
                    0,
                    &params,
                    wt,
                    base_hz,
                    sr,
                    EngineMode::Hq,
                    [0.0; 2],
                    [false; 2],
                );
                buf.push(mono);
            }
            let hi_hz = base_hz * 2.0_f32.powf(expected_semi / 12.0);
            let lo_hz = base_hz * 2.0_f32.powf(-expected_semi / 12.0);
            let mag_hi = goertzel_mag(&buf, hi_hz, sr);
            let mag_lo = goertzel_mag(&buf, lo_hz, sr);
            assert!(
                mag_hi > 0.3 && mag_lo > 0.3,
                "range {range:?} expected ±{expected_semi} st ({lo_hz:.1} / {hi_hz:.1} Hz), got lo={mag_lo}, hi={mag_hi}"
            );
        }
    }

    #[test]
    fn unison_blend_rms_bounded_and_zero_isolates_center_voice() {
        let bank = WavetableBank::new();
        let wt = bank.factory_table(FactoryWavetable::BasicShapes);
        let sr = 48_000.0_f32;
        let base_hz = 220.0_f32;
        let n = 4096usize;

        // 1. RMS remains bounded across blend 0.0..=1.0 for odd and even voice counts.
        for voices in [2usize, 3, 4, 7] {
            for &blend in &[0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                let mut osc = OscillatorState::new();
                let mut rng = 0x1234_5678;
                osc.on_note_on(true, true, &mut rng);
                let params = OscParams {
                    enabled: true,
                    wt_pos: 0.0,
                    unison: voices,
                    detune: 0.5,
                    unison_blend: blend,
                    level: 1.0,
                    ..OscParams::default()
                };
                let mut sq = 0.0_f32;
                for _ in 0..n {
                    let (mono, l, r) = osc.process_sample(
                        0,
                        &params,
                        wt,
                        base_hz,
                        sr,
                        EngineMode::Hq,
                        [0.0; 2],
                        [false; 2],
                    );
                    assert!(mono.is_finite() && l.is_finite() && r.is_finite());
                    sq += mono * mono;
                }
                let rms = (sq / n as f32).sqrt();
                assert!(
                    (0.25..=1.2).contains(&rms),
                    "voices={voices} blend={blend} out-of-bounds RMS={rms}"
                );
            }
        }

        // 2. For 3 voices, BLEND = 0.0 isolates the center voice (0 st) and silences side voices.
        let mut osc_uni = OscillatorState::new();
        let mut osc_ref = OscillatorState::new();
        let params_uni = OscParams {
            enabled: true,
            wt_pos: 0.33,
            unison: 3,
            detune: 1.0,
            unison_range: UnisonRange::Wide,
            unison_blend: 0.0,
            level: 1.0,
            ..OscParams::default()
        };
        let params_ref = OscParams {
            unison: 1,
            ..params_uni
        };
        let mut max_diff = 0.0_f32;
        for _ in 0..1024 {
            let (m_uni, _, _) = osc_uni.process_sample(
                0,
                &params_uni,
                wt,
                base_hz,
                sr,
                EngineMode::Hq,
                [0.0; 2],
                [false; 2],
            );
            let (m_ref, _, _) = osc_ref.process_sample(
                0,
                &params_ref,
                wt,
                base_hz,
                sr,
                EngineMode::Hq,
                [0.0; 2],
                [false; 2],
            );
            max_diff = max_diff.max((m_uni - m_ref).abs());
        }
        assert!(
            max_diff < 1e-5,
            "blend=0 with 3 voices must isolate center voice identically to unison=1: diff={max_diff}"
        );
    }

    #[test]
    fn unison_wt_spread_and_warp_spread_affect_multi_voice_and_noop_single_voice() {
        let bank = WavetableBank::new();
        let wt = bank.factory_table(FactoryWavetable::BasicShapesInterp);
        let sr = 48_000.0_f32;
        let base_hz = 220.0_f32;

        let render = |params: OscParams| -> Vec<f32> {
            let mut osc = OscillatorState::new();
            (0..512)
                .map(|_| {
                    osc.process_sample(
                        0,
                        &params,
                        wt,
                        base_hz,
                        sr,
                        EngineMode::Hq,
                        [0.0; 2],
                        [false; 2],
                    )
                    .0
                })
                .collect()
        };

        // Single voice: spreads must be exact no-ops.
        let base_1 = OscParams {
            enabled: true,
            wt_pos: 0.5,
            warp1_mode: WarpMode::BendPlus,
            warp1_amount: 0.4,
            warp2_mode: WarpMode::SoftClip,
            warp2_amount: 0.4,
            unison: 1,
            level: 1.0,
            ..OscParams::default()
        };
        let spread_1 = OscParams {
            unison_wt_spread: 1.0,
            unison_warp_spread: 1.0,
            ..base_1
        };
        let y_b1 = render(base_1);
        let y_s1 = render(spread_1);
        let diff_1 = y_b1
            .iter()
            .zip(&y_s1)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(diff_1 < 1e-6, "unison=1 must ignore spreads, diff={diff_1}");

        // Multi-voice: wt_spread diverges from base.
        let base_4 = OscParams {
            unison: 4,
            detune: 0.0,
            ..base_1
        };
        let wt_4 = OscParams {
            unison_wt_spread: 1.0,
            ..base_4
        };
        let warp_4 = OscParams {
            unison_warp_spread: 1.0,
            ..base_4
        };
        let y_b4 = render(base_4);
        let y_wt4 = render(wt_4);
        let y_wp4 = render(warp_4);
        let diff_wt = y_b4
            .iter()
            .zip(&y_wt4)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        let diff_wp = y_b4
            .iter()
            .zip(&y_wp4)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            diff_wt > 0.02,
            "unison_wt_spread must alter multi-voice output, diff={diff_wt}"
        );
        assert!(
            diff_wp > 0.02,
            "unison_warp_spread must alter multi-voice output, diff={diff_wp}"
        );
    }

    #[test]
    fn unison_rand_with_retrig_locks_voice0_and_scatters_others() {
        let mut osc = OscillatorState::new();
        let mut rng = 0xCAFE_BABE;
        osc.on_note_on(true, true, &mut rng);
        assert_eq!(
            osc.phases[0], 0.0,
            "phases[0] must stay locked at 0.0 on retrig+rand"
        );
        let mut any_diff_from_deterministic = false;
        for (i, &p) in osc.phases.iter().enumerate().skip(1) {
            assert!((0.0..1.0).contains(&p), "phase[{i}] out of [0,1): {p}");
            let det = ((i as f32) / (MAX_UNISON as f32) * 0.12).fract();
            if (p - det).abs() > 1e-3 {
                any_diff_from_deterministic = true;
            }
        }
        assert!(
            any_diff_from_deterministic,
            "retrig+uni_rand must scatter phases 1..MAX_UNISON"
        );
    }

    #[test]
    fn warp_mode_drive_gain_db_and_hq_max_drive_finite() {
        for mode in [
            WarpMode::None,
            WarpMode::BendMinus,
            WarpMode::BendPlus,
            WarpMode::Spectrum,
            WarpMode::Fm1,
            WarpMode::Rm1,
            WarpMode::Bitcrush,
        ] {
            assert_eq!(mode.drive_gain_db(0.5), None);
        }
        for mode in [
            WarpMode::SoftClip,
            WarpMode::HardClip,
            WarpMode::Tube,
            WarpMode::Diode,
            WarpMode::LinearFold,
            WarpMode::SineFold,
        ] {
            assert!((mode.drive_gain_db(0.0).unwrap() - 0.0).abs() < 1e-6);
            assert!((mode.drive_gain_db(0.5).unwrap() - 18.0).abs() < 1e-5);
            assert!((mode.drive_gain_db(1.0).unwrap() - 36.0).abs() < 1e-5);

            let mut state = OscShapeSlotState::new();
            for i in 0..64 {
                let x = ((i as f32) * 0.17).sin();
                let y_hq = state.process_sample(0, mode, x, 1.0, EngineMode::Hq, 48_000.0);
                let y_v = evaluate_osc_shape(mode, x, 1.0);
                assert!(y_hq.is_finite(), "{mode:?} HQ non-finite at +36 dB");
                assert!(y_v.is_finite(), "{mode:?} Vintage non-finite at +36 dB");
            }
        }
    }
}
