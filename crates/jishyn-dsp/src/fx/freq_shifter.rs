//! Broadband IIR Hilbert-transform SSB Frequency Shifter (`FxType::FreqShifter` and
//! `InsertMode::FreqShifter`), with phase-aligned 3-band `LR4` active-band routing and
//! C3-normalized keytracking. Zero audio-thread heap allocations.

use std::f64::consts::{PI, TAU};

use crate::oversample::Biquad;

use super::dynamics::Lr4BandFilter;
use super::multiband_dist::mb_ordered_xover_hz;
use super::{butterworth_allpass_coeffs, flush_denormal, track_idle};

const HILBERT_STAGES: usize = 7;
const HILBERT_EDGE_HZ: f64 = 10.0;

/// Maximum coarse shift range (`±2000 Hz`, center-zeroed cubic).
pub const FREQ_SHIFT_MAX_COARSE_HZ: f32 = 2_000.0;
/// Maximum fine shift range (`±20 Hz`, center-zeroed quadratic).
pub const FREQ_SHIFT_MAX_FINE_HZ: f32 = 20.0;
/// Keytracking reference pitch (`MIDI note 48 = C3 ≈ 130.81278 Hz`).
pub const FREQ_SHIFT_KEYTRACK_REF_HZ: f32 = 130.812_78;

/// Center-zeroed cubic coarse shift mapping (`norm` `0..=1` -> `-2000..=+2000 Hz`).
#[inline]
pub fn freq_shift_coarse_hz(norm: f32) -> f32 {
    let u = (norm.clamp(0.0, 1.0) - 0.5) * 2.0;
    u.signum() * u.abs().powi(3) * FREQ_SHIFT_MAX_COARSE_HZ
}

/// Inverse mapping of coarse shift Hz (`-2000..=+2000 Hz`) -> normalized `[0..=1]`.
#[inline]
pub fn freq_shift_coarse_norm(hz: f32) -> f32 {
    let clamped = hz.clamp(-FREQ_SHIFT_MAX_COARSE_HZ, FREQ_SHIFT_MAX_COARSE_HZ);
    let u = clamped.signum() * (clamped.abs() / FREQ_SHIFT_MAX_COARSE_HZ).cbrt();
    (0.5 + 0.5 * u).clamp(0.0, 1.0)
}

/// Center-zeroed quadratic fine shift mapping (`norm` `0..=1` -> `-20..=+20 Hz`).
#[inline]
pub fn freq_shift_fine_hz(norm: f32) -> f32 {
    let u = (norm.clamp(0.0, 1.0) - 0.5) * 2.0;
    u * u.abs() * FREQ_SHIFT_MAX_FINE_HZ
}

/// Inverse mapping of fine shift Hz (`-20..=+20 Hz`) -> normalized `[0..=1]`.
#[inline]
pub fn freq_shift_fine_norm(hz: f32) -> f32 {
    let clamped = hz.clamp(-FREQ_SHIFT_MAX_FINE_HZ, FREQ_SHIFT_MAX_FINE_HZ);
    let u = clamped.signum() * (clamped.abs() / FREQ_SHIFT_MAX_FINE_HZ).sqrt();
    (0.5 + 0.5 * u).clamp(0.0, 1.0)
}

/// C3-normalized keytracking multiplier (`note_hz / C3_hz`, clamped to `[1/16, 64]`).
#[inline]
pub fn freq_shift_keytrack_scale(note_hz: f32) -> f32 {
    if !note_hz.is_finite() || note_hz <= 0.0 {
        return 1.0;
    }
    (note_hz / FREQ_SHIFT_KEYTRACK_REF_HZ).clamp(0.0625, 64.0)
}

/// Formats a signed frequency-shift value in Hz (`0.0 Hz`, `+12.5 Hz`, `-1500 Hz`).
/// Uses half-ULP rounding thresholds so `value -> string -> value -> string` is strictly idempotent.
pub fn format_freq_shift_hz(hz: f32) -> String {
    let abs = hz.abs();
    if abs < 0.005 {
        "0.0 Hz".to_string()
    } else if abs >= 99.95 {
        format!("{hz:+.0} Hz")
    } else if abs >= 9.995 {
        format!("{hz:+.1} Hz")
    } else {
        format!("{hz:+.2} Hz")
    }
}

