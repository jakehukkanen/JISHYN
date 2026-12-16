//! Time-based, modulation, and shared wet-EQ FX processors (`Chorus`, `Phaser`, `Delay`, `Reverb`).
//! Zero audio-thread heap allocations; all delay lines are pre-allocated once on `new()`.

use std::f64::consts::FRAC_1_SQRT_2;

use crate::filter::fast_tanh;
use crate::oversample::{Biquad, BiquadCoeffs};

const CHORUS_BUF_LEN: usize = 8192;
const MAX_FLANGE_SAMPLES: usize = 4096;
const MAX_DELAY_SAMPLES: usize = 96_000;
const REVERB_COMB_LEN: usize = 8192;
const REVERB_AP_LEN: usize = 1024;
const REVERB_PREDELAY_LEN: usize = 32_768;
pub const MAX_PHASER_STAGES: usize = 16;
pub const PHASER_POLE_COUNTS: [usize; 6] = [2, 4, 6, 8, 12, 16];

/// Maps a pole selector index (`0..=5`) to `[2, 4, 6, 8, 12, 16]` all-pass stages.
#[inline]
pub fn phaser_pole_count(idx: usize) -> usize {
    PHASER_POLE_COUNTS[idx.min(PHASER_POLE_COUNTS.len() - 1)]
}

/// Maps normalized `0.0..=1.0` to `0.00 Hz .. 10.0 Hz` Phaser LFO rate (quadratic, exact `0.0 Hz` at `0.0`).
#[inline]
pub fn phaser_rate_hz(norm: f32) -> f32 {
    let n = norm.clamp(0.0, 1.0);
    if n <= 1e-4 {
        0.0
    } else {
        10.0 * n * n
    }
}

