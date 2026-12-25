use super::{flush_denormal, track_idle};
use crate::adaa::TanhAdaa2;
use crate::engine::DcBlocker;
use crate::oversample::Oversampler4x;

const MAX_LOOKAHEAD_MS: f32 = 3.0;
const MAX_LOOKAHEAD_SAMPLES: usize = 640; // >= 3.0 ms at 192 kHz (576 samples)
/// Just below 0.0 dBFS (-0.00087 dB) so 0.0 dB ceiling stays strictly `< 1.0`,
/// avoiding DAW `>= 1.0` redline clip indicators and integer-PCM full-scale overflow
/// while still reading `0.00 dB` on 2-decimal meters.
const MAX_CEIL_LIN: f32 = 0.9999;

/// Maps normalized `0.0..=1.0` to Limiter input gain `0.0..=+24.0 dB`.
#[inline]
pub fn limiter_gain_db(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 24.0
}

/// Maps normalized `0.0..=1.0` to Limiter ceiling `-18.0..=0.0 dB`.
#[inline]
pub fn limiter_ceil_db(norm: f32) -> f32 {
    -18.0 + norm.clamp(0.0, 1.0) * 18.0
}

/// Maps normalized `0.0..=1.0` to Limiter lookahead `0.0..=3.0 ms`.
#[inline]
pub fn limiter_lookahead_ms(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * MAX_LOOKAHEAD_MS
}

/// Computes integer lookahead delay in samples for PDC reporting and `LimiterStereo`.
#[inline]
pub fn limiter_lookahead_samples(sample_rate: f32, lookahead_norm: f32) -> u32 {
    let ms = limiter_lookahead_ms(lookahead_norm);
    ((ms * 0.001 * sample_rate.max(1_000.0)).round() as usize).min(MAX_LOOKAHEAD_SAMPLES - 1) as u32
}

