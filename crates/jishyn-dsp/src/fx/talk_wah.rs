//! Parallel vocal formants shared by voice filters and the Talk-Wah FX Unit.
use super::flush_denormal;
use crate::filter::{StereoZdfSvf, fast_tanh};
use std::f32::consts::PI;

const ANCHORS: [[f32; 3]; 4] = [
    [170., 821., 2051.],
    [655., 1161., 2304.],
    [724., 1751., 2413.],
    [170., 2212., 3233.],
];
pub const TALK_WAH_BASE_DAMPS: [f32; 3] = [0.14, 0.08, 0.04];
pub const TALK_WAH_PEAK_GAINS: [f32; 3] = [5.623_413, 2.511_886_4, 1.412_537_6];
pub const TALK_WAH_STACK_STAGE_GAIN: f32 = 0.25;

pub fn talk_wah_peak_scale(norm: f32) -> f32 {
    2.5_f32.powf((norm.clamp(0., 1.) - 0.5) * 2.)
}
pub fn talk_wah_peak_scale_to_norm(scale: f32) -> f32 {
    (0.5 + 0.5 * scale.clamp(0.4, 2.5).log(2.5)).clamp(0., 1.)
}
pub fn talk_wah_drive_db(norm: f32) -> f32 {
    norm.clamp(0., 1.) * 24.
}
pub fn talk_wah_shift_st(norm: f32) -> f32 {
    norm.clamp(0., 1.) * 24. - 12.
}

pub fn talk_wah_freqs_hz(mouth: f32, size: f32, shift_st: f32, sample_rate: f32) -> [f32; 3] {
    let pos = mouth.clamp(0., 1.) * 3.;
    let seg = (pos as usize).min(2);
    let frac = pos - seg as f32;
    let shift = 2_f32.powf(shift_st.clamp(-24., 24.) / 12.);
    let mut f = std::array::from_fn(|k| {
        let a = ANCHORS[seg][k];
        a * (ANCHORS[seg + 1][k] / a).powf(frac)
    });
    f[0] *= 2_f32.powf((size.clamp(0., 1.) - 0.5) * 20. / 12.);
    f.map(|hz| (hz * shift).clamp(20., (sample_rate.max(1000.) * 0.45).min(18000.)))
}

fn dampings(peak: f32) -> [f32; 3] {
    let q = talk_wah_peak_scale(peak);
    TALK_WAH_BASE_DAMPS.map(|d| (d / q).clamp(0.012, 1.))
}

/// Pre-scale by damping for unity peak response without nonlinear state limiting.
#[inline]
pub fn talk_wah_svf_step(g: f32, d: f32, x: f32, ic1: &mut f32, ic2: &mut f32) -> f32 {
    let a1 = 1. / (1. + g * (g + d));
    let a2 = g * a1;
    let a3 = g * a2;
    let v3 = x * d - *ic2;
    let v1 = a1 * *ic1 + a2 * v3;
    let v2 = *ic2 + a2 * *ic1 + a3 * v3;
    *ic1 = flush_denormal((2. * v1 - *ic1).clamp(-64., 64.));
    *ic2 = flush_denormal((2. * v2 - *ic2).clamp(-64., 64.));
    v1
}

pub(crate) struct Formants {
    g: [f32; 3],
    d: [f32; 3],
    diff_gain: f32,
}
impl Formants {
    pub(crate) fn new(mouth: f32, size: f32, shift_st: f32, peak: f32, sr: f32) -> Self {
        Self {
            g: talk_wah_freqs_hz(mouth, size, shift_st, sr).map(|hz| (PI * hz / sr).tan()),
            d: dampings(peak),
            diff_gain: sr / (2. * PI * 900.),
        }
    }
    pub(crate) fn bank(&self, states: &mut [StereoZdfSvf], input: [f32; 2], gain: f32) -> [f32; 2] {
        let mut wet = [0.; 2];
        for (k, state) in states.iter_mut().take(3).enumerate() {
            for ch in 0..2 {
                wet[ch] += TALK_WAH_PEAK_GAINS[k]
                    * talk_wah_svf_step(
                        self.g[k],
                        self.d[k],
                        input[ch],
                        &mut state.ic1eq[ch],
                        &mut state.ic2eq[ch],
                    );
            }
        }
        wet.map(|x| x * gain)
    }
    pub(crate) fn finish(
        &self,
        dry: [f32; 2],
        wet: [f32; 2],
        prev: &mut [f32; 2],
        bright: f32,
        mix: f32,
    ) -> (f32, f32) {
        let mut out = [0.; 2];
        for ch in 0..2 {
            let diff = self.diff_gain * (wet[ch] - prev[ch]);
            prev[ch] = wet[ch];
            out[ch] = flush_denormal(
                dry[ch] * (1. - mix) + (wet[ch] * (1. - bright) + diff * bright) * mix,
            );
        }
        (out[0], out[1])
    }
}

