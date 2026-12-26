use super::*;
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
struct Plan {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
}
pub struct Spectrum {
    plans: [Plan; 4],
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
    power: [Vec<f32>; 3],
    pub peaks: [[f32; 320]; 2],
    pub(super) last: Option<(SpecFftSize, SpecChannel, SpecSmooth, SpecTilt)>,
}
pub fn frequency(i: usize) -> f32 {
    20. * 1000f32.powf(i as f32 / 319.)
}
#[inline]
fn power_db(p: f32) -> f32 {
    10. * p.max(1e-16).log10()
}
/// Monotone cubic Hermite (PCHIP) interpolation in dB between adjacent FFT bins
/// so sub-bin low-frequency traces stay smooth without stair-steps or overshoot.
fn interp_db(power: &[f32], bin: f32, nyquist: usize) -> f32 {
    let b = bin.clamp(0., nyquist as f32);
    let k = (b.floor() as usize).min(nyquist);
    let t = b - k as f32;
    if t <= 0. || k >= nyquist {
        return power_db(power[k]);
    }
    let d0 = power_db(power[k.saturating_sub(1)]);
    let d1 = power_db(power[k]);
    let d2 = power_db(power[k + 1]);
    let d3 = power_db(power[(k + 2).min(nyquist)]);
    let s0 = d1 - d0;
    let s1 = d2 - d1;
    let s2 = d3 - d2;
    let m1 = if s0 * s1 <= 0. {
        0.
    } else {
        2. * s0 * s1 / (s0 + s1)
    };
    let m2 = if s1 * s2 <= 0. {
        0.
    } else {
        2. * s1 * s2 / (s1 + s2)
    };
    let t2 = t * t;
    let t3 = t2 * t;
    (2. * t3 - 3. * t2 + 1.) * d1
        + (t3 - 2. * t2 + t) * m1
        + (-2. * t3 + 3. * t2) * d2
        + (t3 - t2) * m2
}
/// Integrate fractional overlaps with FFT cells so fractional-octave smoothing
/// transitions continuously from low frequencies up to Nyquist.
pub(super) fn integrated_power(power: &[f32], bin: f32, ratio: f32, nyquist: usize) -> f32 {
    let span = bin * (ratio - ratio.recip());
    let half = span.max(1.) * 0.5;
    let lo = bin - half;
    let hi = bin + half;
    let start = (lo + 0.5).max(0.) as usize;
    let end = ((hi + 0.5) as usize).min(nyquist);
    let (mut sum, mut norm) = (0., 0.);
    for (k, &p) in power.iter().enumerate().take(end + 1).skip(start) {
        let weight = (hi.min(k as f32 + 0.5) - lo.max(k as f32 - 0.5)).max(0.);
        sum += weight * p;
        norm += weight;
    }
    if sum.is_finite() && norm > 0. {
        sum.max(0.) / norm
    } else {
        0.
    }
}
impl Spectrum {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        let plans = std::array::from_fn(|i| {
            let n = 2048 << i;
            Plan {
                fft: planner.plan_fft_forward(n),
                window: (0..n)
                    .map(|j| {
                        2. * (1. - (std::f32::consts::TAU * j as f32 / n as f32).cos()) / n as f32
                    })
                    .collect(),
            }
        });
        let len = plans
            .iter()
            .map(|p| p.fft.get_inplace_scratch_len())
            .max()
            .unwrap();
        Self {
            plans,
            buf: vec![Complex32::default(); 16384],
            scratch: vec![Complex32::default(); len],
            power: std::array::from_fn(|_| vec![0.; 8193]),
            peaks: [[-150.; 320]; 2],
            last: None,
        }
    }
    pub fn render(
        &mut self,
        scope: &oscilloscope::Scope,
        sr: f32,
        hop: usize,
        p: &MeterProcessParams,
        s: &mut MeterSnapshot,
    ) {
        let plan = &self.plans[p.spec_fft as usize];
        let n = plan.window.len();
        let key = (p.spec_fft, p.spec_ch, p.spec_smooth, p.spec_tilt);
        let fresh = self.last.is_none_or(|old| old.0 != key.0 || old.1 != key.1);
        if self.last != Some(key) || !p.spec_peak {
            self.peaks = [[-150.; 320]; 2]
        }
        self.last = Some(key);
        let alpha = if fresh {
            1.
        } else {
            1. - (-(hop as f32) / (sr * p.spec_avg_ms * 0.001)).exp()
        };
        let width = [0., 24., 12., 6., 3.][p.spec_smooth as usize];
        let ratio = if width == 0. {
            1000f32.powf(0.5 / 319.)
        } else {
            2f32.powf(0.5 / width)
        };
        for pair in 0..2 {
            if pair == 1 && !p.ext_overlay {
                self.power[2].fill(0.);
                continue;
            }
            // Pack the two real inputs into a complex FFT and separate conjugate pairs.
            let buf = &mut self.buf[..n];
            for (j, v) in buf.iter_mut().enumerate() {
                let x = scope.ago(n - 1 - j);
                *v = Complex32::new(x[2 * pair], x[2 * pair + 1]) * plan.window[j]
            }
            plan.fft.process_with_scratch(buf, &mut self.scratch);
            for k in 0..=n / 2 {
                let a = buf[k];
                let b = buf[(n - k) % n].conj();
                let l = (a + b) * 0.5;
                let r = (a - b) * Complex32::new(0., -0.5);
                let stereo = (l.norm_sqr() + r.norm_sqr()) * 0.5;
                let powers = match p.spec_ch {
                    SpecChannel::Stereo => [stereo, stereo],
                    SpecChannel::Lr => [l.norm_sqr(), r.norm_sqr()],
                    SpecChannel::MidSide => [(l + r).norm_sqr() * 0.25, (l - r).norm_sqr() * 0.25],
                };
                for c in 2 * pair..(2 * pair + 2).min(3) {
                    let v = &mut self.power[c][k];
                    *v += alpha * (if c == 2 { stereo } else { powers[c] } - *v);
                    if *v < 1e-30 {
                        *v = 0.
                    }
                }
            }
        }
        let nyquist = n / 2;
        for i in 0..320 {
            let f = frequency(i);
            let bin = f * n as f32 / sr;
            let tilt = p.spec_tilt as usize as f32 * 1.5 * (f / 1000.).log2();
            for c in 0..3 {
                let power = &self.power[c];
                let raw_db = if bin > nyquist as f32 {
                    -160.
                } else if width == 0. {
                    let lo_f = bin / ratio;
                    let hi_f = (bin * ratio).min(nyquist as f32);
                    let lo = lo_f.ceil() as usize;
                    let hi = (hi_f.floor() as usize).min(nyquist);
                    let edge = interp_db(power, lo_f, nyquist).max(interp_db(power, hi_f, nyquist));
                    if lo <= hi {
                        let inner = power[lo..=hi].iter().copied().fold(0., f32::max);
                        edge.max(power_db(inner))
                    } else {
                        edge
                    }
                } else {
                    power_db(integrated_power(power, bin, ratio, nyquist))
                };
                let db = raw_db + tilt;
                s.spectrum[c][i] = db;
                if c < 2 {
                    self.peaks[c][i] = self.peaks[c][i].max(db)
                }
            }
        }
        s.peaks = self.peaks;
    }
}
