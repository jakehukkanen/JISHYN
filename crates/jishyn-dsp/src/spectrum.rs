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

    /// Hann amplitude calibration, then exponential attack/release in power
    /// space (constant dB/s release independent of the display floor).
    /// EQ stores dB, the two STFT scopes store normalized levels.
    pub fn publish(
        &self,
        powers: &Trace,
        slots: &[AtomicU32; SPECTRUM_DISPLAY_BINS],
        hop: usize,
        db: bool,
    ) {
        let coeff = |seconds: f32| 1. - (-(hop as f32) / (seconds * self.sr)).exp();
        let attack = coeff(0.050);
        let release = coeff(0.300);
        let scale = (2. / self.nyquist as f32).powi(2);
        for (i, slot) in slots.iter().enumerate() {
            // Adjacent centers span ~1/12 octave. Fade the kernel in above 1 kHz.
            let w = 0.25
                * ((self.centers[i] * self.sr / self.nyquist as f32 / 2. - 1000.) / 1000.)
                    .clamp(0., 1.);
            let power = powers[i] * (1. - 2. * w)
                + w * (powers[i.saturating_sub(1)] + powers[(i + 1).min(powers.len() - 1)]);
            let target_p = (power * scale).max(0.);
            let old = f32::from_bits(slot.load(Relaxed));
            let old_p = if db {
                if old <= -120. || !old.is_finite() {
                    0.
                } else {
                    10f32.powf(old * 0.1)
                }
            } else if old <= 0. || !old.is_finite() {
                0.
            } else {
                10f32.powf((old - 1.) * 7.2)
            };
            let next_p =
                old_p + (target_p - old_p) * if target_p > old_p { attack } else { release };
            let level = 10. * next_p.max(1e-12).log10();
            let next = if db {
                level
            } else {
                (1. + level / 72.).clamp(0., 1.)
            };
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
    fn ballistics_follow_elapsed_time_with_constant_db_release() {
        let plan = SpectrumPlan::new(4096, 48000.);
        let slots = std::array::from_fn(|_| AtomicU32::new((-120f32).to_bits()));
        // One 50 ms attack time constant from silence reaches (1 - 1/e) of unit power.
        plan.publish(&[1024. * 1024.; SPECTRUM_DISPLAY_BINS], &slots, 2400, true);
        let expected_attack_db = 10. * (1. - (-1f32).exp()).log10();
        let peak_db = f32::from_bits(slots[0].load(Relaxed));
        assert!((peak_db - expected_attack_db).abs() < 1e-4);

        // One 300 ms release time constant drops by exactly 10*log10(e) (~4.343 dB),
        // independent of starting level (no fast plunge toward the -120 dB floor).
        slots[1].store((-40f32).to_bits(), Relaxed);
        plan.publish(&[0.; SPECTRUM_DISPLAY_BINS], &slots, 14400, true);
        let expected_drop_db = 10. * std::f32::consts::E.log10();
        let after_peak_db = f32::from_bits(slots[0].load(Relaxed));
        let after_quiet_db = f32::from_bits(slots[1].load(Relaxed));
        assert!(((peak_db - after_peak_db) - expected_drop_db).abs() < 1e-4);
        assert!(((-40. - after_quiet_db) - expected_drop_db).abs() < 1e-4);

        // Normalized STFT mode decays by the exact same constant dB/s rate.
        let norm_slots = std::array::from_fn(|_| AtomicU32::new(1f32.to_bits()));
        plan.publish(&[0.; SPECTRUM_DISPLAY_BINS], &norm_slots, 14400, false);
        let after_norm = f32::from_bits(norm_slots[0].load(Relaxed));
        assert!((after_norm - (1. - expected_drop_db / 72.)).abs() < 1e-4);
    }
}