pub struct TalkWahStereo {
    sr: f32,
    coeff: f32,
    smooth: Option<[f32; 7]>,
    states: [StereoZdfSvf; 3],
    prev: [f32; 2],
}
impl TalkWahStereo {
    pub fn new(sr: f32) -> Self {
        let mut engine = Self {
            sr,
            coeff: 0.,
            smooth: None,
            states: Default::default(),
            prev: [0.; 2],
        };
        engine.set_sample_rate(sr);
        engine
    }
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = sr.max(1000.);
        self.coeff = 1. - (-1. / (0.004 * self.sr)).exp();
    }
    pub fn reset(&mut self) {
        self.states = Default::default();
        self.prev = [0.; 2];
        self.smooth = None;
    }

    /// The first stage owns smoothing and the final differentiator memory.
    /// Compute coefficients once per stereo sample for the entire cascade.
    pub fn process_stacked<'a>(
        mut stages: impl Iterator<Item = &'a mut Self>,
        l: f32,
        r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        bright: bool,
    ) -> (f32, f32, f32) {
        let Some(first) = stages.next() else {
            return (l, r, 0.);
        };
        let targets = [
            p[0],
            p[1],
            p[2],
            p[3],
            eq[0],
            eq[1],
            u8::from(bright) as f32,
        ]
        .map(|v| v.clamp(0., 1.));
        let smooth = first.smooth.get_or_insert(targets);
        for (s, t) in smooth.iter_mut().zip(targets) {
            *s += first.coeff * (t - *s);
            if (*s - t).abs() < 1e-5 {
                *s = t;
            }
        }
        let [mouth, size, mix, shift, peak, drive, brightness] = *smooth;
        let bank = Formants::new(mouth, size, talk_wah_shift_st(shift), peak, first.sr);
        let dry = [l, r];
        let input = if drive > 1e-4 {
            let gain = 10_f32.powf(talk_wah_drive_db(drive) * 0.05);
            dry.map(|x| fast_tanh(x * gain))
        } else {
            dry
        };
        let mut wet = bank.bank(&mut first.states, input, 1.);
        for stage in stages {
            wet = bank.bank(&mut stage.states, wet, TALK_WAH_STACK_STAGE_GAIN);
        }
        let (l, r) = bank.finish(dry, wet, &mut first.prev, brightness, mix);
        (l, r, l.abs().max(r.abs()).min(1.) * mix)
    }
}

/// Complex parallel sum retains the phase cancellation between formants.
pub fn evaluate_talk_wah_response_db(
    freq_hz: f32,
    freqs: [f32; 3],
    peak: f32,
    bright: f32,
    mix: f32,
    stack: u8,
) -> f32 {
    let freq = freq_hz.clamp(20., 20000.);
    let mut h = (0., 0.);
    for ((f, d), gain) in freqs
        .into_iter()
        .zip(dampings(peak))
        .zip(TALK_WAH_PEAK_GAINS)
    {
        let w = freq / f;
        let u = 1. - w * w;
        let v = d * w;
        let scale = gain * v / (u * u + v * v).max(1e-12);
        h.0 += scale * v;
        h.1 += scale * u;
    }
    let mul = |(a, b): (f32, f32), (c, d): (f32, f32)| (a * c - b * d, a * d + b * c);
    let mut wet = h;
    for _ in 1..stack.clamp(1, 4) {
        wet = mul(
            wet,
            (
                h.0 * TALK_WAH_STACK_STAGE_GAIN,
                h.1 * TALK_WAH_STACK_STAGE_GAIN,
            ),
        );
    }
    let (re, im) = mul(wet, (1. - bright, bright * freq / 900.));
    (20. * (1. - mix + mix * re).hypot(mix * im).max(1e-4).log10()).clamp(-36., 24.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vowel_anchors_size_and_shift() {
        for (i, anchor) in ANCHORS.into_iter().enumerate() {
            let mouth = i as f32 / 3.0;
            let at = |size, shift| talk_wah_freqs_hz(mouth, size, shift, 48000.0);
            for (shift, ratio) in [(0.5, 1.0), (0.0, 0.5), (1.0, 2.0)] {
                for (hz, expected) in at(0.5, talk_wah_shift_st(shift)).into_iter().zip(anchor) {
                    assert!((hz - expected * ratio).abs() < 0.1);
                }
            }
            let low = at(0.0, 0.0);
            let high = at(1.0, 0.0);
            assert!((12.0 * (high[0] / low[0]).log2() - 20.0).abs() < 1e-4);
            assert_eq!(low[1..], high[1..]);
        }
    }
}