/// Maps normalized `0.0..=1.0` to `20 Hz .. 10 kHz` Phaser center frequency (log).
#[inline]
pub fn phaser_freq_hz(norm: f32) -> f32 {
    20.0 * 500.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps normalized `0.0..=1.0` to bipolar `-95% .. +95%` Phaser feedback (`0.50` = `0%`).
#[inline]
pub fn phaser_feedback(norm: f32) -> f32 {
    (norm.clamp(0.0, 1.0) * 2.0 - 1.0) * 0.95
}

/// Maps normalized `0.0..=1.0` to `0° .. 180°` Phaser stereo L/R LFO phase offset.
#[inline]
pub fn phaser_phase_deg(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 180.0
}

pub const DELAY_SYNC_LABELS: [&str; 8] = ["1/16", "1/8T", "1/8", "1/8D", "1/4", "1/4D", "1/2", "1/1"];
const DELAY_SYNC_BEATS: [f32; 8] = [0.25, 1.0 / 3.0, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];

pub const CHORUS_SYNC_LABELS: [&str; 8] = ["4/1", "2/1", "1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
const CHORUS_SYNC_BEATS: [f32; 8] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125];

/// Maps normalized `0.0..=1.0` to a `CHORUS_SYNC_LABELS` index (`0..=7`).
#[inline]
pub fn chorus_sync_index(norm: f32) -> usize {
    ((norm.clamp(0.0, 0.9999) * 8.0) as usize).min(7)
}

/// Maps normalized `0.0..=1.0` to `0.00 Hz .. 10.0 Hz` Chorus LFO rate (quadratic, exact `0.0 Hz` at `0.0`).
#[inline]
pub fn chorus_rate_hz(norm: f32) -> f32 {
    let n = norm.clamp(0.0, 1.0);
    if n <= 1e-4 {
        0.0
    } else {
        10.0 * n * n
    }
}

/// Maps normalized `0.0..=1.0` to `0.1 ms .. 20.0 ms` Chorus tap delay (log).
#[inline]
pub fn chorus_delay_ms(norm: f32) -> f32 {
    0.1 * 200.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Inverse of [`chorus_delay_ms`], mapping `0.1 ms .. 20.0 ms` back to normalized `0.0..=1.0`.
#[inline]
pub fn chorus_delay_ms_to_norm(ms: f32) -> f32 {
    (ms.clamp(0.1, 20.0) / 0.1).ln() / 200.0_f32.ln()
}

const COMB_BASE: [usize; 4] = [1116, 1277, 1422, 1617];
const AP_BASE: [usize; 2] = [556, 441];
const STEREO_SPREAD: usize = 29;

use super::{flush_denormal, track_idle};

/// Maps normalized `0.0..=1.0` to `20 Hz .. 2000 Hz`.
#[inline]
pub fn fx_low_cut_hz(norm: f32) -> f32 {
    20.0 * 100.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps normalized `0.0..=1.0` to `500 Hz .. 20_000 Hz`.
#[inline]
pub fn fx_high_cut_hz(norm: f32) -> f32 {
    500.0 * 40.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps normalized `0.0..=1.0` to `0.10 s .. 60.0 s` Reverb RT60 decay time (log).
#[inline]
pub fn reverb_decay_secs(norm: f32) -> f32 {
    0.1 * 600.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Inverse of [`reverb_decay_secs`], mapping `0.10 s .. 60.0 s` back to normalized `0.0..=1.0`.
#[inline]
pub fn reverb_decay_secs_to_norm(secs: f32) -> f32 {
    (secs.clamp(0.1, 60.0) / 0.1).ln() / 600.0_f32.ln()
}

#[inline]
pub fn apply_stereo_width(l: f32, r: f32, width_norm: f32) -> (f32, f32) {
    let side_scale = (width_norm.clamp(0.0, 1.0)) * 2.0;
    let mid = 0.5 * (l + r);
    let side = 0.5 * (l - r) * side_scale;
    (mid + side, mid - side)
}

/// Maps normalized `0.0..=1.0` to `0.02 Hz .. 15.0 Hz` Flanger LFO rate (log).
#[inline]
pub fn flanger_rate_hz(norm: f32) -> f32 {
    0.02 * 750.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps normalized `0.0..=1.0` to `0.1 ms .. 15.0 ms` Flanger center delay (log).
#[inline]
pub fn flanger_delay_ms(norm: f32) -> f32 {
    0.1 * 150.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps normalized `0.0..=1.0` to bipolar `-99% .. +99%` Flanger feedback (`0.50` = `0%`).
#[inline]
pub fn flanger_feedback(norm: f32) -> f32 {
    (norm.clamp(0.0, 1.0) * 2.0 - 1.0) * 0.99
}

/// Maps normalized `0.0..=1.0` to `0° .. 180°` stereo L/R LFO phase offset.
#[inline]
pub fn flanger_phase_deg(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 180.0
}

#[inline]
fn read_hermite(buf: &[f32], write_pos: usize, delay_samples: f32) -> f32 {
    let len = buf.len();
    let d = delay_samples.clamp(1.0, (len - 3) as f32);
    let d_int = d as usize;
    let t = d - d_int as f32;
    let y_m1 = buf[(write_pos + len - (d_int - 1)) % len];
    let y0 = buf[(write_pos + len - d_int) % len];
    let y1 = buf[(write_pos + len - (d_int + 1)) % len];
    let y2 = buf[(write_pos + len - (d_int + 2)) % len];
    let c0 = y0;
    let c1 = 0.5 * (y1 - y_m1);
    let c2 = y_m1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - y_m1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + c0
}

#[inline]
pub(crate) fn flanger_comb_mag(delay_s: f32, fb: f32, freq_hz: f32) -> f32 {
    let theta = -std::f32::consts::TAU * freq_hz * delay_s;
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    // H(w) = 0.5 + 0.5 * z^-d / (1 - fb * z^-d)
    let denom_re = 1.0 - fb * cos_t;
    let denom_im = -fb * sin_t;
    let denom_sq = (denom_re * denom_re + denom_im * denom_im).max(1e-6);
    let tap_re = 0.5 * (cos_t * denom_re + sin_t * denom_im) / denom_sq;
    let tap_im = 0.5 * (sin_t * denom_re - cos_t * denom_im) / denom_sq;
    let re = 0.5 + tap_re;
    let im = tap_im;
    (re * re + im * im).sqrt().clamp(0.0, 4.0)
}

/// Evaluates instantaneous Flanger L/R comb magnitude responses at `freq_hz` for scope display.
pub fn evaluate_flanger_scope_response(
    p: [f32; 4],
    eq: [f32; 4],
    lfo_phase: f32,
    freq_hz: f32,
) -> (f32, f32, f32, f32) {
    let depth = p[1].clamp(0.0, 1.0);
    let center_ms = flanger_delay_ms(p[2]);
    let fb = flanger_feedback(eq[0]);
    let phase_rad = eq[1].clamp(0.0, 1.0) * std::f32::consts::PI;

    let ang_l = lfo_phase * std::f32::consts::TAU;
    let ang_r = ang_l + phase_rad;
    let delay_ms = |ang: f32| (center_ms * 4.0_f32.powf(depth * 0.65 * ang.sin())).clamp(0.08, 19.5);
    let dl = delay_ms(ang_l);
    let dr = delay_ms(ang_r);
    (
        flanger_comb_mag(dl * 0.001, fb, freq_hz),
        flanger_comb_mag(dr * 0.001, fb, freq_hz),
        dl,
        dr,
    )
}

#[inline]
fn read_linear(buf: &[f32], write_pos: usize, delay_samples: f32) -> f32 {
    let len = buf.len();
    let d = delay_samples.clamp(1.0, (len - 2) as f32);
    let d_int = d as usize;
    let frac = d - d_int as f32;
    let idx0 = (write_pos + len - d_int) % len;
    let idx1 = (write_pos + len - (d_int + 1)) % len;
    buf[idx0] + (buf[idx1] - buf[idx0]) * frac
}

/// Shared wet-path HP/LP filter pair (`LOW CUT` + `HIGH CUT`) with coefficient caching.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EqStageStereo {
    hp: [Biquad; 2],
    lp: [Biquad; 2],
    sample_rate: f32,
    last_hp_norm: f32,
    last_lp_norm: f32,
    last_sr: f32,
}

impl EqStageStereo {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            hp: [Biquad::default(); 2],
            lp: [Biquad::default(); 2],
            sample_rate: sample_rate.max(1_000.0),
            last_hp_norm: -1.0,
            last_lp_norm: -1.0,
            last_sr: 0.0,
        }
    }

    pub(crate) fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1_000.0);
        self.last_sr = 0.0;
    }

    pub(crate) fn reset(&mut self) {
        for ch in 0..2 {
            self.hp[ch].reset();
            self.lp[ch].reset();
        }
    }

    #[inline]
    pub(crate) fn process(&mut self, in_l: f32, in_r: f32, low_cut: f32, high_cut: f32) -> (f32, f32) {
        let hp_n = low_cut.clamp(0.0, 1.0);
        let lp_n = high_cut.clamp(0.0, 1.0);
        if (hp_n - self.last_hp_norm).abs() > 1e-4
            || (lp_n - self.last_lp_norm).abs() > 1e-4
            || (self.sample_rate - self.last_sr).abs() > 0.5
        {
            let sr64 = self.sample_rate as f64;
            let hp_hz = fx_low_cut_hz(hp_n).min(self.sample_rate * 0.44) as f64;
            let lp_hz = fx_high_cut_hz(lp_n).min(self.sample_rate * 0.44) as f64;
            let hp_c = BiquadCoeffs::high_pass(sr64, hp_hz, FRAC_1_SQRT_2);
            let lp_c = BiquadCoeffs::low_pass(sr64, lp_hz, FRAC_1_SQRT_2);
            for ch in 0..2 {
                self.hp[ch].set_coeffs(hp_c);
                self.lp[ch].set_coeffs(lp_c);
            }
            self.last_hp_norm = hp_n;
            self.last_lp_norm = lp_n;
            self.last_sr = self.sample_rate;
        }

        let mut l = in_l;
        let mut r = in_r;
        if hp_n > 0.002 {
            l = self.hp[0].process(l);
            r = self.hp[1].process(r);
        }
        if lp_n < 0.998 {
            l = self.lp[0].process(l);
            r = self.lp[1].process(r);
        }
        (flush_denormal(l), flush_denormal(r))
    }
}

/// 4-voice stereo Hermite Chorus (`MAIN` = `RATE, DEPTH, DELAY 1, MIX`, `TONE` = `DELAY 2, FEEDBK, LOW CUT, HIGH CUT`).
pub struct ChorusStereo {
    buf_l: Box<[f32]>,
    buf_r: Box<[f32]>,
    fb_l: f32,
    fb_r: f32,
    eq: EqStageStereo,
    write_pos: usize,
    lfo_phase: f32,
    sample_rate: f32,
    dirty: bool,
    idle_samples: u32,
}

impl ChorusStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            buf_l: vec![0.0; CHORUS_BUF_LEN].into_boxed_slice(),
            buf_r: vec![0.0; CHORUS_BUF_LEN].into_boxed_slice(),
            fb_l: 0.0,
            fb_r: 0.0,
            eq: EqStageStereo::new(sr),
            write_pos: 0,
            lfo_phase: 0.0,
            sample_rate: sr,
            dirty: false,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.eq.set_sample_rate(sr);
    }

    pub fn reset(&mut self) {
        if self.dirty {
            self.buf_l.fill(0.0);
            self.buf_r.fill(0.0);
            self.dirty = false;
        }
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.eq.reset();
        self.write_pos = 0;
        self.lfo_phase = 0.0;
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        sync: bool,
        tempo_bpm: f32,
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r) && !self.dirty {
            return (0.0, 0.0, 0.0);
        }

        let rate_hz = if sync {
            let idx = chorus_sync_index(p[0]);
            let beats = CHORUS_SYNC_BEATS[idx];
            let bpm = if tempo_bpm.is_finite() {
                tempo_bpm.clamp(20.0, 300.0)
            } else {
                120.0
            };
            (bpm / 60.0) / beats
        } else {
            chorus_rate_hz(p[0])
        };
        let depth = p[1].clamp(0.0, 1.0);
        let delay1_ms = chorus_delay_ms(p[2]);
        let mix = p[3].clamp(0.0, 1.0);

        let delay2_ms = chorus_delay_ms(eq[0]);
        let feedback = eq[1].clamp(0.0, 1.0) * 0.95;
        let low_cut = eq[2].clamp(0.0, 1.0);
        let high_cut = eq[3].clamp(0.0, 1.0);

        self.dirty = true;
        self.buf_l[self.write_pos] = fast_tanh((in_l + self.fb_l * feedback) * 0.65) * 1.5;
        self.buf_r[self.write_pos] = fast_tanh((in_r + self.fb_r * feedback) * 0.65) * 1.5;

        self.lfo_phase = (self.lfo_phase + rate_hz / self.sample_rate).fract();
        let angle_l1 = self.lfo_phase * std::f32::consts::TAU;
        let angle_l2 = angle_l1 + std::f32::consts::PI;
        let angle_r1 = angle_l1 + std::f32::consts::FRAC_PI_2;
        let angle_r2 = angle_l1 + std::f32::consts::PI + std::f32::consts::FRAC_PI_2;

        let sr_ms = self.sample_rate * 0.001;
        let swing_ms = depth * 6.0;
        let d_l1 = (delay1_ms + swing_ms * angle_l1.sin()).max(0.05) * sr_ms;
        let d_l2 = (delay2_ms + swing_ms * angle_l2.sin()).max(0.05) * sr_ms;
        let d_r1 = (delay1_ms + swing_ms * angle_r1.sin()).max(0.05) * sr_ms;
        let d_r2 = (delay2_ms + swing_ms * angle_r2.sin()).max(0.05) * sr_ms;

        let v_l1 = read_hermite(&self.buf_l, self.write_pos, d_l1);
        let v_l2 = read_hermite(&self.buf_l, self.write_pos, d_l2);
        let v_r1 = read_hermite(&self.buf_r, self.write_pos, d_r1);
        let v_r2 = read_hermite(&self.buf_r, self.write_pos, d_r2);

        let wet_raw_l = 0.5 * (v_l1 + v_l2);
        let wet_raw_r = 0.5 * (v_r1 + v_r2);
        self.fb_l = flush_denormal(wet_raw_l);
        self.fb_r = flush_denormal(wet_raw_r);

        let (wet_l, wet_r) = self.eq.process(wet_raw_l, wet_raw_r, low_cut, high_cut);

        if wet_raw_l.abs() >= 1e-8
            || wet_raw_r.abs() >= 1e-8
            || wet_l.abs() >= 1e-8
            || wet_r.abs() >= 1e-8
        {
            self.idle_samples = 0;
        } else if self.idle_samples > (CHORUS_BUF_LEN as u32 + 64) {
            self.reset();
            return (0.0, 0.0, 0.0);
        }

        self.write_pos = (self.write_pos + 1) % CHORUS_BUF_LEN;
        let out_l = in_l + (wet_l - in_l) * mix;
        let out_r = in_r + (wet_r - in_r) * mix;
        let activity =
            (0.5 * (angle_l1.sin().abs() + angle_r1.sin().abs()) * mix).clamp(0.0, 1.0);
        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}