/// Parses a signed frequency-shift string (`+150 Hz`, `-0.5 kHz`, `25`, etc.) into Hz.
pub fn parse_freq_shift_hz(s: &str) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(num) = t.strip_suffix("khz") {
        num.trim().parse::<f32>().ok().map(|v| v * 1_000.0)
    } else if let Some(num) = t.strip_suffix("hz") {
        num.trim().parse::<f32>().ok()
    } else {
        t.parse::<f32>().ok()
    }
}

/// Compute 7+7 Gazsi discrete halfband Hilbert `a_k^2` coefficients for any sample rate
/// (`>= 59 dB` image rejection at `44.1/48 kHz`, `> 48 dB` at `96 kHz`, `> 43 dB` at `192 kHz`
/// across `20 Hz .. 20 kHz`).
fn compute_hilbert_coeffs(sample_rate: f64) -> ([f64; HILBERT_STAGES], [f64; HILBERT_STAGES]) {
    let sr = sample_rate.max(8_000.0);
    let wt = (TAU * HILBERT_EDGE_HZ / sr).clamp(1e-5, PI * 0.25);
    let t = ((PI * 0.5 - wt) * 0.5).tan();
    let k = (t * t).clamp(1e-6, 0.999_999_99);
    let kp = (1.0 - k * k).sqrt().max(1e-12);

    const MAX_ITER: usize = 18;
    let mut a = [0.0_f64; MAX_ITER];
    let mut c = [0.0_f64; MAX_ITER];
    a[0] = 1.0;
    let mut b_val = kp;
    c[0] = k;
    let mut steps = 0usize;
    for i in 0..(MAX_ITER - 1) {
        let an = a[i];
        let bn = b_val;
        a[i + 1] = 0.5 * (an + bn);
        b_val = (an * bn).sqrt();
        c[i + 1] = 0.5 * (an - bn);
        steps = i + 1;
        if c[i + 1].abs() < 1e-15 {
            break;
        }
    }
    let big_k = PI / (2.0 * a[steps]);
    let n_total = HILBERT_STAGES * 2;
    let denom = (n_total + 1) as f64;
    let scale = (2.0_f64).powi(steps as i32) * a[steps] * big_k;

    let mut ca2 = [0.0_f64; HILBERT_STAGES];
    let mut cb2 = [0.0_f64; HILBERT_STAGES];
    let mut ia = 0usize;
    let mut ib = 0usize;
    for idx in 1..=n_total {
        let mut phi = scale * (idx as f64 / denom);
        for n in (1..=steps).rev() {
            let ratio = (c[n] / a[n]).clamp(-1.0, 1.0);
            phi = 0.5 * (phi + (ratio * phi.sin()).asin());
        }
        let s = phi.sin();
        let a2 = s * s;
        if idx % 2 == 0 {
            ca2[ia] = a2;
            ia += 1;
        } else {
            cb2[ib] = a2;
            ib += 1;
        }
    }
    (ca2, cb2)
}

/// 14-pole (`7+7` `z^-2` allpass + 1-sample `z^-1` offset) `f64`-state Hilbert pair for one channel.
#[derive(Debug, Clone, Copy)]
struct HilbertChannel {
    wa1: [f64; HILBERT_STAGES],
    wa2: [f64; HILBERT_STAGES],
    wb1: [f64; HILBERT_STAGES],
    wb2: [f64; HILBERT_STAGES],
    delay1: f64,
}

impl HilbertChannel {
    const fn new() -> Self {
        Self {
            wa1: [0.0; HILBERT_STAGES],
            wa2: [0.0; HILBERT_STAGES],
            wb1: [0.0; HILBERT_STAGES],
            wb2: [0.0; HILBERT_STAGES],
            delay1: 0.0,
        }
    }

    fn reset(&mut self) {
        self.wa1.fill(0.0);
        self.wa2.fill(0.0);
        self.wb1.fill(0.0);
        self.wb2.fill(0.0);
        self.delay1 = 0.0;
    }

