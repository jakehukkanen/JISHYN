//! Dynamics and waveshaping FX processors (`OTT`, `Distortion`, `Clipper`).
//! Zero audio-thread heap allocations; uses pre-allocated biquad crossovers & 4x oversamplers.

use crate::adaa::TanhAdaa2;
use crate::oversample::{Biquad, BiquadCoeffs, Oversampler4x};
use crate::waveshaper::{DistortionMode, shape_sample};

use super::{
    butterworth_allpass_coeffs, butterworth_hp_coeffs, butterworth_lp_coeffs, flush_denormal,
    track_idle,
};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Lr4BandFilter {
    lp1: Biquad,
    lp2: Biquad,
    hp1: Biquad,
    hp2: Biquad,
}

impl Lr4BandFilter {
    pub(crate) fn set_freq(&mut self, sample_rate: f64, freq_hz: f64) {
        let lp = butterworth_lp_coeffs(sample_rate, freq_hz);
        let hp = butterworth_hp_coeffs(sample_rate, freq_hz);
        self.lp1.set_coeffs(lp);
        self.lp2.set_coeffs(lp);
        self.hp1.set_coeffs(hp);
        self.hp2.set_coeffs(hp);
    }

    pub(crate) fn reset(&mut self) {
        self.lp1.reset();
        self.lp2.reset();
        self.hp1.reset();
        self.hp2.reset();
    }

    #[inline]
    pub(crate) fn split(&mut self, x: f32) -> (f32, f32) {
        let low = self.lp2.process(self.lp1.process(x));
        let high = self.hp2.process(self.hp1.process(x));
        (low, high)
    }
}

/// OTT time scale multiplier (`0.10x..10.00x`, `0.50 -> 1.00x`).
#[inline]
pub fn ott_time_scale(norm: f32) -> f32 {
    0.10 * 100.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Inverse of [`ott_time_scale`].
#[inline]
pub fn ott_time_scale_to_norm(scale: f32) -> f32 {
    ((scale.clamp(0.10, 10.0) / 0.10).log10() * 0.5).clamp(0.0, 1.0)
}

/// OTT bipolar gain mapping (`-18.0..+18.0 dB`, `0.50 -> 0.0 dB`), shared by
/// `IN GAIN`, `OUT GN`, and `LOW` / `MID` / `HIGH` band trims.
#[inline]
pub fn ott_gain_db(norm: f32) -> f32 {
    -18.0 + norm.clamp(0.0, 1.0) * 36.0
}

/// OTT upward/downward compression depth percentage (`0%..200%`, `0.50 -> 100%`).
#[inline]
pub fn ott_comp_depth_pct(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 200.0
}

#[inline]
fn ott_soft_over(x: f32, knee_db: f32) -> f32 {
    let hk = 0.5 * knee_db;
    if x <= -hk {
        0.0
    } else if x >= hk {
        x
    } else {
        let t = x + hk;
        (t * t) / (2.0 * knee_db)
    }
}

const OTT_KNEE_DB: f32 = 6.0;
/// 2 ln(100) gives 99.99% power settling over the specified time.
const OTT_TIME_DIV: f32 = 9.210_34;
const OTT_MAX_UPWARD_BOOST_DB: f32 = 36.0;
/// Power floor below which the detector is treated as silent (`-120 dB`).
const OTT_DET_FLOOR_POW: f32 = 1e-12;
/// Stereo-linked power envelope with separate attack and release times.
#[derive(Debug, Clone, Copy)]
struct OttBandComp {
    env_pow: f32,
    gain_db: f32,
    pre_in_lin: f32,
    up_thresh_db: f32,
    up_slope: f32,
    down_thresh_db: f32,
    down_slope: f32,
    base_makeup_db: f32,
    base_atk_s: f32,
    base_rel_s: f32,
}

impl OttBandComp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        pre_in_db: f32,
        up_thresh_db: f32,
        up_slope: f32,
        down_thresh_db: f32,
        down_slope: f32,
        base_makeup_db: f32,
        base_atk_s: f32,
        base_rel_s: f32,
    ) -> Self {
        Self {
            env_pow: 0.0,
            gain_db: 0.0,
            pre_in_lin: 10.0_f32.powf(pre_in_db * 0.05),
            up_thresh_db,
            up_slope,
            down_thresh_db,
            down_slope,
            base_makeup_db,
            base_atk_s,
            base_rel_s,
        }
    }

    fn reset(&mut self) {
        self.env_pow = 0.0;
        self.gain_db = 0.0;
    }

    #[inline]
    fn is_idle(&self) -> bool {
        self.env_pow < OTT_DET_FLOOR_POW && self.gain_db.abs() < 1e-3
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_band(
        &mut self,
        raw_l: f32,
        raw_r: f32,
        delayed: (f32, f32),
        atk_c: f32,
        rel_c: f32,
        up_scale: f32,
        down_scale: f32,
        trim_db: f32,
    ) -> (f32, f32, f32, f32) {
        let bl = raw_l * self.pre_in_lin;
        let br = raw_r * self.pre_in_lin;

        let power = 0.5 * (bl * bl + br * br);
        let coeff = if power > self.env_pow { atk_c } else { rel_c };
        self.env_pow = flush_denormal((self.env_pow + coeff * (power - self.env_pow)).max(0.0));
        self.gain_db = if self.env_pow > OTT_DET_FLOOR_POW {
            let det_db = 10.0 * self.env_pow.log10();
            let gate = ((det_db + 108.0) / 12.0).clamp(0.0, 1.0);
            let boost_db =
                (ott_soft_over(self.up_thresh_db - det_db, OTT_KNEE_DB) * self.up_slope * up_scale)
                    .min(OTT_MAX_UPWARD_BOOST_DB)
                    * gate;
            let cut_db = ott_soft_over(det_db - self.down_thresh_db, OTT_KNEE_DB)
                * self.down_slope
                * down_scale;
            flush_denormal(boost_db - cut_db)
        } else {
            0.0
        };

        let total_db = self.gain_db + self.base_makeup_db + trim_db;
        let gain_lin = 10.0_f32.powf(total_db * 0.05);
        let activity = (self.gain_db.abs() / 24.0).clamp(0.0, 1.0);
        (
            delayed.0 * self.pre_in_lin * gain_lin,
            delayed.1 * self.pre_in_lin * gain_lin,
            self.gain_db,
            activity,
        )
    }
}