#[inline]
pub(crate) fn phaser_coeff(fc: f32, sr: f32) -> f32 {
    let t = (std::f32::consts::PI * fc / sr).clamp(0.005, 1.4).tan();
    (t - 1.0) / (t + 1.0)
}

#[inline]
pub(crate) fn phaser_sample(
    x: f32,
    a: f32,
    fb_gain: f32,
    stages: &mut [f32],
    feedback: &mut f32,
    invert: bool,
) -> f32 {
    let mut u = flush_denormal(x + fb_gain * *feedback);
    for z in stages {
        let y = a * u + *z;
        *z = flush_denormal(u - a * y);
        u = y;
    }
    *feedback = flush_denormal(fast_tanh(u * 0.85) * 1.15);
    if invert { 0.5 * (x - u) } else { 0.5 * (x + u) }
}

/// Selectable-pole (`2..=16`) stereo all-pass Phaser with manual center `FREQ`, `0.00 Hz` rate stop,
/// bipolar resonant feedback, stereo LFO phase offset, and wet `LOW CUT` / `HIGH CUT`.
pub struct PhaserStereo {
    ap_z: [[f32; MAX_PHASER_STAGES]; 2],
    fb_state: [f32; 2],
    eq: EqStageStereo,
    lfo_phase: f32,
    last_poles: usize,
    sample_rate: f32,
    dirty: bool,
    idle_samples: u32,
}