    /// Returns `(i, q)` analytic pair where `i * cos(w_s t) + q * sin(w_s t)` shifts frequencies UP
    /// by `+w_s` and `i * cos(w_s t) - q * sin(w_s t)` shifts DOWN by `-w_s`.
    #[inline]
    fn process(
        &mut self,
        input: f32,
        ca2: &[f64; HILBERT_STAGES],
        cb2: &[f64; HILBERT_STAGES],
    ) -> (f32, f32) {
        let x = if input.is_finite() { input as f64 } else { 0.0 };
        let mut xa = x;
        for k in 0..HILBERT_STAGES {
            let a2 = ca2[k];
            let w2 = self.wa2[k];
            let w = xa + a2 * w2;
            let y = a2 * w - w2;
            self.wa2[k] = self.wa1[k];
            self.wa1[k] = w;
            xa = y;
        }
        let i_val = self.delay1;
        self.delay1 = xa;

        let mut xb = x;
        for k in 0..HILBERT_STAGES {
            let a2 = cb2[k];
            let w2 = self.wb2[k];
            let w = xb + a2 * w2;
            let y = a2 * w - w2;
            self.wb2[k] = self.wb1[k];
            self.wb1[k] = w;
            xb = y;
        }
        (flush_denormal(i_val as f32), flush_denormal(xb as f32))
    }
}

/// Zero-allocation, `Copy` stereo Hilbert SSB shifter shared by `FreqShifterStereo` and
/// per-voice `InsertShaperState`.
#[derive(Debug, Clone, Copy)]
pub struct SsbShifterStereo {
    ca2: [f64; HILBERT_STAGES],
    cb2: [f64; HILBERT_STAGES],
    channels: [HilbertChannel; 2],
    phase: f64,
    sample_rate: f32,
}

impl Default for SsbShifterStereo {
    fn default() -> Self {
        Self::new(44_100.0)
    }
}

impl SsbShifterStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let (ca2, cb2) = compute_hilbert_coeffs(sr as f64);
        Self {
            ca2,
            cb2,
            channels: [HilbertChannel::new(); 2],
            phase: 0.0,
            sample_rate: sr,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8_000.0);
        if (self.sample_rate - sr).abs() > 0.5 {
            self.sample_rate = sr;
            let (ca2, cb2) = compute_hilbert_coeffs(sr as f64);
            self.ca2 = ca2;
            self.cb2 = cb2;
        }
    }

    pub fn reset(&mut self) {
        self.channels[0].reset();
        self.channels[1].reset();
        self.phase = 0.0;
    }

    /// Shifts stereo `(in_l, in_r)` by signed `shift_hz` (`+` up, `-` down).
    #[inline]
    pub fn process_sample(&mut self, in_l: f32, in_r: f32, shift_hz: f32) -> (f32, f32) {
        let max_hz = self.sample_rate * 0.45;
        let clamped_hz = if shift_hz.is_finite() {
            shift_hz.clamp(-max_hz, max_hz)
        } else {
            0.0
        };

        let (il, ql) = self.channels[0].process(in_l, &self.ca2, &self.cb2);
        let (ir, qr) = self.channels[1].process(in_r, &self.ca2, &self.cb2);

        let (s, c) = self.phase.sin_cos();
        let c32 = c as f32;
        let s32 = s as f32;
        let out_l = flush_denormal(il * c32 + ql * s32);
        let out_r = flush_denormal(ir * c32 + qr * s32);

        self.phase += TAU * (clamped_hz as f64) / (self.sample_rate as f64);
        if self.phase >= PI {
            self.phase -= TAU;
        } else if self.phase < -PI {
            self.phase += TAU;
        }

        (out_l, out_r)
    }
}

/// 3-band phase-aligned `LR4` active-band Frequency Shifter (`FxType::FreqShifter`).
///
/// Active bands (`[L, M, H]`) are summed into a single SSB Hilbert shifter; inactive bands
/// bypass unshifted and re-sum phase-aligned with the shifted bands.
pub struct FreqShifterStereo {
    low_split: [Lr4BandFilter; 2],
    high_split: [Lr4BandFilter; 2],
    low_ap: [Biquad; 2],
    shifter: SsbShifterStereo,
    last_low_hz: f32,
    last_high_hz: f32,
    sample_rate: f32,
    idle_samples: u32,
}