const MAX_OTT_LOOKAHEAD_SAMPLES: usize = 1024;

#[inline]
pub fn ott_lookahead_ms(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 5.0
}

#[inline]
pub fn ott_lookahead_samples(sample_rate: f32, norm: f32) -> u32 {
    (ott_lookahead_ms(norm) * 0.001 * sample_rate.max(1_000.0))
        .round()
        .clamp(0.0, (MAX_OTT_LOOKAHEAD_SAMPLES - 1) as f32) as u32
}

/// 3-band OTT compressor (88.3 Hz & 2500 Hz LR4 phase-coherent crossover).
pub struct OttStereo {
    delay: Box<[[f32; 6]]>,
    write_idx: usize,
    low_split: [Lr4BandFilter; 2],
    high_split: [Lr4BandFilter; 2],
    low_ap: [Biquad; 2],
    bands: [OttBandComp; 3],
    last_time_scale: f32,
    atk_c: [f32; 3],
    rel_c: [f32; 3],
    last_band_deltas: [f32; 3],
    sample_rate: f32,
    idle_samples: u32,
}

impl OttStereo {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            delay: vec![[0.0; 6]; MAX_OTT_LOOKAHEAD_SAMPLES].into_boxed_slice(),
            write_idx: 0,
            low_split: [Lr4BandFilter::default(); 2],
            high_split: [Lr4BandFilter::default(); 2],
            low_ap: [Biquad::default(); 2],
            // Thresholds sit +2 dB above the old RMS-detector fit because the
            // power-attack detector reads between a sine's RMS and peak power.
            bands: [
                // Low (< 88.3 Hz)
                OttBandComp::new(5.2, -40.8, 0.76, -33.8, 0.985, 10.3, 0.0478, 0.282),
                // Mid (88.3 - 2500 Hz)
                OttBandComp::new(5.7, -41.8, 0.76, -30.2, 0.985, 5.7, 0.0224, 0.282),
                // High (> 2500 Hz)
                OttBandComp::new(5.2, -40.8, 0.76, -35.5, 1.000, 10.3, 0.0135, 0.132),
            ],
            last_time_scale: -1.0,
            atk_c: [0.0; 3],
            rel_c: [0.0; 3],
            last_band_deltas: [0.0; 3],
            sample_rate: 44_100.0,
            idle_samples: 1024,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    #[inline]
    fn update_time_coeffs(&mut self, time_scale: f32) {
        let sr = self.sample_rate.max(1_000.0);
        for (i, band) in self.bands.iter().enumerate() {
            self.atk_c[i] = 1.0 - (-OTT_TIME_DIV / (band.base_atk_s * time_scale * sr)).exp();
            self.rel_c[i] = 1.0 - (-OTT_TIME_DIV / (band.base_rel_s * time_scale * sr)).exp();
        }
        self.last_time_scale = time_scale;
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0) as f64;
        self.sample_rate = sr as f32;
        self.update_time_coeffs(if self.last_time_scale > 0.0 {
            self.last_time_scale
        } else {
            1.0
        });
        let ap_high = butterworth_allpass_coeffs(sr, 2500.0);
        for ch in 0..2 {
            self.low_split[ch].set_freq(sr, 88.3);
            self.high_split[ch].set_freq(sr, 2500.0);
            self.low_ap[ch].set_coeffs(ap_high);
        }
    }

    pub fn reset(&mut self) {
        for ch in 0..2 {
            self.low_split[ch].reset();
            self.high_split[ch].reset();
            self.low_ap[ch].reset();
        }
        for band in &mut self.bands {
            band.reset();
        }
        self.delay.fill([0.0; 6]);
        self.write_idx = 0;
        self.last_band_deltas = [0.0; 3];
        self.idle_samples = 1024;
    }

    /// Last per-band signed dynamic gain delta normalized to `[-1.0, 1.0]` (`[Low, Mid, High]`).
    #[inline]
    pub fn last_band_deltas(&self) -> [f32; 3] {
        self.last_band_deltas
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        extra: [f32; 4],
    ) -> (f32, f32, f32) {
        let lookahead = ott_lookahead_samples(self.sample_rate, extra[1]);
        if track_idle(&mut self.idle_samples, in_l, in_r)
            && self.idle_samples > 256 + lookahead
            && self.bands[0].is_idle()
            && self.bands[1].is_idle()
            && self.bands[2].is_idle()
        {
            self.last_band_deltas = [0.0; 3];
            return (0.0, 0.0, 0.0);
        }

        let depth = p[0].clamp(0.0, 1.0);
        let time_scale = ott_time_scale(p[1]);
        let in_db = ott_gain_db(p[2]);
        let out_db = ott_gain_db(p[3]);
        let in_gain = 10.0_f32.powf(in_db * 0.05);
        let out_gain = 10.0_f32.powf(out_db * 0.05);

        let up_scale = eq[0].clamp(0.0, 1.0) * 2.0;
        let down_scale = eq[1].clamp(0.0, 1.0) * 2.0;
        let low_trim_db = ott_gain_db(eq[2]);
        let mid_trim_db = ott_gain_db(eq[3]);
        let high_trim_db = ott_gain_db(extra[0]);

        let x_l = in_l * in_gain;
        let x_r = in_r * in_gain;

        // Phase-coherent LR4 3-band split: low passed through 2500 Hz allpass matches mid+high group delay
        let (low_raw_l, rest_l) = self.low_split[0].split(x_l);
        let (low_raw_r, rest_r) = self.low_split[1].split(x_r);
        let low_l = self.low_ap[0].process(low_raw_l);
        let low_r = self.low_ap[1].process(low_raw_r);
        let (mid_l, high_l) = self.high_split[0].split(rest_l);
        let (mid_r, high_r) = self.high_split[1].split(rest_r);

        // Keep history even at zero delay so a live increase has valid audio.
        self.delay[self.write_idx] = [low_l, low_r, mid_l, mid_r, high_l, high_r];
        let read = (self.write_idx + MAX_OTT_LOOKAHEAD_SAMPLES - lookahead as usize)
            % MAX_OTT_LOOKAHEAD_SAMPLES;
        let [ll, lr, ml, mr, hl, hr] = self.delay[read];
        self.write_idx = (self.write_idx + 1) % MAX_OTT_LOOKAHEAD_SAMPLES;

        if (time_scale - self.last_time_scale).abs() > 1e-6 {
            self.update_time_coeffs(time_scale);
        }
        let atk_c = self.atk_c;
        let rel_c = self.rel_c;

        let (wl0, wr0, d0, a0) = self.bands[0].process_band(
            low_l,
            low_r,
            (ll, lr),
            atk_c[0],
            rel_c[0],
            up_scale,
            down_scale,
            low_trim_db,
        );
        let (wl1, wr1, d1, a1) = self.bands[1].process_band(
            mid_l,
            mid_r,
            (ml, mr),
            atk_c[1],
            rel_c[1],
            up_scale,
            down_scale,
            mid_trim_db,
        );
        let (wl2, wr2, d2, a2) = self.bands[2].process_band(
            high_l,
            high_r,
            (hl, hr),
            atk_c[2],
            rel_c[2],
            up_scale,
            down_scale,
            high_trim_db,
        );

        let wet_l = (wl0 + wl1 + wl2) * out_gain;
        let wet_r = (wr0 + wr1 + wr2) * out_gain;
        // Dry path sums pre-band-input split bands so `depth = 0.0` is unity gain.
        let dry_l = (ll + ml + hl) * out_gain;
        let dry_r = (lr + mr + hr) * out_gain;

        let l = dry_l + (wet_l - dry_l) * depth;
        let r = dry_r + (wet_r - dry_r) * depth;
        self.last_band_deltas = [
            ((d0 / 24.0) * depth).clamp(-1.0, 1.0),
            ((d1 / 24.0) * depth).clamp(-1.0, 1.0),
            ((d2 / 24.0) * depth).clamp(-1.0, 1.0),
        ];
        let activity = ((a0 + a1 + a2) * (1.0 / 3.0) * depth).clamp(0.0, 1.0);
        (flush_denormal(l), flush_denormal(r), activity)
    }
}