/// Maps normalized `0.0..=1.0` to Limiter release base time `10.0..=500.0 ms`.
#[inline]
pub fn limiter_release_ms(norm: f32) -> f32 {
    10.0 * 50.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Fixed-capacity monotonic max-queue over ring buffer indices (zero heap allocations).
struct RingMaxDeque {
    ring: [f32; MAX_LOOKAHEAD_SAMPLES],
    deque_idx: [usize; MAX_LOOKAHEAD_SAMPLES],
    deque_pos: [u64; MAX_LOOKAHEAD_SAMPLES],
    head: usize,
    tail: usize,
    len: usize,
}

impl RingMaxDeque {
    fn new() -> Self {
        Self {
            ring: [0.0; MAX_LOOKAHEAD_SAMPLES],
            deque_idx: [0; MAX_LOOKAHEAD_SAMPLES],
            deque_pos: [0; MAX_LOOKAHEAD_SAMPLES],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.head = 0;
        self.tail = 0;
        self.len = 0;
    }

    #[inline]
    fn push_and_max(
        &mut self,
        write_idx: usize,
        sample_pos: u64,
        val: f32,
        window_len: usize,
    ) -> f32 {
        self.ring[write_idx] = val;
        let w = window_len.max(1);
        let min_pos = sample_pos.saturating_sub((w - 1) as u64);

        while self.len > 0 && self.deque_pos[self.head] < min_pos {
            self.head = (self.head + 1) % MAX_LOOKAHEAD_SAMPLES;
            self.len -= 1;
        }

        while self.len > 0 {
            let back = (self.tail + MAX_LOOKAHEAD_SAMPLES - 1) % MAX_LOOKAHEAD_SAMPLES;
            if self.ring[self.deque_idx[back]] <= val {
                self.tail = back;
                self.len -= 1;
            } else {
                break;
            }
        }

        self.deque_idx[self.tail] = write_idx;
        self.deque_pos[self.tail] = sample_pos;
        self.tail = (self.tail + 1) % MAX_LOOKAHEAD_SAMPLES;
        self.len += 1;

        self.ring[self.deque_idx[self.head]]
    }
}

const MAX_BOXCAR: usize = 324;
const MIN_GAIN_LN: f32 = -4.605_170_2;

#[derive(Clone, Copy)]
struct BoxcarSmoother {
    buf: [f64; MAX_BOXCAR],
    write_idx: usize,
    sum: f64,
    shadow_sum: f64,
    shadow_count: usize,
    last_len: usize,
}

impl BoxcarSmoother {
    const EMPTY: Self = Self {
        buf: [0.; MAX_BOXCAR],
        write_idx: 0,
        sum: 0.,
        shadow_sum: 0.,
        shadow_count: 0,
        last_len: 1,
    };

    fn push(&mut self, x: f64, raw_len: usize) -> f64 {
        let len = raw_len.clamp(1, MAX_BOXCAR - 1);
        let i = self.write_idx;
        self.buf[i] = x;
        self.write_idx = (i + 1) % MAX_BOXCAR;
        if len == 1 || len != self.last_len {
            self.last_len = len;
            self.shadow_sum = 0.;
            self.shadow_count = 0;
            if len == 1 {
                self.sum = x;
                return x;
            }
            self.sum = (0..len)
                .map(|k| self.buf[(i + MAX_BOXCAR - k) % MAX_BOXCAR])
                .sum();
        } else {
            self.sum += x - self.buf[(i + MAX_BOXCAR - len) % MAX_BOXCAR];
            // Rebase once per window without a periodic O(len) rescan.
            self.shadow_sum += x;
            self.shadow_count += 1;
            if self.shadow_count >= len {
                self.sum = self.shadow_sum;
                self.shadow_sum = 0.;
                self.shadow_count = 0;
            }
        }
        (self.sum / len as f64).min(0.)
    }

    fn is_settled(&self) -> bool {
        // All entries are nonpositive, so this also bounds each active tap.
        self.sum.abs() < 1e-4
    }
}

// 32-tap Kaiser-windowed sinc (beta 5.5), symmetric about 3.5 input samples.
#[allow(clippy::excessive_precision)]
const TP_PHASES: [[f32; 8]; 4] = [
    [
        -0.000_736_376,
        0.008_582_075,
        -0.035_099_794,
        0.122_478_925,
        0.972_100_259,
        -0.087_466_776,
        0.025_620_320,
        -0.005_478_632,
    ],
    [
        -0.004_163_442,
        0.030_839_805,
        -0.114_695_486,
        0.440_706_951,
        0.765_796_185,
        -0.154_894_996,
        0.044_262_507,
        -0.007_851_525,
    ],
    [
        -0.007_851_525,
        0.044_262_507,
        -0.154_894_996,
        0.765_796_185,
        0.440_706_951,
        -0.114_695_486,
        0.030_839_805,
        -0.004_163_442,
    ],
    [
        -0.005_478_632,
        0.025_620_320,
        -0.087_466_776,
        0.972_100_259,
        0.122_478_925,
        -0.035_099_794,
        0.008_582_075,
        -0.000_736_376,
    ],
];

#[derive(Default, Clone, Copy)]
struct LinearTPDetector4x {
    ring: [f32; 8],
    idx: usize,
}

impl LinearTPDetector4x {
    fn push_peak(&mut self, x: f32) -> f32 {
        self.ring[self.idx] = x;
        self.idx = (self.idx + 1) % 8;
        let mut peak = x.abs();
        for phase in TP_PHASES {
            let mut y = 0.;
            for (k, tap) in phase.iter().enumerate() {
                y += tap * self.ring[(self.idx + k) % 8];
            }
            peak = peak.max(y.abs());
        }
        peak
    }
}

fn linked(peaks: [f32; 2], link: f32) -> [f32; 2] {
    let max = peaks[0].max(peaks[1]);
    peaks.map(|x| x + (max - x) * link)
}

fn follow(env: &mut f32, target: f32, attack: f32, release: f32) {
    let alpha = if target < *env { attack } else { release };
    *env = if alpha == 1. {
        target
    } else {
        flush_denormal((*env + alpha * (target - *env)).clamp(MIN_GAIN_LN, 0.))
    };
}

/// Stereo limiter with a finite lookahead ramp and log-domain release.
pub struct LimiterStereo {
    delay_l: [f32; MAX_LOOKAHEAD_SAMPLES],
    delay_r: [f32; MAX_LOOKAHEAD_SAMPLES],
    dry_l: [f32; MAX_LOOKAHEAD_SAMPLES],
    dry_r: [f32; MAX_LOOKAHEAD_SAMPLES],
    write_idx: usize,
    sample_pos: u64,
    peak_deque_l: RingMaxDeque,
    peak_deque_r: RingMaxDeque,
    was_true_peak: bool,
    was_soft: bool,
    tp_det: [LinearTPDetector4x; 2],
    clip_os: [Oversampler4x; 2],
    dry_os: [Oversampler4x; 2],
    adaa: [TanhAdaa2; 2],
    fast_env_ln: [f32; 2],
    slow_env_ln: [f32; 2],
    rms_sq: [f32; 2],
    sust_pk: [f32; 2],
    s_curve_b1: [BoxcarSmoother; 2],
    s_curve_b2: [BoxcarSmoother; 2],
    dc_blocker: DcBlocker,
    sample_rate: f32,
    idle_samples: u32,
}

impl LimiterStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            delay_l: [0.0; MAX_LOOKAHEAD_SAMPLES],
            delay_r: [0.0; MAX_LOOKAHEAD_SAMPLES],
            dry_l: [0.0; MAX_LOOKAHEAD_SAMPLES],
            dry_r: [0.0; MAX_LOOKAHEAD_SAMPLES],
            write_idx: 0,
            sample_pos: 0,
            peak_deque_l: RingMaxDeque::new(),
            peak_deque_r: RingMaxDeque::new(),
            was_true_peak: false,
            was_soft: false,
            tp_det: [LinearTPDetector4x::default(); 2],
            clip_os: [Oversampler4x::new(); 2],
            dry_os: [Oversampler4x::new(); 2],
            adaa: [TanhAdaa2::default(); 2],
            fast_env_ln: [0.0; 2],
            slow_env_ln: [0.0; 2],
            rms_sq: [0.0; 2],
            sust_pk: [0.0; 2],
            s_curve_b1: [BoxcarSmoother::EMPTY; 2],
            s_curve_b2: [BoxcarSmoother::EMPTY; 2],
            dc_blocker: DcBlocker::new(sr),
            sample_rate: sr,
            idle_samples: 1024,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.dc_blocker.set_sample_rate(sr);
    }

    pub fn reset(&mut self) {
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.dry_l.fill(0.0);
        self.dry_r.fill(0.0);
        self.write_idx = 0;
        self.sample_pos = 0;
        self.was_true_peak = false;
        self.was_soft = false;
        self.peak_deque_l.reset();
        self.peak_deque_r.reset();
        for ch in 0..2 {
            self.tp_det[ch] = LinearTPDetector4x::default();
            self.clip_os[ch].reset();
            self.dry_os[ch].reset();
            self.adaa[ch].reset();
        }
        self.fast_env_ln = [0.0; 2];
        self.slow_env_ln = [0.0; 2];
        self.rms_sq = [0.0; 2];
        self.sust_pk = [0.0; 2];
        self.s_curve_b1 = [BoxcarSmoother::EMPTY; 2];
        self.s_curve_b2 = [BoxcarSmoother::EMPTY; 2];
        self.dc_blocker.reset();
        self.idle_samples = 1024;
    }

    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        true_peak: bool,
        dc_block: bool,
    ) -> (f32, f32, f32) {
        let clean = |x: f32| flush_denormal(x).clamp(-1e12, 1e12);
        let (in_l, in_r) = (clean(in_l), clean(in_r));
        if track_idle(&mut self.idle_samples, in_l, in_r) && self.idle_samples > 768 {
            if self.sample_pos == 0 {
                return (0., 0., 0.);
            }
            if (!dc_block || self.dc_blocker.is_settled())
                && (0..2).all(|ch| {
                    self.fast_env_ln[ch] > -1e-4
                        && self.slow_env_ln[ch] > -1e-4
                        && self.rms_sq[ch] < 1e-12
                        && self.sust_pk[ch] < 1e-6
                        && self.s_curve_b1[ch].is_settled()
                        && self.s_curve_b2[ch].is_settled()
                })
            {
                self.reset();
                return (0., 0., 0.);
            }
        }

        let p = p.map(flush_denormal);
        let eq = eq.map(flush_denormal);
        let (wet_l, wet_r) = if dc_block {
            self.dc_blocker.process(in_l, in_r)
        } else {
            self.dc_blocker.reset();
            (in_l, in_r)
        };

        let gain_db = limiter_gain_db(p[0]);
        let gain_lin = 10.0_f32.powf(gain_db * 0.05);
        let ceil_db = limiter_ceil_db(p[1]);
        let ceil_lin = 10.0_f32.powf(ceil_db * 0.05).clamp(0.05, MAX_CEIL_LIN);
        let lookahead_ms = limiter_lookahead_ms(p[2]);
        let mix = p[3].clamp(0.0, 1.0);

        let release_ms = limiter_release_ms(eq[0]);
        let knee = eq[1].clamp(0.0, 1.0);
        let link = eq[2].clamp(0.0, 1.0);
        let punch = eq[3].clamp(0.0, 1.0);

        let driven_l = wet_l * gain_lin;
        let driven_r = wet_r * gain_lin;

        let lookahead_samples = limiter_lookahead_samples(self.sample_rate, p[2]) as usize;

        self.delay_l[self.write_idx] = driven_l;
        self.delay_r[self.write_idx] = driven_r;
        self.dry_l[self.write_idx] = in_l;
        self.dry_r[self.write_idx] = in_r;

        // Clear inactive histories once on bypass so automation cannot
        // replay a previous transient when returning to the other path.
        if self.was_true_peak != true_peak {
            self.tp_det = [LinearTPDetector4x::default(); 2];
            for ch in 0..2 {
                self.clip_os[ch].reset();
                self.dry_os[ch].reset();
            }
            self.was_true_peak = true_peak;
        }
        let soft = !true_peak && knee > 1e-4;
        if self.was_soft && !soft {
            self.adaa = [TanhAdaa2::default(); 2];
        }
        self.was_soft = soft;

        let (det_l, det_r) = if true_peak {
            (
                self.tp_det[0].push_peak(driven_l),
                self.tp_det[1].push_peak(driven_r),
            )
        } else {
            (driven_l.abs(), driven_r.abs())
        };
        let min_hold = ((0.0015 * self.sample_rate).round() as usize).max(1);
        let win_len = (lookahead_samples + 1)
            .max(min_hold)
            .min(MAX_LOOKAHEAD_SAMPLES - 1);
        let max_l = self
            .peak_deque_l
            .push_and_max(self.write_idx, self.sample_pos, det_l, win_len);
        let max_r = self
            .peak_deque_r
            .push_and_max(self.write_idx, self.sample_pos, det_r, win_len);

        let win_peaks = linked([max_l, max_r], link);
        let det = linked([det_l, det_r], link);
        let alpha = |seconds: f32| 1. - (-1. / (seconds * self.sample_rate)).exp();
        let rms_alpha = alpha(0.080);
        let pk_rel = alpha(0.060);
        let slow_att = alpha(0.045);
        let slow_rel = alpha((release_ms * 1.8 * 0.001).max(0.040));
        let fast_rel = alpha((release_ms * 0.18 * 0.001).max(0.004));
        let taper = (1. - lookahead_ms).clamp(0., 1.);
        let att_s = if true_peak {
            0.
        } else {
            (0.00035 + punch * 0.00065) * taper * taper
        };
        let fast_att = if att_s <= 1e-6 { 1. } else { alpha(att_s) };

        for (sq, x) in self.rms_sq.iter_mut().zip([driven_l, driven_r]) {
            *sq = flush_denormal(*sq + rms_alpha * (x * x - *sq));
        }
        let rms = linked(
            self.rms_sq
                .map(|sq| sq.max(0.).sqrt() * std::f32::consts::SQRT_2),
            link,
        );
        let required = |peak: f32| (ceil_lin / peak.max(1e-9)).min(1.).ln().max(MIN_GAIN_LN);

        // Reserve four samples for the FIR. The two boxcars reach the full
        // reduction in exactly (m1 - 1) + (m2 - 1) samples.
        let span = if true_peak {
            lookahead_samples.saturating_sub(4)
        } else {
            lookahead_samples
        };
        let m1 = span / 2 + 1;
        let m2 = span - span / 2 + 1;
        let mut gain = [0.; 2];
        for ch in 0..2 {
            let pk = self.sust_pk[ch];
            self.sust_pk[ch] = flush_denormal(det[ch].max(pk + pk_rel * (det[ch] - pk)));
            follow(
                &mut self.slow_env_ln[ch],
                required(rms[ch].max(self.sust_pk[ch])),
                slow_att,
                slow_rel,
            );
            follow(
                &mut self.fast_env_ln[ch],
                required(win_peaks[ch]),
                fast_att,
                fast_rel,
            );
            let combined = self.fast_env_ln[ch].min(self.slow_env_ln[ch]);
            let first = self.s_curve_b1[ch].push(combined as f64, m1);
            let smoothed = self.s_curve_b2[ch].push(first, m2) as f32;
            gain[ch] = smoothed.exp().clamp(0.01, 1.);
        }

        let read_idx =
            (self.write_idx + MAX_LOOKAHEAD_SAMPLES - lookahead_samples) % MAX_LOOKAHEAD_SAMPLES;
        let dl = self.delay_l[read_idx];
        let dr = self.delay_r[read_idx];
        let dry_l = self.dry_l[read_idx];
        let dry_r = self.dry_r[read_idx];

        self.write_idx = (self.write_idx + 1) % MAX_LOOKAHEAD_SAMPLES;
        self.sample_pos = self.sample_pos.wrapping_add(1);

        let att_l = dl * gain[0];
        let att_r = dr * gain[1];

        let mut clipped = [0.0_f32; 2];
        let inv_ceil = 1.0 / ceil_lin;
        for (ch, &x) in [att_l, att_r].iter().enumerate() {
            let saturate = |s: f32, adaa: Option<&mut TanhAdaa2>| {
                let hard = s.clamp(-ceil_lin, ceil_lin);
                if knee <= 1e-4 {
                    return hard;
                }
                let u = s * inv_ceil;
                let soft = ceil_lin
                    * match adaa {
                        Some(a) => a.process(u as f64) as f32,
                        None => u.tanh(),
                    };
                (hard + (soft - hard) * knee).clamp(-ceil_lin, ceil_lin)
            };
            // Avoid allpass phase dispersion after linear-phase detection.
            clipped[ch] = if true_peak {
                saturate(x, None)
            } else {
                let adaa = &mut self.adaa[ch];
                self.clip_os[ch]
                    .process_sample(x, |s| saturate(s, Some(adaa)))
                    .clamp(-ceil_lin, ceil_lin)
            };
            if mix < 0.999 {
                let dry = [dry_l, dry_r][ch];
                let aligned = if true_peak {
                    dry
                } else {
                    self.dry_os[ch].process_sample(dry, |s| s)
                };
                clipped[ch] = aligned + (clipped[ch] - aligned) * mix;
            }
        }
        let [out_l, out_r] = clipped;

        let gr_env = 1.0 - gain[0].min(gain[1]);
        let pre_clip_pk = att_l.abs().max(att_r.abs());
        let clip_gr = if pre_clip_pk > ceil_lin {
            ((pre_clip_pk - ceil_lin) / pre_clip_pk.max(1e-6)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let activity = (gr_env.max(clip_gr) * mix).clamp(0.0, 1.0);

        (flush_denormal(out_l), flush_denormal(out_r), activity)
    }
}
