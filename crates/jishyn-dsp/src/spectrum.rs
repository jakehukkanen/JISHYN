//! Shared display analysis. All frequency mapping is prepared outside process().
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const SPECTRUM_DISPLAY_BINS: usize = 256;
type Trace = [f32; SPECTRUM_DISPLAY_BINS];

pub fn bin_hz(i: usize) -> f32 {
    20. * 1000f32.powf(i as f32 / (SPECTRUM_DISPLAY_BINS - 1) as f32)
}

pub(crate) struct SpectrumPlan {
    centers: Trace,
    nyquist: usize,
    sr: f32,
}

impl SpectrumPlan {
    pub fn new(n: usize, sr: f32) -> Self {
        Self {
            centers: std::array::from_fn(|i| bin_hz(i) * n as f32 / sr),
            nyquist: n / 2,
            sr,
        }
    }

    /// Interpolate power below one FFT bin. Above it, integrate fractional
    /// overlaps with FFT cells so a moving boundary never drops a whole bin.
    pub fn powers(&self, power: impl Fn(usize) -> f32) -> Trace {
        let ratio = 1000_f32.powf(0.5 / (SPECTRUM_DISPLAY_BINS - 1) as f32);
        self.centers.map(|x| {
            if x > self.nyquist as f32 {
                return 0.;
            }
            let width = x * (ratio - ratio.recip());
            let half = width.max(1.) * 0.5;
            let lo = x - half;
            let hi = x + half;
            let mut sum = 0.;
            for k in (lo + 0.5) as usize..=((hi + 0.5) as usize).min(self.nyquist) {
                let weight = hi.min(k as f32 + 0.5) - lo.max(k as f32 - 0.5);
                sum += weight * power(k);
            }
            if sum.is_finite() {
                sum.max(0.) / (2. * half)
            } else {
                0.
            }
        })
    }

    /// Hann amplitude calibration, then exponential attack/release in display
    /// space. EQ stores dB, the two STFT scopes store normalized levels.
    pub fn publish(
        &self,
        powers: &Trace,
        slots: &[AtomicU32; SPECTRUM_DISPLAY_BINS],
        hop: usize,
        db: bool,
    ) {
        let coeff = |seconds: f32| 1. - (-(hop as f32) / (seconds * self.sr)).exp();
        let attack = coeff(0.015);
        let release = coeff(0.300);
        for (i, slot) in slots.iter().enumerate() {
            // Adjacent centers span ~1/12 octave. Fade the kernel in above 1 kHz.
            let w = 0.25
                * ((self.centers[i] * self.sr / self.nyquist as f32 / 2. - 1000.) / 1000.)
                    .clamp(0., 1.);
            let power = powers[i] * (1. - 2. * w)
                + w * (powers[i.saturating_sub(1)] + powers[(i + 1).min(powers.len() - 1)]);
            let level = 20. * (power.sqrt() * 2. / self.nyquist as f32).max(1e-6).log10();
            let target = if db {
                level
            } else {
                (1. + level / 72.).clamp(0., 1.)
            };
            let old = f32::from_bits(slot.load(Relaxed));
            let next = old + (target - old) * if target > old { attack } else { release };
            slot.store(if next.is_normal() { next } else { 0. }.to_bits(), Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolates_and_averages_power() {
        let plan = SpectrumPlan::new(4096, 48000.);
        let ramp = plan.powers(|k| k as f32);
        assert!((ramp[0] - plan.centers[0]).abs() < 1e-5);
        let spike = plan.powers(|k| {
            if k == plan.centers[250].round() as usize {
                1.
            } else {
                0.
            }
        });
        assert!(spike[250] > 0. && spike[250] < 0.05);
    }
    #[test]
    fn ballistics_follow_elapsed_time() {
        let plan = SpectrumPlan::new(4096, 48000.);
        let slots = std::array::from_fn(|_| AtomicU32::new(0));
        plan.publish(&[1024. * 1024.; SPECTRUM_DISPLAY_BINS], &slots, 720, false);
        let peak = f32::from_bits(slots[0].load(Relaxed));
        assert!((peak - (1. - (-1f32).exp())).abs() < 1e-5);
        plan.publish(&[0.; SPECTRUM_DISPLAY_BINS], &slots, 14400, false);
        assert!((f32::from_bits(slots[0].load(Relaxed)) - peak * (-1f32).exp()).abs() < 1e-5);
    }
}