impl PhaserStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            ap_z: [[0.0; MAX_PHASER_STAGES]; 2],
            fb_state: [0.0; 2],
            eq: EqStageStereo::new(sr),
            lfo_phase: 0.0,
            last_poles: MAX_PHASER_STAGES,
            sample_rate: sr,
            dirty: false,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1_000.0);
        self.eq.set_sample_rate(self.sample_rate);
    }

    pub fn reset(&mut self) {
        self.ap_z = [[0.0; MAX_PHASER_STAGES]; 2];
        self.fb_state = [0.0; 2];
        self.eq.reset();
        self.lfo_phase = 0.0;
        self.dirty = false;
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        poles_idx: usize,
        invert: bool,
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r) && !self.dirty {
            return (0.0, 0.0, 0.0);
        }
        self.dirty = true;

        let rate_hz = phaser_rate_hz(p[0]);
        let depth = p[1].clamp(0.0, 1.0);
        let center_hz = phaser_freq_hz(p[2]);
        let mix = p[3].clamp(0.0, 1.0);
        let fb_gain = phaser_feedback(eq[0]);
        let phase_rad = phaser_phase_deg(eq[1]).to_radians();
        let poles = phaser_pole_count(poles_idx);
        if poles < self.last_poles {
            self.ap_z[0][poles..].fill(0.0);
            self.ap_z[1][poles..].fill(0.0);
        }
        self.last_poles = poles;

        let (lfo_l, lfo_r) = if rate_hz == 0.0 {
            self.lfo_phase = 0.0;
            (0.0_f32, phase_rad.sin())
        } else {
            self.lfo_phase = (self.lfo_phase + rate_hz / self.sample_rate).fract();
            let ang = self.lfo_phase * std::f32::consts::TAU;
            (ang.sin(), (ang + phase_rad).sin())
        };

        let sr = self.sample_rate;
        let fc_to_ap = |lfo_bipolar: f32| -> f32 {
            let fc = (center_hz * 2.0_f32.powf(lfo_bipolar * depth * 3.5)).clamp(20.0, sr * 0.42);
            phaser_coeff(fc, sr)
        };
        let coeffs = [fc_to_ap(lfo_l), fc_to_ap(lfo_r)];

        let mut phased = [0.0_f32; 2];
        for (ch, &x) in [in_l, in_r].iter().enumerate() {
            let a = coeffs[ch];
            phased[ch] = phaser_sample(
                x,
                a,
                fb_gain,
                &mut self.ap_z[ch][..poles],
                &mut self.fb_state[ch],
                invert,
            );
        }

        let (wet_l, wet_r) = self.eq.process(phased[0], phased[1], eq[2], eq[3]);
        if wet_l.abs() >= 1e-8
            || wet_r.abs() >= 1e-8
            || self.fb_state[0].abs() >= 1e-8
            || self.fb_state[1].abs() >= 1e-8
        {
            self.idle_samples = 0;
        } else if self.idle_samples > 4096 {
            self.reset();
            return (0.0, 0.0, 0.0);
        }

        let out_l = flush_denormal(in_l + (wet_l - in_l) * mix);
        let out_r = flush_denormal(in_r + (wet_r - in_r) * mix);
        let activity = if rate_hz == 0.0 {
            (depth * mix * 0.5).clamp(0.0, 1.0)
        } else {
            (0.5 * (lfo_l.abs() + lfo_r.abs()) * depth * mix).clamp(0.0, 1.0)
        };
        (out_l, out_r, activity)
    }
}

/// Tempo-synced stereo Delay (`MAIN` = `TIME, FEEDBK, MOD, MIX`, `EQ` = `LOW CUT, HIGH CUT, PING-PONG, WIDTH`).
pub struct DelayStereo {
    buf_l: Box<[f32]>,
    buf_r: Box<[f32]>,
    eq: EqStageStereo,
    write_pos: usize,
    smooth_delay: f32,
    lfo_phase: f32,
    sample_rate: f32,
    dirty: bool,
    idle_samples: u32,
}