/// Shared 4x oversampled stereo waveshaper core reused by `DistortionStereo` and `MultiBandDistStereo`.
pub(crate) struct DistortionCore {
    oversamplers: [Oversampler4x; 2],
    mech_low_shelf: [Biquad; 2],
    mech_high_shelf: [Biquad; 2],
    classic_hp_x: [f32; 2],
    classic_hp_y: [f32; 2],
    classic_lp: [f32; 2],
    crush_phase: f32,
    hold_l: f32,
    hold_r: f32,
    sample_rate: f32,
}

impl DistortionCore {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            oversamplers: [Oversampler4x::new(); 2],
            mech_low_shelf: [Biquad::default(); 2],
            mech_high_shelf: [Biquad::default(); 2],
            classic_hp_x: [0.0; 2],
            classic_hp_y: [0.0; 2],
            classic_lp: [0.0; 2],
            crush_phase: 1.0,
            hold_l: 0.0,
            hold_r: 0.0,
            sample_rate: 44_100.0,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1_000.0);
        let os_rate = self.sample_rate as f64 * 4.0;
        let low_coeffs = BiquadCoeffs::low_shelf_linear(os_rate, 200.0, 0.7, 1.8);
        let high_coeffs = BiquadCoeffs::high_shelf_linear(os_rate, 4000.0, 0.7, 2.0);
        for ch in 0..2 {
            self.mech_low_shelf[ch].set_coeffs(low_coeffs);
            self.mech_high_shelf[ch].set_coeffs(high_coeffs);
        }
    }

    pub(crate) fn reset(&mut self) {
        for ch in 0..2 {
            self.oversamplers[ch].reset();
            self.mech_low_shelf[ch].reset();
            self.mech_high_shelf[ch].reset();
        }
        self.classic_hp_x = [0.0; 2];
        self.classic_hp_y = [0.0; 2];
        self.classic_lp = [0.0; 2];
        self.crush_phase = 1.0;
        self.hold_l = 0.0;
        self.hold_r = 0.0;
    }

    #[inline]
    pub(crate) fn process_wet(
        &mut self,
        in_l: f32,
        in_r: f32,
        mode: DistortionMode,
        bias: f32,
        drive: f32,
    ) -> (f32, f32) {
        if mode == DistortionMode::Crush {
            let step = 1.0 / (1.0 + drive * drive * 31.0);
            let levels = 2.0_f32.powf(11.0 - drive * 8.5);
            let bo = bias * 0.2;
            let bq = (bo.clamp(-1.5, 1.5) * levels).round() / levels;
            self.crush_phase += step;
            if self.crush_phase >= 1.0 {
                self.crush_phase = self.crush_phase.fract();
                self.hold_l = ((in_l + bo).clamp(-1.5, 1.5) * levels).round() / levels - bq;
                self.hold_r = ((in_r + bo).clamp(-1.5, 1.5) * levels).round() / levels - bq;
            }
            (self.hold_l, self.hold_r)
        } else {
            let mut ch_out = [0.0_f32; 2];
            let inputs = [in_l, in_r];
            for ch in 0..2 {
                let low_shelf = &mut self.mech_low_shelf[ch];
                let high_shelf = &mut self.mech_high_shelf[ch];
                ch_out[ch] = self.oversamplers[ch].process_sample(inputs[ch], |x| match mode {
                    DistortionMode::Mech => {
                        let m = high_shelf.process(low_shelf.process(x));
                        shape_sample(DistortionMode::Mech, m, drive, bias)
                    }
                    _ => shape_sample(mode, x, drive, bias),
                });
            }
            if mode == DistortionMode::ClassicA {
                let hp_r = (-std::f32::consts::TAU * 35.0 / self.sample_rate)
                    .exp()
                    .clamp(0.9, 0.9999);
                let lp_a = (1.0 - (-std::f32::consts::TAU * 18_000.0 / self.sample_rate).exp())
                    .clamp(0.05, 1.0);
                for ch in 0..2 {
                    let x = ch_out[ch];
                    let hp = x - self.classic_hp_x[ch] + hp_r * self.classic_hp_y[ch];
                    self.classic_hp_x[ch] = x;
                    self.classic_hp_y[ch] = hp;
                    self.classic_lp[ch] += lp_a * (hp - self.classic_lp[ch]);
                    ch_out[ch] = self.classic_lp[ch];
                }
            }
            (ch_out[0], ch_out[1])
        }
    }
}

