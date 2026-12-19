//! Monophonic, six-layer drum synthesis. Parameters and curves latch at trigger.
//!
//! # Six-layer allocation and retrigger test
//!
//! The standalone test binary isolates the global allocator from other tests.
//!
//! ```rust,standalone_crate
//! use jishyn_dsp::shynkick::*;
//! #[global_allocator]
//! static GUARD: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
//!
//! let mut engine = ShynkickEngine::default();
//! let (mut writer, reader) = MsegPublisher::new(Default::default());
//! let bank = reader.snapshot();
//! writer.publish(bank);
//! for (i, p) in engine.params.layers.iter_mut().enumerate() {
//!     *p = ShynkickLayerParams::new(if i % 2 == 0 {
//!         LayerKind::Osc
//!     } else {
//!         LayerKind::NoiseClap
//!     });
//!     p.filter = [
//!         DrumFilterMode::LP12,
//!         DrumFilterMode::LP24,
//!         DrumFilterMode::HP12,
//!         DrumFilterMode::HP24,
//!         DrumFilterMode::BP12,
//!         DrumFilterMode::Notch,
//!     ][i];
//!     p.noise_mode = NoiseClapMode::Clap;
//!     p.osc_mode = [OscMode::Sine, OscMode::Harmonic, OscMode::FmPair][i / 2];
//!     p.resonance = 0.95;
//! }
//! assert_no_alloc::assert_no_alloc(|| {
//!     engine.trigger(36, 1., &reader.snapshot());
//!     for i in 0..4096 {
//!         if i == 2048 {
//!             engine.trigger(48, 0.8, &bank)
//!         }
//!         assert!(
//!             engine
//!                 .process_sample()
//!                 .into_iter()
//!                 .flatten()
//!                 .all(f32::is_finite)
//!         );
//!     }
//! });
//! assert!(engine.telemetry.peaks().iter().all(|&x| x > 0.));
//! assert!(engine.telemetry.snapshot().iter().any(|&x| x != 0.));
//! ```
mod clap_noise;
mod engine;
mod mseg;
mod osc;
pub mod reference;
mod sample_bank;
mod sampler;

pub use clap_noise::*;
pub use engine::*;
pub use mseg::*;
pub use osc::*;
pub use reference::*;
pub use sample_bank::*;
pub use sampler::*;

use crate::fx::flush_denormal;

pub const SHYNKICK_MAX_LAYERS: usize = 6;
pub const MAX_SHYNKICK_MSEG_NODES: usize = 32;
pub const SHYNKICK_WAVEFORM_LEN: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Off,
    Osc,
    NoiseClap,
    Sampler,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscMode {
    Sine,
    Harmonic,
    Triangle,
    Saw,
    FmPair,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseColor {
    White,
    Pink,
    Brown,
    Velvet,
    Crackle,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseClapMode {
    Noise,
    Clap,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerBusDest {
    BusA,
    BusB,
    BusC,
    Direct,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrumFilterMode {
    Bypass,
    LP12,
    LP24,
    HP12,
    HP24,
    BP12,
    Notch,
}

fn rate(sr: f32) -> f32 {
    if sr.is_finite() && sr >= 8000. {
        sr.min(768000.)
    } else {
        44100.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sweep(a: f32, b: f32, tension: f32) -> DrumMsegCurve {
        DrumMsegCurve::new(
            &[
                DrumMsegNode {
                    time_ms: 0.,
                    value: a,
                    tension,
                },
                DrumMsegNode {
                    time_ms: 10.,
                    value: b,
                    tension: 0.,
                },
            ],
            420.,
        )
    }
    #[test]
    fn pitch_midpoint() {
        let c = sweep(100., 400., 0.);
        assert!((evaluate_pitch_hz(&c, 5.) - 200.).abs() < 1e-3);
        assert_eq!(evaluate_pitch_hz(&c, -1.), 100.);
        assert_eq!(evaluate_cutoff_hz(&c, 20.), 400.);
    }
    #[test]
    fn zero_crossing_roundtrip() {
        for sr in [44100., 48000., 96000.] {
            for c in [
                sweep(100., 400., 0.),
                sweep(1000., 35., -0.7),
                sweep(25., 150., 0.9),
            ] {
                for phase in [0., 12., 90., 179., 180., 217., 359.] {
                    let t = first_zero_crossing_ms(&c, phase, sr);
                    let recovered = phase_for_zero_crossing_ms(&c, t, sr);
                    assert!((first_zero_crossing_ms(&c, recovered, sr) - t).abs() < 1e-4);
                    assert!(((recovered - phase + 90.).rem_euclid(180.) - 90.).abs() < 1e-3);
                }
            }
        }
    }
    #[test]
    fn sample_rate_invariance() {
        fn rms(sr: f32) -> f32 {
            let mut engine = ShynkickEngine::default();
            engine.set_sample_rate(sr);
            engine.trigger(36, 1., &Default::default());
            let n = (sr * 0.42) as usize;
            let power = (0..n)
                .map(|_| engine.process_sample()[0][0].powi(2))
                .sum::<f32>();
            assert_eq!(engine.process_sample(), [[0.; 2]; 4]);
            (power / n as f32).sqrt()
        }
        let a = rms(44100.);
        assert!(a > 0.1 && (a - rms(96000.)).abs() < 0.001);
    }
}
