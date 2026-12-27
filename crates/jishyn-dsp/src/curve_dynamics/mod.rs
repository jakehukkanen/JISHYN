//! Dual dB transfer curves and stereo single- and multiband dynamics.
mod band;
mod multiband;
mod transfer;
use crate::serde_lenient::finite_clamped;
pub use band::*;
pub use multiband::*;
pub use transfer::*;

fn unit(x: f32) -> f32 {
    finite_clamped(x, 0., 0., 1.)
}
fn rate(sr: f32) -> f32 {
    finite_clamped(sr, 48000., 8000., 768000.)
}

pub const MAX_CURVE_LOOKAHEAD_SAMPLES: usize = 2048;
pub fn curve_lookahead_samples(sr: f32, norm: f32) -> u32 {
    ((rate(sr) * curve_lookahead_ms(norm) * 0.001).round() as u32)
        .min(MAX_CURVE_LOOKAHEAD_SAMPLES as u32 - 1)
}

pub fn curve_gain_db(norm: f32) -> f32 {
    -24.0 + 48.0 * unit(norm)
}
pub fn curve_gain_to_norm(value: f32) -> f32 {
    unit((value + 24.0) / 48.0)
}
pub fn curve_attack_ms(norm: f32) -> f32 {
    0.1 * 2500.0_f32.powf(unit(norm))
}
pub fn curve_attack_to_norm(value: f32) -> f32 {
    unit((value / 0.1).log(2500.0))
}
pub fn curve_release_ms(norm: f32) -> f32 {
    5.0 * 400.0_f32.powf(unit(norm))
}
pub fn curve_release_to_norm(value: f32) -> f32 {
    unit((value / 5.0).log(400.0))
}
pub fn curve_lookahead_ms(norm: f32) -> f32 {
    10.0 * unit(norm)
}
pub fn curve_lookahead_to_norm(value: f32) -> f32 {
    unit(value / 10.0)
}
pub fn curve_sc_freq_hz(norm: f32) -> f32 {
    20.0 * 1000.0_f32.powf(unit(norm))
}
pub fn curve_sc_freq_to_norm(value: f32) -> f32 {
    unit((value / 20.0).log(1000.0))
}
pub fn curve_width_pct(norm: f32) -> f32 {
    200.0 * unit(norm)
}
pub fn curve_width_to_norm(value: f32) -> f32 {
    unit(value / 200.0)
}
pub fn mb_comp_xover1_hz(norm: f32) -> f32 {
    40.0 * 25.0_f32.powf(unit(norm))
}
pub fn mb_comp_xover1_to_norm(value: f32) -> f32 {
    unit((value / 40.0).log(25.0))
}
pub fn mb_comp_xover2_hz(norm: f32) -> f32 {
    200.0 * 30.0_f32.powf(unit(norm))
}
pub fn mb_comp_xover2_to_norm(value: f32) -> f32 {
    unit((value / 200.0).log(30.0))
}
pub fn mb_comp_xover3_hz(norm: f32) -> f32 {
    1000.0 * 16.0_f32.powf(unit(norm))
}
pub fn mb_comp_xover3_to_norm(value: f32) -> f32 {
    unit((value / 1000.0).log(16.0))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mappings_roundtrip() {
        for i in 0..=100 {
            let n = i as f32 / 100.;
            assert!((curve_gain_to_norm(curve_gain_db(n)) - n).abs() < 1e-6);
            assert!((curve_attack_to_norm(curve_attack_ms(n)) - n).abs() < 1e-6);
            assert!((curve_release_to_norm(curve_release_ms(n)) - n).abs() < 1e-6);
            assert!((curve_lookahead_to_norm(curve_lookahead_ms(n)) - n).abs() < 1e-6);
            assert!((curve_sc_freq_to_norm(curve_sc_freq_hz(n)) - n).abs() < 1e-6);
            assert!((curve_width_to_norm(curve_width_pct(n)) - n).abs() < 1e-6);
            assert!((mb_comp_xover1_to_norm(mb_comp_xover1_hz(n)) - n).abs() < 1e-6);
            assert!((mb_comp_xover2_to_norm(mb_comp_xover2_hz(n)) - n).abs() < 1e-6);
            assert!((mb_comp_xover3_to_norm(mb_comp_xover3_hz(n)) - n).abs() < 1e-6);
        }
        assert_eq!(curve_lookahead_samples(192000., 1.), 1920);
        assert_eq!(curve_lookahead_samples(384000., 1.), 2047);
    }
}