/// 4x oversampled stereo master distortion (`Tube`, `Mech`, `Sine`, `Crush`, `Classic A/B/C`,
/// `Diode A/B`, `Linear/Sine Fold`, `Hard Clip`, `Half/Full Rect`).
pub struct DistortionStereo {
    core: DistortionCore,
    tone_lp_l: f32,
    tone_lp_r: f32,
    sample_rate: f32,
    idle_samples: u32,
}

impl DistortionStereo {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            core: DistortionCore::new(sample_rate),
            tone_lp_l: 0.0,
            tone_lp_r: 0.0,
            sample_rate: 44_100.0,
            idle_samples: 1024,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1_000.0);
        self.core.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.core.reset();
        self.tone_lp_l = 0.0;
        self.tone_lp_r = 0.0;
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        mode: DistortionMode,
        p: [f32; 4],
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r) && self.idle_samples > 128 {
            return (0.0, 0.0, 0.0);
        }

        let bias = (p[0].clamp(0.0, 1.0) * 2.0) - 1.0;
        let drive = p[1].clamp(0.0, 1.0);
        let tone = p[2].clamp(0.0, 1.0);
        let mix = p[3].clamp(0.0, 1.0);

        if mix <= 1e-5 {
            return (in_l, in_r, 0.0);
        }

        let (mut wl, mut wr) = self.core.process_wet(in_l, in_r, mode, bias, drive);

        if tone < 0.495 {
            let t_norm = (0.5 - tone) * 2.0;
            let fc = 18_000.0 * (800.0_f32 / 18_000.0).powf(t_norm);
            let alpha = (2.0 * std::f32::consts::PI * fc / self.sample_rate).clamp(0.02, 0.99);
            self.tone_lp_l += alpha * (wl - self.tone_lp_l);
            self.tone_lp_r += alpha * (wr - self.tone_lp_r);
            wl = self.tone_lp_l;
            wr = self.tone_lp_r;
        } else {
            let alpha = (2.0 * std::f32::consts::PI * 2200.0 / self.sample_rate).clamp(0.02, 0.99);
            self.tone_lp_l += alpha * (wl - self.tone_lp_l);
            self.tone_lp_r += alpha * (wr - self.tone_lp_r);
            let hi_boost = ((tone - 0.5) * 2.0).max(0.0) * 0.85;
            wl += (wl - self.tone_lp_l) * hi_boost;
            wr += (wr - self.tone_lp_r) * hi_boost;
        }

        let out_l = in_l + (wl - in_l) * mix;
        let out_r = in_r + (wr - in_r) * mix;
        let activity = (drive * mix).clamp(0.0, 1.0);
        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}

/// Just below 0.0 dBFS (-0.00087 dB) so 0.0 dB ceiling stays strictly `< 1.0`,
/// avoiding DAW `>= 1.0` redline clip indicators and integer-PCM full-scale overflow
/// while still reading `0.00 dB` on 2-decimal meters.
const MAX_CEIL_LIN: f32 = 0.9999;

/// 4x oversampled J-SAT Clipper (`TanhAdaa2` soft-knee + digital hard ceiling).
pub struct JSatClipperStereo {
    oversamplers: [Oversampler4x; 2],
    adaa: [TanhAdaa2; 2],
    dc_blocker: crate::engine::DcBlocker,
    idle_samples: u32,
}

impl Default for JSatClipperStereo {
    fn default() -> Self {
        Self::new(44_100.0)
    }
}

impl JSatClipperStereo {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            oversamplers: [Oversampler4x::new(); 2],
            adaa: [TanhAdaa2::default(); 2],
            dc_blocker: crate::engine::DcBlocker::new(sample_rate),
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.dc_blocker.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        for ch in 0..2 {
            self.oversamplers[ch].reset();
            self.adaa[ch].reset();
        }
        self.dc_blocker.reset();
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        pcm_clip: bool,
        dc_block: bool,
    ) -> (f32, f32, f32) {
        if track_idle(&mut self.idle_samples, in_l, in_r)
            && self.idle_samples > 128
            && (!dc_block || self.dc_blocker.is_settled())
        {
            self.dc_blocker.reset();
            return (0.0, 0.0, 0.0);
        }

        let (wet_l, wet_r) = if dc_block {
            self.dc_blocker.process(in_l, in_r)
        } else {
            self.dc_blocker.reset();
            (in_l, in_r)
        };

        let drive_db = p[0].clamp(0.0, 1.0) * 24.0;
        let ceil_db = -18.0 + p[1].clamp(0.0, 1.0) * 18.0;
        let knee = p[2].clamp(0.0, 1.0);
        let mix = p[3].clamp(0.0, 1.0);

        let drive_lin = 10.0_f32.powf(drive_db * 0.05);
        let ceil_lin = 10.0_f32.powf(ceil_db * 0.05).clamp(0.02, MAX_CEIL_LIN);
        let inv_ceil = (1.0 / ceil_lin) as f64;

        let driven_l = wet_l * drive_lin;
        let driven_r = wet_r * drive_lin;
        let driven_peak = driven_l.abs().max(driven_r.abs());

        let mut ch_out = [0.0_f32; 2];
        let inputs = [driven_l, driven_r];
        for ch in 0..2 {
            let adaa = &mut self.adaa[ch];
            ch_out[ch] = self.oversamplers[ch].process_sample(inputs[ch], |x| {
                let hard = x.clamp(-ceil_lin, ceil_lin);
                if knee <= 1e-4 {
                    hard
                } else {
                    let soft = (adaa.process((x as f64) * inv_ceil) * ceil_lin as f64) as f32;
                    hard + (soft - hard) * knee
                }
            });
        }

        if pcm_clip {
            for sample in &mut ch_out {
                let hard = sample.clamp(-ceil_lin, ceil_lin);
                *sample = if knee <= 1e-4 {
                    hard
                } else {
                    let soft = (((*sample as f64) * inv_ceil).tanh() * (ceil_lin as f64)) as f32;
                    (hard + (soft - hard) * knee).clamp(-ceil_lin, ceil_lin)
                };
            }
        }

        let post_peak = ch_out[0].abs().max(ch_out[1].abs());
        let gr_activity = if driven_peak > 1e-5 {
            ((driven_peak - post_peak).max(0.0) / driven_peak).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Short-circuit 100% wet to avoid `in_l + (ch_out - in_l)` f32 rounding overshoot past `ceil_lin`.
        let (out_l, out_r) = if mix >= 0.999 {
            (ch_out[0], ch_out[1])
        } else {
            (
                in_l + (ch_out[0] - in_l) * mix,
                in_r + (ch_out[1] - in_r) * mix,
            )
        };
        (
            flush_denormal(out_l),
            flush_denormal(out_r),
            gr_activity * mix,
        )
    }
}