impl DelayStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        let init_delay = (sr * 0.375).min((MAX_DELAY_SAMPLES - 4) as f32);
        Self {
            buf_l: vec![0.0; MAX_DELAY_SAMPLES].into_boxed_slice(),
            buf_r: vec![0.0; MAX_DELAY_SAMPLES].into_boxed_slice(),
            eq: EqStageStereo::new(sr),
            write_pos: 0,
            smooth_delay: init_delay,
            lfo_phase: 0.0,
            sample_rate: sr,
            dirty: false,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.eq.set_sample_rate(sr);
    }

    pub fn reset(&mut self) {
        if self.dirty {
            self.buf_l.fill(0.0);
            self.buf_r.fill(0.0);
            self.dirty = false;
        }
        self.eq.reset();
        self.write_pos = 0;
        self.lfo_phase = 0.0;
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn sync_index(p0: f32) -> usize {
        ((p0.clamp(0.0, 0.9999) * 8.0) as usize).min(7)
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        tempo_bpm: f32,
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r) && !self.dirty {
            return (0.0, 0.0, 0.0);
        }

        let idx = Self::sync_index(p[0]);
        let beats = DELAY_SYNC_BEATS[idx];
        let bpm = tempo_bpm.clamp(20.0, 300.0);
        let target_samples = ((60.0 / bpm) * beats * self.sample_rate)
            .clamp(16.0, (MAX_DELAY_SAMPLES - 64) as f32);

        let slew = 1.0 - (-1.0 / (0.025 * self.sample_rate)).exp();
        self.smooth_delay += slew * (target_samples - self.smooth_delay);

        let feedback = (p[1].clamp(0.0, 1.0) * 0.94).min(0.94);
        let mod_amt = p[2].clamp(0.0, 1.0);
        let mix = p[3].clamp(0.0, 1.0);

        let low_cut = eq[0].clamp(0.0, 1.0);
        let high_cut = eq[1].clamp(0.0, 1.0);
        let ping_pong = eq[2].clamp(0.0, 1.0);
        let width = eq[3].clamp(0.0, 1.0);

        // Tape/BBD delay time modulation
        self.lfo_phase = (self.lfo_phase + 0.65 / self.sample_rate).fract();
        let mod_samples = mod_amt * (0.0025 * self.sample_rate);
        let d_l = (self.smooth_delay + mod_samples * (self.lfo_phase * std::f32::consts::TAU).sin())
            .clamp(4.0, (MAX_DELAY_SAMPLES - 4) as f32);
        let d_r = (self.smooth_delay * (1.0 - 0.008 * (1.0 - ping_pong))
            + mod_samples * (self.lfo_phase * std::f32::consts::TAU).cos())
        .clamp(4.0, (MAX_DELAY_SAMPLES - 4) as f32);

        let raw_tap_l = read_linear(&self.buf_l, self.write_pos, d_l);
        let raw_tap_r = read_linear(&self.buf_r, self.write_pos, d_r);
        let (tap_l, tap_r) = self.eq.process(raw_tap_l, raw_tap_r, low_cut, high_cut);

        if self.idle_samples > (MAX_DELAY_SAMPLES as u32)
            && raw_tap_l.abs() < 1e-8
            && raw_tap_r.abs() < 1e-8
            && tap_l.abs() < 1e-8
            && tap_r.abs() < 1e-8
        {
            self.reset();
            return (0.0, 0.0, 0.0);
        }

        // Cross-feedback & input injection for Ping-Pong mode
        let in_to_l = in_l * (1.0 - 0.5 * ping_pong) + in_r * (0.5 * ping_pong);
        let in_to_r = in_r * (1.0 - ping_pong);
        let fb_src_l = tap_l * (1.0 - ping_pong) + tap_r * ping_pong;
        let fb_src_r = tap_r * (1.0 - ping_pong) + tap_l * ping_pong;

        let fb_l = fast_tanh((in_to_l + fb_src_l * feedback + tap_r * (feedback * 0.08 * (1.0 - ping_pong))) * 0.5) * 2.0;
        let fb_r = fast_tanh((in_to_r + fb_src_r * feedback + tap_l * (feedback * 0.08 * (1.0 - ping_pong))) * 0.5) * 2.0;

        self.dirty = true;
        self.buf_l[self.write_pos] = fb_l;
        self.buf_r[self.write_pos] = fb_r;
        self.write_pos = (self.write_pos + 1) % MAX_DELAY_SAMPLES;

        let (wide_l, wide_r) = apply_stereo_width(tap_l, tap_r, width);
        let out_l = in_l + wide_l * mix;
        let out_r = in_r + wide_r * mix;
        let activity = (wide_l.abs().max(wide_r.abs()) * mix).clamp(0.0, 1.0);
        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}

const COMB_LFO_RATES_HZ: [f32; 4] = [0.47, 0.61, 0.79, 0.97];

/// Stereo algorithmic Reverb (`MAIN` = `DECAY, SIZE, DAMP, MIX`, `TANK` = `DIFFUSE, MOD, LO DAMP, HI DAMP`,
/// `EQ` = `LOW CUT, HIGH CUT, PRE-DLY, WIDTH`, plus `FREEZE`).
pub struct ReverbStereo {
    pre_buf_l: Box<[f32]>,
    pre_buf_r: Box<[f32]>,
    pre_write: usize,
    comb_l: [Box<[f32]>; 4],
    comb_r: [Box<[f32]>; 4],
    comb_pos_l: [usize; 4],
    comb_pos_r: [usize; 4],
    comb_damp_l: [f32; 4],
    comb_damp_r: [f32; 4],
    comb_lo_l: [f32; 4],
    comb_lo_r: [f32; 4],
    lfo_phase: [f32; 4],
    ap_l: [Box<[f32]>; 2],
    ap_r: [Box<[f32]>; 2],
    ap_pos_l: [usize; 2],
    ap_pos_r: [usize; 2],
    eq: EqStageStereo,
    sample_rate: f32,
    dirty: bool,
    idle_samples: u32,
}