impl FreqShifterStereo {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            low_split: [Lr4BandFilter::default(); 2],
            high_split: [Lr4BandFilter::default(); 2],
            low_ap: [Biquad::default(); 2],
            shifter: SsbShifterStereo::new(sample_rate),
            last_low_hz: -1.0,
            last_high_hz: -1.0,
            sample_rate: 44_100.0,
            idle_samples: 1024,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.shifter.set_sample_rate(self.sample_rate);
        self.last_low_hz = -1.0;
        self.last_high_hz = -1.0;
    }

    pub fn reset(&mut self) {
        for ch in 0..2 {
            self.low_split[ch].reset();
            self.high_split[ch].reset();
            self.low_ap[ch].reset();
        }
        self.shifter.reset();
        self.idle_samples = 1024;
    }

    #[inline]
    fn update_crossovers(&mut self, low_hz: f32, high_hz: f32) {
        if (low_hz - self.last_low_hz).abs() > 0.05 || (high_hz - self.last_high_hz).abs() > 0.05 {
            let sr = self.sample_rate as f64;
            let ap_high = butterworth_allpass_coeffs(sr, high_hz as f64);
            for ch in 0..2 {
                self.low_split[ch].set_freq(sr, low_hz as f64);
                self.high_split[ch].set_freq(sr, high_hz as f64);
                self.low_ap[ch].set_coeffs(ap_high);
            }
            self.last_low_hz = low_hz;
            self.last_high_hz = high_hz;
        }
    }

    /// Processes one stereo sample.
    ///
    /// - `p[0]` = `COARSE` (`0..=1`, center `0.50`, `±2000 Hz` cubic)
    /// - `p[1]` = `FINE` (`0..=1`, center `0.50`, `±20 Hz` quadratic)
    /// - `p[2]` = `MIX` (`0..=1`)
    /// - `p[3]` = `LOW XOV` (`0..=1`, `40..1000 Hz` log)
    /// - `high_xov_norm` (`eq[0]`) = `HIGH XOV` (`0..=1`, `500..16000 Hz` log)
    /// - `bands` = `[low_active, mid_active, high_active]`
    /// - `keytrack` / `keytrack_hz` = C3-normalized pitch scaling
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        high_xov_norm: f32,
        bands: [bool; 3],
        keytrack: bool,
        keytrack_hz: f32,
    ) -> (f32, f32, f32) {
        let in_l = if in_l.is_finite() { in_l } else { 0.0 };
        let in_r = if in_r.is_finite() { in_r } else { 0.0 };
        if track_idle(&mut self.idle_samples, in_l, in_r) && self.idle_samples > 256 {
            return (0.0, 0.0, 0.0);
        }

        let (low_hz, high_hz) = mb_ordered_xover_hz(p[3], high_xov_norm);
        self.update_crossovers(low_hz, high_hz);

        // Phase-aligned 3-band LR4 split (low + mid + high == phase-aligned dry).
        let (lo_l_raw, hi_l_raw) = self.low_split[0].split(in_l);
        let (lo_r_raw, hi_r_raw) = self.low_split[1].split(in_r);
        let lo_l = self.low_ap[0].process(lo_l_raw);
        let lo_r = self.low_ap[1].process(lo_r_raw);
        let (mid_l, hi_l) = self.high_split[0].split(hi_l_raw);
        let (mid_r, hi_r) = self.high_split[1].split(hi_r_raw);

        if !bands[0] && !bands[1] && !bands[2] {
            return (in_l, in_r, 0.0);
        }

        let mut act_l = 0.0_f32;
        let mut act_r = 0.0_f32;
        let mut byp_l = 0.0_f32;
        let mut byp_r = 0.0_f32;

        if bands[0] {
            act_l += lo_l;
            act_r += lo_r;
        } else {
            byp_l += lo_l;
            byp_r += lo_r;
        }
        if bands[1] {
            act_l += mid_l;
            act_r += mid_r;
        } else {
            byp_l += mid_l;
            byp_r += mid_r;
        }
        if bands[2] {
            act_l += hi_l;
            act_r += hi_r;
        } else {
            byp_l += hi_l;
            byp_r += hi_r;
        }

        let raw_hz = freq_shift_coarse_hz(p[0]) + freq_shift_fine_hz(p[1]);
        let shift_hz = if keytrack {
            raw_hz * freq_shift_keytrack_scale(keytrack_hz)
        } else {
            raw_hz
        };

        let (sh_l, sh_r) = self.shifter.process_sample(act_l, act_r, shift_hz);

        let dry_l = act_l + byp_l;
        let dry_r = act_r + byp_r;
        let wet_l = sh_l + byp_l;
        let wet_r = sh_r + byp_r;
        let mix = p[2].clamp(0.0, 1.0);

        let out_l = flush_denormal(dry_l * (1.0 - mix) + wet_l * mix);
        let out_r = flush_denormal(dry_r * (1.0 - mix) + wet_r * mix);

        let activity = ((shift_hz.abs() / FREQ_SHIFT_MAX_COARSE_HZ).sqrt() * mix).clamp(0.0, 1.0);
        (out_l, out_r, activity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::multiband_dist::{mb_xover_high_norm, mb_xover_low_norm};
    use crate::insert::{InsertMode, InsertParams, InsertShaperState};
    use crate::oscillator::EngineMode;

    /// Goertzel DFT magnitude at `target_hz` over `samples` (Hann-windowed).
    fn goertzel_mag(samples: &[f32], sr: f32, target_hz: f32) -> f32 {
        let n = samples.len();
        let w = TAU * (target_hz as f64) / (sr as f64);
        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for (i, &x) in samples.iter().enumerate() {
            let win = 0.5 * (1.0 - (TAU * i as f64 / n as f64).cos());
            let v = (x as f64) * win;
            let phase = w * i as f64;
            re += v * phase.cos();
            im += v * phase.sin();
        }
        ((re * re + im * im).sqrt() / (n as f64 * 0.25)) as f32
    }

    #[test]
    fn ssb_image_rejection_up_and_down_48k_and_96k() {
        for &(sr, min_db) in &[(48_000.0_f32, 45.0_f32), (96_000.0_f32, 40.0_f32)] {
            for &shift_hz in &[150.0_f32, -150.0_f32] {
                let mut shifter = SsbShifterStereo::new(sr);
                let in_hz = 1_000.0_f32;
                let settle = 4096;
                let len = 8192;
                let mut out = Vec::with_capacity(len);
                for n in 0..(settle + len) {
                    let x = (std::f32::consts::TAU * in_hz * (n as f32) / sr).sin();
                    let (yl, yr) = shifter.process_sample(x, x, shift_hz);
                    assert!(yl.is_finite() && yr.is_finite());
                    if n >= settle {
                        out.push(yl);
                    }
                }
                let wanted_hz = in_hz + shift_hz;
                let image_hz = in_hz - shift_hz;
                let wanted = goertzel_mag(&out, sr, wanted_hz);
                let image = goertzel_mag(&out, sr, image_hz);
                let rejection_db = 20.0 * (wanted / image.max(1e-9)).log10();
                assert!(
                    wanted > 0.85,
                    "sr={sr} shift={shift_hz}: wanted peak at {wanted_hz} Hz too low ({wanted})"
                );
                assert!(
                    rejection_db >= min_db,
                    "sr={sr} shift={shift_hz}: image rejection {rejection_db:.1} dB < {min_db} dB"
                );
            }
        }
    }

    #[test]
    fn multiband_active_band_isolation_and_phase_aligned_mix() {
        let sr = 48_000.0_f32;
        let low_xov = mb_xover_low_norm(200.0);
        let high_xov = mb_xover_high_norm(1_000.0);
        let coarse = freq_shift_coarse_norm(250.0);
        let fine = 0.5;

        // Only HIGH band active: 120 Hz must pass unshifted, 3000 Hz must shift to 3250 Hz.
        let mut fx = FreqShifterStereo::new(sr);
        let settle = 4096;
        let len = 8192;
        let mut out_lo = Vec::with_capacity(len);
        for n in 0..(settle + len) {
            let x = (std::f32::consts::TAU * 120.0 * (n as f32) / sr).sin();
            let (yl, _, _) = fx.process(
                x,
                x,
                [coarse, fine, 1.0, low_xov],
                high_xov,
                [false, false, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            if n >= settle {
                out_lo.push(yl);
            }
        }
        let mag_120 = goertzel_mag(&out_lo, sr, 120.0);
        let mag_370 = goertzel_mag(&out_lo, sr, 370.0);
        assert!(
            mag_120 > 0.94,
            "120 Hz unshifted band attenuated: {mag_120}"
        );
        assert!(mag_370 < 0.02, "120 Hz leaked into shifted band: {mag_370}");

        fx.reset();
        let mut out_hi = Vec::with_capacity(len);
        for n in 0..(settle + len) {
            let x = (std::f32::consts::TAU * 3_000.0 * (n as f32) / sr).sin();
            let (yl, _, _) = fx.process(
                x,
                x,
                [coarse, fine, 1.0, low_xov],
                high_xov,
                [false, false, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            if n >= settle {
                out_hi.push(yl);
            }
        }
        let mag_3250 = goertzel_mag(&out_hi, sr, 3_250.0);
        assert!(
            mag_3250 > 0.85,
            "3000 Hz high band failed to shift: {mag_3250}"
        );

        // Phase-aligned 50% mix with 0 Hz shift at the 1000 Hz crossover must have no cancellation notch.
        fx.reset();
        let mut out_xov = Vec::with_capacity(len);
        for n in 0..(settle + len) {
            let x = (std::f32::consts::TAU * 1_000.0 * (n as f32) / sr).sin();
            let (yl, _, _) = fx.process(
                x,
                x,
                [0.5, 0.5, 0.5, low_xov],
                high_xov,
                [false, false, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            if n >= settle {
                out_xov.push(yl);
            }
        }
        let rms: f32 = (out_xov.iter().map(|v| v * v).sum::<f32>() / out_xov.len() as f32).sqrt();
        assert!(
            rms > 0.55,
            "Phase-aligned 50% mix at crossover suffered cancellation notch (rms={rms})"
        );
    }

    #[test]
    fn master_and_insert_keytracking_scales_with_note_pitch() {
        let sr = 48_000.0_f32;
        let c3_hz = FREQ_SHIFT_KEYTRACK_REF_HZ;
        let c4_hz = c3_hz * 2.0;
        let coarse = freq_shift_coarse_norm(150.0);
        let settle = 4096;
        let len = 8192;

        // Master FX at C4 with KT=true should shift 1000 Hz by +300 Hz -> 1300 Hz.
        let mut fx = FreqShifterStereo::new(sr);
        let mut out_fx = Vec::with_capacity(len);
        for n in 0..(settle + len) {
            let x = (std::f32::consts::TAU * 1_000.0 * (n as f32) / sr).sin();
            let (yl, _, _) = fx.process(
                x,
                x,
                [coarse, 0.5, 1.0, 0.5],
                0.5,
                [true, true, true],
                true,
                c4_hz,
            );
            if n >= settle {
                out_fx.push(yl);
            }
        }
        assert!(goertzel_mag(&out_fx, sr, 1_300.0) > 0.85);
        assert!(goertzel_mag(&out_fx, sr, 1_150.0) < 0.05);

        // Insert FX (always keytracked) at C4 should also shift 1000 Hz by +300 Hz -> 1300 Hz.
        let mut ins = InsertShaperState::new();
        let params = InsertParams {
            enabled: true,
            mode: InsertMode::FreqShifter,
            drive: coarse,
            mix: 1.0,
            ..InsertParams::default()
        };
        let mut out_ins = Vec::with_capacity(len);
        for n in 0..(settle + len) {
            let x = (std::f32::consts::TAU * 1_000.0 * (n as f32) / sr).sin();
            let (yl, _) = ins.process_stereo_with_pitch(x, x, &params, EngineMode::Hq, sr, c4_hz);
            if n >= settle {
                out_ins.push(yl);
            }
        }
        assert!(goertzel_mag(&out_ins, sr, 1_300.0) > 0.85);
        assert!(goertzel_mag(&out_ins, sr, 1_150.0) < 0.05);
    }

    #[test]
    fn coarse_and_fine_mapping_roundtrip() {
        for &hz in &[-2000.0, -500.0, -12.5, 0.0, 12.5, 500.0, 2000.0] {
            let n = freq_shift_coarse_norm(hz);
            let back = freq_shift_coarse_hz(n);
            assert!(
                (back - hz).abs() < 1e-3,
                "coarse roundtrip {hz} -> {n} -> {back}"
            );
        }
        for &hz in &[-20.0, -5.0, -0.5, 0.0, 0.5, 5.0, 20.0] {
            let n = freq_shift_fine_norm(hz);
            let back = freq_shift_fine_hz(n);
            assert!(
                (back - hz).abs() < 1e-3,
                "fine roundtrip {hz} -> {n} -> {back}"
            );
        }
        assert_eq!(parse_freq_shift_hz("+150 Hz"), Some(150.0));
        assert_eq!(parse_freq_shift_hz("-0.5 kHz"), Some(-500.0));
        assert_eq!(format_freq_shift_hz(0.0), "0.0 Hz");

        // Strict clap-validator param-conversions idempotency (value -> text -> value -> text).
        for step in 0..=1000 {
            let norm = step as f32 / 1000.0;
            let c_str1 = format_freq_shift_hz(freq_shift_coarse_hz(norm));
            let c_norm2 = freq_shift_coarse_norm(parse_freq_shift_hz(&c_str1).unwrap());
            let c_str2 = format_freq_shift_hz(freq_shift_coarse_hz(c_norm2));
            assert_eq!(
                c_str1, c_str2,
                "coarse idempotency failed at norm={norm}: {c_str1} -> {c_norm2} -> {c_str2}"
            );

            let f_str1 = format_freq_shift_hz(freq_shift_fine_hz(norm));
            let f_norm2 = freq_shift_fine_norm(parse_freq_shift_hz(&f_str1).unwrap());
            let f_str2 = format_freq_shift_hz(freq_shift_fine_hz(f_norm2));
            assert_eq!(
                f_str1, f_str2,
                "fine idempotency failed at norm={norm}: {f_str1} -> {f_norm2} -> {f_str2}"
            );
        }
        // Regression test for exact clap-validator step (52/99 ≈ 0.5252525).
        let exact = 52.0_f32 / 99.0;
        let s1 = format_freq_shift_hz(freq_shift_fine_hz(exact));
        let n2 = freq_shift_fine_norm(parse_freq_shift_hz(&s1).unwrap());
        let s2 = format_freq_shift_hz(freq_shift_fine_hz(n2));
        assert_eq!(s1, s2);
    }

    #[test]
    fn nan_and_inf_inputs_recover_cleanly() {
        let sr = 48_000.0_f32;
        let coarse = freq_shift_coarse_norm(150.0);

        // 1. SsbShifterStereo: inject NaN / ±Inf, then verify clean finite recovery on a 1 kHz sine.
        let mut ssb = SsbShifterStereo::new(sr);
        for &(l, r) in &[
            (f32::NAN, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
        ] {
            let (yl, yr) = ssb.process_sample(l, r, 150.0);
            assert!(yl.is_finite() && yr.is_finite());
        }
        let mut ssb_out = Vec::with_capacity(4096);
        for n in 0..8192 {
            let x = (std::f32::consts::TAU * 1_000.0 * (n as f32) / sr).sin();
            let (yl, yr) = ssb.process_sample(x, x, 150.0);
            assert!(yl.is_finite() && yr.is_finite());
            if n >= 4096 {
                ssb_out.push(yl);
            }
        }
        assert!(
            goertzel_mag(&ssb_out, sr, 1_150.0) > 0.85,
            "SsbShifterStereo did not recover after NaN/Inf"
        );

        // 2. FreqShifterStereo: inject NaN / ±Inf into LR4 + Hilbert path, then verify recovery.
        let mut fx = FreqShifterStereo::new(sr);
        for &(l, r) in &[
            (f32::NAN, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
        ] {
            let (yl, yr, act) = fx.process(
                l,
                r,
                [coarse, 0.5, 1.0, 0.5],
                0.5,
                [true, true, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            assert!(yl.is_finite() && yr.is_finite() && act.is_finite());
        }
        let mut fx_out = Vec::with_capacity(4096);
        for n in 0..8192 {
            let x = (std::f32::consts::TAU * 1_000.0 * (n as f32) / sr).sin();
            let (yl, yr, act) = fx.process(
                x,
                x,
                [coarse, 0.5, 1.0, 0.5],
                0.5,
                [true, true, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            assert!(yl.is_finite() && yr.is_finite() && act.is_finite());
            if n >= 4096 {
                fx_out.push(yl);
            }
        }
        assert!(
            goertzel_mag(&fx_out, sr, 1_150.0) > 0.85,
            "FreqShifterStereo did not recover after NaN/Inf"
        );
    }
}