#[cfg(test)]
mod ott_tests {
    use super::*;
    use crate::fx::{FxRackParams, FxRackState, FxSlotParams, FxType};
    use crate::mod_matrix::NUM_MOD_DESTS;

    const SR: f32 = 48_000.0;

    #[track_caller]
    fn near(value: f32, target: f32, tolerance: f32) {
        assert!(
            (value - target).abs() <= tolerance,
            "{value} expected {target} ± {tolerance}"
        );
    }

    fn run_sine_rms_db(
        stages: &mut [OttStereo],
        freq_hz: f32,
        peak_db: f32,
        p: [f32; 4],
        eq: [f32; 4],
        extra: [f32; 4],
    ) -> f32 {
        let peak = 10.0_f32.powf(peak_db * 0.05);
        let total = (0.45 * SR) as usize;
        let meas_start = (0.35 * SR) as usize;
        let w = std::f32::consts::TAU * freq_hz / SR;
        let mut sum_sq = 0.0_f64;
        let mut count = 0usize;
        for i in 0..total {
            let x = (w * i as f32).sin() * peak;
            let (mut l, mut r) = (x, x);
            for st in stages.iter_mut() {
                let (nl, nr, _) = st.process(l, r, p, eq, extra);
                l = nl;
                r = nr;
            }
            if i >= meas_start {
                sum_sq += (l as f64) * (l as f64);
                count += 1;
            }
        }
        let rms = (sum_sq / count as f64).sqrt();
        if rms <= 1e-7 {
            -140.0
        } else {
            (20.0 * rms.log10()) as f32
        }
    }

    #[test]
    fn ott_crossover_dry_path_is_flat_unity() {
        let p = [0.0, 0.5, 0.5, 0.5]; // depth = 0%
        let eq = [0.5, 0.5, 0.5, 0.5];
        let extra = [0.5, 0.0, 0.0, 0.0];
        for freq in [50.0, 500.0, 6000.0] {
            let mut ott = [OttStereo::new(SR)];
            let out_rms = run_sine_rms_db(&mut ott, freq, -12.0, p, eq, extra);
            let in_rms = -12.0 - 3.0103;
            assert!(
                (out_rms - in_rms).abs() < 0.25,
                "Dry path at {freq} Hz should be flat unity: got {out_rms:.2} vs {in_rms:.2}"
            );
        }
    }

    #[test]
    fn ott_1x_and_2x_match_clean_room_transfer_targets() {
        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);

        // Clean-room 48 kHz 1x & 2x targets (RMS dBFS) at -6 dBFS peak and -60 dBFS peak
        let cases_1x = [
            (50.0, -6.0, -19.7),
            (500.0, -6.0, -22.4),
            (6000.0, -6.0, -22.8),
            (50.0, -60.0, -33.8),
            (500.0, -60.0, -40.9),
            (6000.0, -60.0, -34.5),
        ];
        for (freq, peak_db, target_rms) in cases_1x {
            let mut st = [OttStereo::new(SR)];
            let got = run_sine_rms_db(&mut st, freq, peak_db, p, eq, extra);
            assert!(
                (got - target_rms).abs() < 1.5,
                "1x OTT at {freq} Hz / {peak_db} dB pk: got {got:.2} dBFS, expected {target_rms:.2} ± 1.5"
            );
        }

        let cases_2x = [
            (50.0, -6.0, -21.3),
            (500.0, -6.0, -23.8),
            (6000.0, -6.0, -25.0),
            (50.0, -60.0, -23.9),
            (500.0, -60.0, -28.7),
            (6000.0, -60.0, -25.8),
        ];
        for (freq, peak_db, target_rms) in cases_2x {
            let mut st = [OttStereo::new(SR), OttStereo::new(SR)];
            let got = run_sine_rms_db(&mut st, freq, peak_db, p, eq, extra);
            assert!(
                (got - target_rms).abs() < 1.5,
                "2x OTT at {freq} Hz / {peak_db} dB pk: got {got:.2} dBFS, expected {target_rms:.2} ± 1.5"
            );
        }

        // Deep quiet signal (-78 dBFS peak -> -81.01 dBFS RMS) still gets > +30 dB total gain
        for freq in [50.0, 500.0, 6000.0] {
            let mut st = [OttStereo::new(SR)];
            let got = run_sine_rms_db(&mut st, freq, -78.0, p, eq, extra);
            let gain = got - (-81.01);
            assert!(
                gain > 30.0,
                "Expected > +30 dB total upward+makeup gain at -78 dB pk ({freq} Hz), got {gain:+.2} dB"
            );
        }