impl ReverbStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            pre_buf_l: vec![0.0; REVERB_PREDELAY_LEN].into_boxed_slice(),
            pre_buf_r: vec![0.0; REVERB_PREDELAY_LEN].into_boxed_slice(),
            pre_write: 0,
            comb_l: std::array::from_fn(|_| vec![0.0; REVERB_COMB_LEN].into_boxed_slice()),
            comb_r: std::array::from_fn(|_| vec![0.0; REVERB_COMB_LEN].into_boxed_slice()),
            comb_pos_l: [0; 4],
            comb_pos_r: [0; 4],
            comb_damp_l: [0.0; 4],
            comb_damp_r: [0.0; 4],
            comb_lo_l: [0.0; 4],
            comb_lo_r: [0.0; 4],
            lfo_phase: [0.0, 0.25, 0.5, 0.75],
            ap_l: std::array::from_fn(|_| vec![0.0; REVERB_AP_LEN].into_boxed_slice()),
            ap_r: std::array::from_fn(|_| vec![0.0; REVERB_AP_LEN].into_boxed_slice()),
            ap_pos_l: [0; 2],
            ap_pos_r: [0; 2],
            eq: EqStageStereo::new(sr),
            sample_rate: sr,
            dirty: false,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.eq.set_sample_rate(sr);
    }

    pub fn reset(&mut self) {
        if self.dirty {
            self.pre_buf_l.fill(0.0);
            self.pre_buf_r.fill(0.0);
            for i in 0..4 {
                self.comb_l[i].fill(0.0);
                self.comb_r[i].fill(0.0);
            }
            for i in 0..2 {
                self.ap_l[i].fill(0.0);
                self.ap_r[i].fill(0.0);
            }
            self.dirty = false;
        }
        self.eq.reset();
        self.pre_write = 0;
        self.comb_pos_l = [0; 4];
        self.comb_pos_r = [0; 4];
        self.comb_damp_l = [0.0; 4];
        self.comb_damp_r = [0.0; 4];
        self.comb_lo_l = [0.0; 4];
        self.comb_lo_r = [0.0; 4];
        self.lfo_phase = [0.0, 0.25, 0.5, 0.75];
        self.ap_pos_l = [0; 2];
        self.ap_pos_r = [0; 2];
        self.idle_samples = 1024;
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn comb_tick(
        buf: &mut [f32],
        pos: &mut usize,
        delay_samples: f32,
        input: f32,
        feedback: f32,
        hi_damp_coeff: f32,
        lo_coeff: f32,
        lo_leak: f32,
        filter_store: &mut f32,
        lo_store: &mut f32,
    ) -> f32 {
        let write = *pos % REVERB_COMB_LEN;
        let out = read_hermite(buf, write, delay_samples);
        let hi_damped = if hi_damp_coeff <= 0.0 {
            out
        } else {
            *filter_store = flush_denormal(out * (1.0 - hi_damp_coeff) + *filter_store * hi_damp_coeff);
            *filter_store
        };
        let lo_damped = if lo_leak <= 0.0 {
            hi_damped
        } else {
            *lo_store = flush_denormal(*lo_store + lo_coeff * (hi_damped - *lo_store));
            hi_damped - *lo_store * lo_leak
        };
        buf[write] = flush_denormal(input + lo_damped * feedback);
        *pos = (write + 1) % REVERB_COMB_LEN;
        out
    }

    #[inline]
    fn ap_tick(buf: &mut [f32], pos: &mut usize, len: usize, input: f32, ap_g: f32) -> f32 {
        let cur = *pos % len;
        let buf_out = buf[cur];
        let v = input + buf_out * ap_g;
        buf[cur] = flush_denormal(v);
        let y = buf_out - ap_g * v;
        *pos = (cur + 1) % len;
        y
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        tank: [f32; 4],
        freeze: bool,
    ) -> (f32, f32, f32) {
        if !freeze && track_idle(&mut self.idle_samples, in_l, in_r) && !self.dirty {
            return (0.0, 0.0, 0.0);
        }

        let rt60_s = reverb_decay_secs(p[0]);
        let size = 0.35 + p[1].clamp(0.0, 1.0) * 1.30;
        let damp_master = p[2].clamp(0.0, 1.0);
        let mix = p[3].clamp(0.0, 1.0);

        let low_cut = eq[0].clamp(0.0, 1.0);
        let high_cut = eq[1].clamp(0.0, 1.0);
        let predelay_s = eq[2].clamp(0.0, 1.0) * 0.250;
        let width = eq[3].clamp(0.0, 1.0);

        let diffuse = tank[0].clamp(0.0, 1.0);
        let mod_amt = tank[1].clamp(0.0, 1.0);
        let lo_damp = tank[2].clamp(0.0, 1.0);
        let hi_damp_hz = fx_high_cut_hz(tank[3]).min(self.sample_rate * 0.44);

        let ap_g = 0.15 + diffuse * 0.57;
        let hi_damp_coeff = if freeze {
            0.0
        } else {
            let g_lp = (-std::f32::consts::TAU * hi_damp_hz / self.sample_rate).exp();
            (g_lp * damp_master).clamp(0.0, 0.995)
        };
        let lo_coeff = 1.0 - (-std::f32::consts::TAU * 200.0 / self.sample_rate).exp();
        let lo_leak = if freeze { 0.0 } else { lo_damp * 0.50 };

        self.dirty = true;

        self.pre_buf_l[self.pre_write] = in_l;
        self.pre_buf_r[self.pre_write] = in_r;
        let delay_samples = (predelay_s * self.sample_rate).round() as usize;
        let (feed_l, feed_r) = if delay_samples <= 1 {
            (in_l, in_r)
        } else {
            let d = delay_samples.min(REVERB_PREDELAY_LEN - 2);
            let rd = (self.pre_write + REVERB_PREDELAY_LEN - d) % REVERB_PREDELAY_LEN;
            (self.pre_buf_l[rd], self.pre_buf_r[rd])
        };
        self.pre_write = (self.pre_write + 1) % REVERB_PREDELAY_LEN;

        let mono_in = if freeze { 0.0 } else { (feed_l + feed_r) * 0.06 };
        let sr_scale = (self.sample_rate / 44_100.0).clamp(0.5, 2.2);
        let mod_depth_samples = mod_amt * 14.0 * sr_scale;

        let mut wet_l = 0.0_f32;
        let mut wet_r = 0.0_f32;
        for i in 0..4 {
            self.lfo_phase[i] =
                (self.lfo_phase[i] + COMB_LFO_RATES_HZ[i] / self.sample_rate).fract();
            let angle = self.lfo_phase[i] * std::f32::consts::TAU;
            let lfo_l = angle.sin();
            let lfo_r = angle.cos();

            let base_l = (COMB_BASE[i] as f32 * size * sr_scale)
                .clamp(64.0, (REVERB_COMB_LEN - 64) as f32);
            let base_r = (((COMB_BASE[i] + STEREO_SPREAD) as f32) * size * sr_scale)
                .clamp(64.0, (REVERB_COMB_LEN - 64) as f32);

            let g_l = if freeze {
                1.0
            } else {
                let delay_s_l = base_l / self.sample_rate;
                10.0_f32.powf(-3.0 * delay_s_l / rt60_s).clamp(0.0, 0.9995)
            };
            let g_r = if freeze {
                1.0
            } else {
                let delay_s_r = base_r / self.sample_rate;
                10.0_f32.powf(-3.0 * delay_s_r / rt60_s).clamp(0.0, 0.9995)
            };

            let d_l = (base_l + lfo_l * mod_depth_samples).clamp(16.0, (REVERB_COMB_LEN - 4) as f32);
            let d_r = (base_r + lfo_r * mod_depth_samples).clamp(16.0, (REVERB_COMB_LEN - 4) as f32);

            wet_l += Self::comb_tick(
                &mut self.comb_l[i],
                &mut self.comb_pos_l[i],
                d_l,
                mono_in,
                g_l,
                hi_damp_coeff,
                lo_coeff,
                lo_leak,
                &mut self.comb_damp_l[i],
                &mut self.comb_lo_l[i],
            );
            wet_r += Self::comb_tick(
                &mut self.comb_r[i],
                &mut self.comb_pos_r[i],
                d_r,
                mono_in,
                g_r,
                hi_damp_coeff,
                lo_coeff,
                lo_leak,
                &mut self.comb_damp_r[i],
                &mut self.comb_lo_r[i],
            );
        }

        for i in 0..2 {
            let ap_len_l = ((AP_BASE[i] as f32 * sr_scale) as usize).clamp(32, REVERB_AP_LEN - 1);
            let ap_len_r = (((AP_BASE[i] + STEREO_SPREAD) as f32 * sr_scale) as usize)
                .clamp(32, REVERB_AP_LEN - 1);
            wet_l = Self::ap_tick(&mut self.ap_l[i], &mut self.ap_pos_l[i], ap_len_l, wet_l, ap_g);
            wet_r = Self::ap_tick(&mut self.ap_r[i], &mut self.ap_pos_r[i], ap_len_r, wet_r, ap_g);
        }

        let base_l = (wet_l * 0.85 + wet_r * 0.15) * 1.4;
        let base_r = (wet_r * 0.85 + wet_l * 0.15) * 1.4;
        let (eq_l, eq_r) = self.eq.process(base_l, base_r, low_cut, high_cut);
        let (stereo_l, stereo_r) = apply_stereo_width(eq_l, eq_r, width);

        if !freeze
            && self.idle_samples > (REVERB_COMB_LEN as u32 * 4 + REVERB_PREDELAY_LEN as u32)
            && stereo_l.abs() < 1e-8
            && stereo_r.abs() < 1e-8
        {
            self.reset();
            return (0.0, 0.0, 0.0);
        }

        let out_l = in_l + (stereo_l - in_l) * mix;
        let out_r = in_r + (stereo_r - in_r) * mix;
        let activity = (stereo_l.abs().max(stereo_r.abs()) * mix).clamp(0.0, 1.0);
        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}

/// High-precision cubic Hermite stereo Flanger (`MAIN` = `RATE, DEPTH, DELAY, MIX`,
/// `MOD` = `FEEDBK, PHASE, LOW CUT, TONE`).
pub struct FlangerStereo {
    buf_l: Box<[f32]>,
    buf_r: Box<[f32]>,
    fb_l: f32,
    fb_r: f32,
    eq: EqStageStereo,
    write_pos: usize,
    lfo_phase: f32,
    sample_rate: f32,
    dirty: bool,
    idle_samples: u32,
}

impl FlangerStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            buf_l: vec![0.0; MAX_FLANGE_SAMPLES].into_boxed_slice(),
            buf_r: vec![0.0; MAX_FLANGE_SAMPLES].into_boxed_slice(),
            fb_l: 0.0,
            fb_r: 0.0,
            eq: EqStageStereo::new(sr),
            write_pos: 0,
            lfo_phase: 0.0,
            sample_rate: sr,
            dirty: false,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.eq.set_sample_rate(sr);
    }

    pub fn reset(&mut self) {
        if self.dirty {
            self.buf_l.fill(0.0);
            self.buf_r.fill(0.0);
            self.dirty = false;
        }
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.eq.reset();
        self.write_pos = 0;
        self.lfo_phase = 0.0;
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r) {
            if !self.dirty {
                return (0.0, 0.0, 0.0);
            }
            if self.idle_samples > (MAX_FLANGE_SAMPLES as u32 + 64) {
                self.reset();
                return (0.0, 0.0, 0.0);
            }
        }

        let rate_hz = flanger_rate_hz(p[0]);
        let depth = p[1].clamp(0.0, 1.0);
        let center_ms = flanger_delay_ms(p[2]);
        let mix = p[3].clamp(0.0, 1.0);

        let fb = flanger_feedback(eq[0]);
        let phase_rad = eq[1].clamp(0.0, 1.0) * std::f32::consts::PI;
        let low_cut = eq[2].clamp(0.0, 1.0);
        let tone = eq[3].clamp(0.0, 1.0);

        self.dirty = true;

        self.lfo_phase = (self.lfo_phase + rate_hz / self.sample_rate).fract();
        let ang_l = self.lfo_phase * std::f32::consts::TAU;
        let ang_r = ang_l + phase_rad;

        let sr_ms = self.sample_rate * 0.001;
        let max_d = (MAX_FLANGE_SAMPLES - 4) as f32;
        let d_ms_l = (center_ms * 4.0_f32.powf(depth * 0.65 * ang_l.sin())).clamp(0.08, 19.5);
        let d_ms_r = (center_ms * 4.0_f32.powf(depth * 0.65 * ang_r.sin())).clamp(0.08, 19.5);
        let d_samp_l = (d_ms_l * sr_ms).clamp(1.0, max_d);
        let d_samp_r = (d_ms_r * sr_ms).clamp(1.0, max_d);

        // Soft-limit feedback injection so +-99% feedback sweeps stay bounded and musical
        let in_fb_l = fast_tanh((in_l + self.fb_l * fb) * 0.72) * 1.38;
        let in_fb_r = fast_tanh((in_r + self.fb_r * fb) * 0.72) * 1.38;

        let tap_l = read_hermite(&self.buf_l, self.write_pos, d_samp_l);
        let tap_r = read_hermite(&self.buf_r, self.write_pos, d_samp_r);
        let (flt_l, flt_r) = self.eq.process(tap_l, tap_r, low_cut, tone);

        self.buf_l[self.write_pos] = flush_denormal(in_fb_l);
        self.buf_r[self.write_pos] = flush_denormal(in_fb_r);
        self.fb_l = flush_denormal(flt_l);
        self.fb_r = flush_denormal(flt_r);
        self.write_pos = (self.write_pos + 1) % MAX_FLANGE_SAMPLES;

        let flanged_l = 0.5 * (in_l + flt_l);
        let flanged_r = 0.5 * (in_r + flt_r);
        let out_l = in_l + (flanged_l - in_l) * mix;
        let out_r = in_r + (flanged_r - in_r) * mix;
        let activity =
            (0.5 * (ang_l.sin().abs() + ang_r.sin().abs()) * mix * (0.35 + 0.65 * fb.abs()))
                .clamp(0.0, 1.0);
        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chorus_four_voice_zero_hz_depth_zero_and_bpm_sync() {
        assert_eq!(chorus_rate_hz(0.0), 0.0);
        assert!((chorus_rate_hz(1.0) - 10.0).abs() < 1e-5);
        for norm in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let ms = chorus_delay_ms(norm);
            assert!((chorus_delay_ms_to_norm(ms) - norm).abs() < 1e-5);
        }

        // Static 0.0 Hz with depth > 0 produces static stereo offset (l != r on mono input)
        let mut ch = ChorusStereo::new(44_100.0);
        let p_zero_hz = [0.0, 0.6, 0.75, 1.0];
        let eq_def = [0.83, 0.0, 0.0, 1.0];
        let mut diff_lr = 0.0_f32;
        for i in 0..2048 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            let (l, r, _act) = ch.process(x, x, p_zero_hz, eq_def, false, 120.0);
            assert!(l.is_finite() && r.is_finite());
            if i > 1024 {
                diff_lr += (l - r).abs();
            }
        }
        assert!(diff_lr > 1e-3, "0 Hz with depth > 0 should keep quadrature stereo tap offset");

        // Depth = 0.0 locks L/R taps identically on mono input (zero modulation)
        ch.reset();
        let p_depth_zero = [0.5, 0.0, 0.75, 1.0];
        for i in 0..2048 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            let (l, r, _act) = ch.process(x, x, p_depth_zero, eq_def, false, 120.0);
            assert!(
                (l - r).abs() < 1e-5,
                "depth = 0.0 should produce identical L/R on mono input"
            );
        }

        // BPM sync mode runs cleanly across divisions
        ch.reset();
        let p_sync = [0.68, 0.5, 0.75, 1.0]; // 1/8
        let mut energy = 0.0_f32;
        for i in 0..2048 {
            let x = (i as f32 * 0.04).sin() * 0.4;
            let (l, r, act) = ch.process(x, x, p_sync, [0.83, 0.4, 0.1, 0.9], true, 140.0);
            assert!(l.is_finite() && r.is_finite() && act.is_finite());
            energy += l * l + r * r;
        }
        assert!(energy > 1.0);

        // NaN tempo_bpm falls back to 120 BPM without poisoning lfo_phase
        let (l_nan, r_nan, act_nan) =
            ch.process(0.25, -0.25, p_sync, [0.83, 0.4, 0.1, 0.9], true, f32::NAN);
        assert!(l_nan.is_finite() && r_nan.is_finite() && act_nan.is_finite());

        // High-feedback (95%) 20 ms chorus tail rings cleanly past CHORUS_BUF_LEN + 64 silent samples
        ch.reset();
        let p_tail = [0.0, 0.0, 1.0, 1.0]; // 0 Hz, 0% depth, 20 ms delay, 100% mix
        let eq_tail = [1.0, 1.0, 0.0, 1.0]; // 20 ms delay2, 95% feedback
        let _ = ch.process(1.0, 1.0, p_tail, eq_tail, false, 120.0);
        let mut tail_energy_after_idle_window = 0.0_f32;
        for i in 0..(CHORUS_BUF_LEN + 2048) {
            let (l, r, _act) = ch.process(0.0, 0.0, p_tail, eq_tail, false, 120.0);
            assert!(l.is_finite() && r.is_finite());
            if i > CHORUS_BUF_LEN + 128 {
                tail_energy_after_idle_window += l * l + r * r;
            }
        }
        assert!(
            tail_energy_after_idle_window > 1e-3,
            "high-feedback chorus tail should not be hard-cut at CHORUS_BUF_LEN + 64"
        );

        // 192 kHz max delay (20 ms + 6 ms = 26 ms = 4,992 samples) fits in CHORUS_BUF_LEN
        let mut ch192 = ChorusStereo::new(192_000.0);
        let p_192 = [0.0, 1.0, 1.0, 1.0]; // 20 ms + 6 ms * sin(90°) = 26 ms on R1
        let _ = ch192.process(1.0, 1.0, p_192, [1.0, 0.0, 0.0, 1.0], false, 120.0);
        let target_sample = (0.026 * 192_000.0_f32).round() as usize;
        let mut peak_around_26ms = 0.0_f32;
        for i in 1..=(target_sample + 32) {
            let (_l, r, _act) = ch192.process(0.0, 0.0, p_192, [1.0, 0.0, 0.0, 1.0], false, 120.0);
            if i >= target_sample - 4 && i <= target_sample + 4 {
                peak_around_26ms = peak_around_26ms.max(r.abs());
            }
        }
        assert!(
            peak_around_26ms > 0.2,
            "26 ms tap at 192 kHz should not be clipped by CHORUS_BUF_LEN"
        );
    }
}