        // Pure silence produces exact 0.0 output and 0.0 band deltas
        let mut idle = OttStereo::new(SR);
        for _ in 0..512 {
            let (l, r, act) = idle.process(0.0, 0.0, p, eq, extra);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
            assert_eq!(idle.last_band_deltas(), [0.0; 3]);
        }
    }

    #[test]
    fn ott_transient_from_silence_has_no_upward_spike_and_time_scales_attack() {
        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);

        // Sudden silence -> -6 dBFS peak step must never trigger positive upward-boost spike
        for (band_idx, freq) in [(0, 50.0), (1, 500.0), (2, 6000.0)] {
            let mut ott = OttStereo::new(SR);
            for _ in 0..2048 {
                let _ = ott.process(0.0, 0.0, p, eq, extra);
            }
            let peak = 10.0_f32.powf(-6.0 * 0.05);
            let w = std::f32::consts::TAU * freq / SR;
            let mut max_abs = 0.0_f32;
            let mut max_upward_delta = 0.0_f32;
            for i in 0..4800 {
                let x = (w * i as f32).sin() * peak;
                let (l, r, _) = ott.process(x, x, p, eq, extra);
                max_abs = max_abs.max(l.abs().max(r.abs()));
                // The power detector starts from zero, so the first few ms of an
                // onset (still ramping through the LR4 crossover) read as quiet;
                // the audible result is bounded by the `max_abs` check below.
                if i >= 480 {
                    max_upward_delta = max_upward_delta.max(ott.last_band_deltas()[band_idx]);
                }
            }
            near(20.0 * max_abs.log10(), [-15.0, -8.0, -5.0][band_idx], 1.5);
            assert!(max_upward_delta < 0.15);
        }
        let measure = |time_norm: f32, seconds: f32| -> f32 {
            let mut ott = OttStereo::new(SR);
            let mut pt = p;
            pt[1] = time_norm;
            let peak = 10.0_f32.powf(-24.0 * 0.05);
            let w = std::f32::consts::TAU * 500.0 / SR;
            let mut last_delta = 0.0_f32;
            for i in 0..((seconds * SR) as usize) {
                let x = (w * i as f32).sin() * peak;
                let _ = ott.process(x, x, pt, eq, extra);
                last_delta = ott.last_band_deltas()[1];
            }
            last_delta
        };
        for seconds in [0.005, 0.015] {
            let fast = measure(0.0, seconds);
            let slow = measure(1.0, seconds);
            assert!(slow - fast > 0.1, "{seconds}s fast {fast} slow {slow}");
        }
    }

    // At 48 kHz each even millisecond interval spans whole 500 Hz cycles.
    // Read RMS over two cycles after the requested delay.
    fn probe(time: f32, gap_ms: usize, read_db: f32, delay_ms: usize) -> f32 {
        let mut p = FxSlotParams::default_params_for_type(FxType::Ott);
        p[1] = ott_time_scale_to_norm(time);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        let mut ott = OttStereo::new(SR);
        let mut tone = |db: f32, ms: usize| {
            let amp = 10.0_f32.powf(db / 20.0);
            let mut sum = 0.0;
            for i in 0..ms * 48 {
                let x = amp * (std::f32::consts::TAU * 500.0 * i as f32 / SR).sin();
                let (y, _, _) = ott.process(x, x, p, eq, extra);
                sum += y * y;
            }
            sum
        };
        tone(-6.0, 500);
        tone(f32::NEG_INFINITY, gap_ms);
        tone(read_db, delay_ms);
        10.0 * (tone(read_db, 4) / 192.0).log10()
    }

    #[test]
    fn ott_small_step_release_scales_with_time() {
        near(probe(0.1, 0, -18.0, 40), -23.4, 1.0);
        near(probe(1.0, 0, -18.0, 100), -25.1, 1.5);
        near(probe(10.0, 0, -18.0, 100), -35.4, 1.5);
    }

    #[test]
    fn ott_silence_recovery() {
        for time in [1.0, 10.0] {
            // Skip crossover startup and compare against the readback sine RMS.
            let input_db = -48.0 - 10.0 * 2.0_f32.log10();
            let gains = [25, 75, 150, 300].map(|gap| probe(time, gap, -48.0, 10) - input_db);
            assert!(
                gains.windows(2).all(|pair| pair[0] < pair[1]),
                "{time}x {gains:?}"
            );
            if time == 1.0 {
                near(gains[0], -9.5, 2.0);
                near(gains[2], 8.0, 1.5);
            } else {
                near(gains[2], -12.0, 2.0);
                assert!(gains[3] < -8.0, "{gains:?}");
            }
        }
    }

    #[test]
    fn ott_equal_rms_crest_factor() {
        let mut p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        for count in [1, 4] {
            p[3] = if count == 4 { 24.0 / 36.0 } else { 0.5 };
            let [sine, noise] = [false, true].map(|noise| {
                let mut seed = 12345u32;
                let mut stages: [OttStereo; 4] = std::array::from_fn(|_| OttStereo::new(SR));
                let mut sum = 0.0;
                for i in 0..48000 {
                    let unit = if noise {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed as i32 as f32 / 2147483648.0) * 3.0_f32.sqrt()
                    } else {
                        (std::f32::consts::TAU * 500.0 * i as f32 / SR).sin() * 2.0_f32.sqrt()
                    };
                    let mut x = unit * 10.0_f32.powf(-12.0 / 20.0);
                    for stage in &mut stages[..count] {
                        x = stage.process(x, x, p, eq, extra).0;
                    }
                    if i >= 24000 {
                        sum += x * x;
                    }
                }
                10.0 * (sum / 24000.0).log10()
            });
            near(noise, sine, 1.5);
        }
    }

    /// Deterministic drum-like loop: pitched kick + noise snare over a quiet pad.
    fn drum_loop(len: usize) -> Vec<f32> {
        let mut seed: u32 = 0x1234_5678;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        };
        let hit_len = (0.25 * SR) as usize;
        (0..len)
            .map(|i| {
                let hit = i / hit_len;
                let t = (i % hit_len) as f32 / SR;
                let f = 45.0 + 15.0 * (-t / 0.03).exp();
                let mut x = 0.6 * (std::f32::consts::TAU * f * t).sin() * (-t / 0.12).exp();
                if hit % 2 == 1 {
                    x += 0.3 * noise() * (-t / 0.05).exp();
                }
                x + 0.003 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin()
            })
            .collect()
    }

    #[test]
    fn ott_stacked_stages_with_out_gain_do_not_compound_transients() {
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        let input = drum_loop((1.0 * SR) as usize);
        let meas_start = (0.5 * SR) as usize;
        let out_plus_6 = (6.0 + 18.0) / 36.0;

        for time_scale in [0.15_f32, 1.0, 3.0] {
            let mut p = FxSlotParams::default_params_for_type(FxType::Ott);
            p[1] = ott_time_scale_to_norm(time_scale);
            p[3] = out_plus_6;

            let mut stages: [OttStereo; 4] = std::array::from_fn(|_| OttStereo::new(SR));
            let mut stage_peaks = [0.0_f32; 4];
            for (i, &x) in input.iter().enumerate() {
                let (mut l, mut r) = (x, x);
                for (k, st) in stages.iter_mut().enumerate() {
                    let (nl, nr, _) = st.process(l, r, p, eq, extra);
                    l = nl;
                    r = nr;
                    if i >= meas_start {
                        stage_peaks[k] = stage_peaks[k].max(l.abs().max(r.abs()));
                    }
                }
            }

            let peaks_db = stage_peaks.map(|v| 20.0 * v.max(1e-9).log10());
            println!("TIME {time_scale}x / OUT +6 dB stage peaks (dBFS): {peaks_db:?}");
            // The old gain-smoothed detector reached +45..+63 dBFS here (#100).
            for k in 1..4 {
                assert!(
                    peaks_db[k] <= peaks_db[k - 1] + 3.0,
                    "TIME {time_scale}x / OUT +6 dB: stage {} peak {:.1} dBFS grew over stage {} ({:.1} dBFS); peaks={peaks_db:?}",
                    k + 1,
                    peaks_db[k],
                    k,
                    peaks_db[k - 1],
                );
            }
            assert!(
                peaks_db.iter().all(|&v| v < 9.0),
                "TIME {time_scale}x / OUT +6 dB: stacked OTT peaked too hot; peaks={peaks_db:?}",
            );
        }
    }

    fn maximized_onset() -> (Vec<f32>, usize) {
        let len = SR as usize;
        let onset = (0.5 * SR) as usize;
        let mut input = vec![0.0_f32; len];
        for (i, sample) in input.iter_mut().enumerate().skip(onset) {
            let t = (i - onset) as f32 / SR;
            let raw = (std::f32::consts::TAU * 55.0 * t).sin()
                + 0.8 * (std::f32::consts::TAU * 440.0 * t).sin()
                + 0.6 * (std::f32::consts::TAU * 5000.0 * t).sin();
            *sample = (raw * 2.0).clamp(-1.0, 1.0);
        }

        (input, onset)
    }

    #[test]
    fn ott_zero_lookahead_matches_no_delay_and_nonzero_tames_stacked_onset_dip() {
        let (input, onset) = maximized_onset();
        let mut p = FxSlotParams::default_params_for_type(FxType::Ott);
        p[1] = ott_time_scale_to_norm(2.0);
        p[3] = 24.0 / 36.0;
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        let render = |look: f32| {
            let mut buf = input.clone();
            for _ in 0..4 {
                let mut stage = OttStereo::new(SR);
                for x in &mut buf {
                    *x = stage.process(*x, *x, p, eq, [extra[0], look, 0.0, 0.0]).0;
                }
            }
            buf
        };
        let default = render(extra[1]);
        assert_eq!(default, render(0.0));
        let delayed = render(1.0);
        let start = onset + 4 * 240;
        assert!(delayed[..start].iter().all(|&x| x == 0.0));
        let dip = |x: &[f32]| {
            let power =
                |window: &[f32]| window.iter().map(|v| v * v).sum::<f32>() / window.len() as f32;
            10.0 * (power(&x[1200..3840]) / power(&x[16800..23040])).log10()
        };
        let before = dip(&default[onset..]);
        let after = dip(&delayed[start..]);
        assert!(after.abs() < before.abs(), "dip {before} -> {after} dB");
    }

    #[test]
    fn ott_stacked_maximized_onset_has_no_snap_or_dip() {
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        let (input, onset) = maximized_onset();
        let rms_db = |slice: &[f32]| -> f32 {
            let mean_sq = slice.iter().map(|&v| v * v).sum::<f32>() / slice.len() as f32;
            10.0 * mean_sq.max(1e-12).log10()
        };

        for (count, time_scale, out_db) in [
            (1, 0.1, 0.0),
            (1, 1.0, 0.0),
            (1, 10.0, 0.0),
            (4, 1.0, 6.0),
            (4, 2.0, 6.0),
        ] {
            let out_norm = (out_db + 18.0) / 36.0;
            let mut p = FxSlotParams::default_params_for_type(FxType::Ott);
            p[1] = ott_time_scale_to_norm(time_scale);
            p[3] = out_norm;

            let mut buf = input.clone();
            for _ in 0..count {
                let mut stage = OttStereo::new(SR);
                for sample in &mut buf {
                    *sample = stage.process(*sample, *sample, p, eq, extra).0;
                }
            }
            let snap_pk = buf[onset..onset + (0.020 * SR) as usize]
                .iter()
                .fold(0.0_f32, |m, &v| m.max(v.abs()));
            let snap_db = 20.0 * snap_pk.max(1e-9).log10();
            let dip_db = rms_db(&buf[onset + (0.025 * SR) as usize..onset + (0.080 * SR) as usize]);
            let body_db =
                rms_db(&buf[onset + (0.350 * SR) as usize..onset + (0.480 * SR) as usize]);
            let dip_rel = dip_db - body_db;

            match (count, time_scale) {
                (1, 0.1) => near(snap_db, -11.8, 1.5),
                (1, 1.0) => {
                    near(snap_db, -2.9, 1.5);
                    near(dip_rel, 0.1, 1.0);
                }
                (1, 10.0) => {
                    near(snap_db, 5.0, 2.0);
                    assert!(dip_rel > 1.5, "dip {dip_rel}");
                }
                (4, 1.0) => {
                    assert!(snap_db < 6.0, "snap {snap_db}");
                    near(dip_rel, -2.5, 1.5);
                }
                (4, 2.0) => {
                    assert!(snap_db < 9.0, "snap {snap_db}");
                    near(dip_rel, -7.4, 2.0);
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn ott_upwd_dnwd_and_band_trims_control_each_stage() {
        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);

        // UPWD = 0% disables upward boost on -60 dBFS signal
        let mut st_full = [OttStereo::new(SR)];
        let mut st_no_up = [OttStereo::new(SR)];
        let full_quiet = run_sine_rms_db(&mut st_full, 500.0, -60.0, p, eq, extra);
        let no_up_quiet =
            run_sine_rms_db(&mut st_no_up, 500.0, -60.0, p, [0.0, 0.5, 0.5, 0.5], extra);
        assert!(
            full_quiet - no_up_quiet > 10.0,
            "UPWD=0% should remove > 10 dB upward boost: full={full_quiet:.2}, no_up={no_up_quiet:.2}"
        );

        // DNWD = 0% disables downward cut on -6 dBFS signal
        let mut st_full_hi = [OttStereo::new(SR)];
        let mut st_no_dn = [OttStereo::new(SR)];
        let full_loud = run_sine_rms_db(&mut st_full_hi, 500.0, -6.0, p, eq, extra);
        let no_dn_loud =
            run_sine_rms_db(&mut st_no_dn, 500.0, -6.0, p, [0.5, 0.0, 0.5, 0.5], extra);
        assert!(
            no_dn_loud - full_loud > 15.0,
            "DNWD=0% should remove > 15 dB downward cut: full={full_loud:.2}, no_dn={no_dn_loud:.2}"
        );

        // +6 dB trim on LOW / MID / HIGH shifts that band's steady-state output by +6.0 ± 0.6 dB
        // (test deep inside each band: 30 Hz Low, 500 Hz Mid, 8000 Hz High to minimize crossover skirt)
        let trim_plus_6 = (6.0 + 18.0) / 36.0;
        let band_cases = [
            (30.0, [0.5, 0.5, trim_plus_6, 0.5], extra),
            (500.0, [0.5, 0.5, 0.5, trim_plus_6], extra),
            (8000.0, eq, [trim_plus_6, 0.0, 0.0, 0.0]),
        ];
        for (freq, eq_t, extra_t) in band_cases {
            let mut st_base = [OttStereo::new(SR)];
            let mut st_trim = [OttStereo::new(SR)];
            let base = run_sine_rms_db(&mut st_base, freq, -24.0, p, eq, extra);
            let trimmed = run_sine_rms_db(&mut st_trim, freq, -24.0, p, eq_t, extra_t);
            let diff = trimmed - base;
            assert!(
                (4.5..=6.5).contains(&diff),
                "+6 dB band trim at {freq} Hz shifted output by {diff:+.2} dB (expected +4.5..+6.5 dB)"
            );
        }
    }

    #[test]
    fn fx_rack_growing_stk_preserves_existing_ott_stage_state() {
        let mut rack = FxRackState::new(SR);
        let mut params = FxRackParams::default();
        params.buses[0].enabled = true;
        params.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Ott,
            enabled: true,
            stack: 1,
            params: FxSlotParams::default_params_for_type(FxType::Ott),
            eq_params: FxSlotParams::default_eq_params_for_type(FxType::Ott),
            extra_params: FxSlotParams::default_extra_params_for_type(FxType::Ott),
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&params);

        let mod_zeros = [0.0_f32; NUM_MOD_DESTS];
        // Warm up stage 0 with a -6 dBFS 500 Hz tone so its gain reduction is settled
        let peak = 10.0_f32.powf(-6.0 * 0.05);
        let w = std::f32::consts::TAU * 500.0 / SR;
        for i in 0..9600 {
            let x = (w * i as f32).sin() * peak;
            let _ = rack.process_buses_sample(
                (x, x),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_zeros,
                120.0,
                None,
            );
        }

        // Grow STK 1 -> 2 and provision off-RT
        params.buses[0].slots[0].stack = 2;
        rack.swap_queue().provision_slot(0, 0, FxType::Ott, 2);

        // Next samples drain swap commands without resetting stage 0 -> no click/spike
        let mut max_abs = 0.0_f32;
        for i in 9600..9800 {
            let x = (w * i as f32).sin() * peak;
            let (l, r) = rack.process_buses_sample(
                (x, x),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_zeros,
                120.0,
                None,
            );
            max_abs = max_abs.max(l.abs().max(r.abs()));
        }
        assert!(
            max_abs < 0.5,
            "Growing OTT STK 1 -> 2 should preserve stage 0 envelope without spiking: max_abs={max_abs:.3}"
        );
    }

    #[test]
    fn fx_rack_stk_2_to_1_to_2_resets_reactivated_stage() {
        let mut rack = FxRackState::new(SR);
        let mut params = FxRackParams::default();
        params.buses[0].enabled = true;
        params.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Ott,
            enabled: true,
            stack: 2,
            params: FxSlotParams::default_params_for_type(FxType::Ott),
            eq_params: FxSlotParams::default_eq_params_for_type(FxType::Ott),
            extra_params: FxSlotParams::default_extra_params_for_type(FxType::Ott),
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&params);

        let mod_zeros = [0.0_f32; NUM_MOD_DESTS];
        // Prime both stages with loud 500 Hz tone
        let peak = 10.0_f32.powf(-6.0 * 0.05);
        let w = std::f32::consts::TAU * 500.0 / SR;
        for i in 0..4800 {
            let x = (w * i as f32).sin() * peak;
            let _ = rack.process_buses_sample(
                (x, x),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_zeros,
                120.0,
                None,
            );
        }

        // Drop STK 2 -> 1 and flush silence through stage 0 so stage 0 settles to idle
        // while stage 1 sits inactive in memory
        params.buses[0].slots[0].stack = 1;
        for _ in 0..24_000 {
            let _ = rack.process_buses_sample(
                (0.0, 0.0),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_zeros,
                120.0,
                None,
            );
        }

        // Reactivate STK 1 -> 2 on pure silence: stage 1 must be reset so output is exact 0.0
        params.buses[0].slots[0].stack = 2;
        let (l, r) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &params,
            &mod_zeros,
            120.0,
            None,
        );
        assert_eq!(l, 0.0, "Reactivated stage 1 leaked stale state on L: {l}");
        assert_eq!(r, 0.0, "Reactivated stage 1 leaked stale state on R: {r}");
    }

    #[test]
    fn ott_sample_rate_invariance_44k1_vs_96k() {
        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);

        let measure_sr = |sr: f32| -> (f32, f32) {
            let mut ott = OttStereo::new(sr);
            let peak = 10.0_f32.powf(-6.0 * 0.05);
            let w = std::f32::consts::TAU * 500.0 / sr;
            let n_15ms = (0.015 * sr).round() as usize;
            let n_total = (0.45 * sr).round() as usize;
            let n_meas = (0.35 * sr).round() as usize;
            let mut delta_15ms = 0.0_f32;
            let mut sum_sq = 0.0_f64;
            let mut count = 0usize;
            for i in 0..n_total {
                let x = (w * i as f32).sin() * peak;
                let (l, _, _) = ott.process(x, x, p, eq, extra);
                if i == n_15ms {
                    delta_15ms = ott.last_band_deltas()[1];
                }
                if i >= n_meas {
                    sum_sq += (l as f64) * (l as f64);
                    count += 1;
                }
            }
            let rms_db = (20.0 * (sum_sq / count as f64).sqrt().log10()) as f32;
            (rms_db, delta_15ms)
        };

        let (rms_44, atk_44) = measure_sr(44_100.0);
        let (rms_96, atk_96) = measure_sr(96_000.0);
        assert!(
            (rms_44 - rms_96).abs() < 0.5,
            "Steady-state RMS drifted across sample rates: 44.1k={rms_44:.2}, 96k={rms_96:.2}"
        );
        assert!(
            (atk_44 - atk_96).abs() < 0.05,
            "15 ms attack delta drifted across sample rates: 44.1k={atk_44:.3}, 96k={atk_96:.3}"
        );
    }
}
