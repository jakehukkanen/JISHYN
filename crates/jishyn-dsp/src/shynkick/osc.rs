use super::*;
use std::f64::consts::TAU;

#[derive(Default)]
pub struct DrumOscState {
    phase: f64,
    mod_phase: f64,
}

pub fn keytrack_ratio(p: &ShynkickLayerParams, note: u8) -> f32 {
    let tracking = if p.keytrack {
        note as f32 - p.root_midi as f32
    } else {
        0.
    };
    ((tracking
        + flush_denormal(p.tune_st).clamp(-48., 48.)
        + flush_denormal(p.fine_cents).clamp(-100., 100.) / 100.)
        / 12.)
        .exp2()
}
pub(super) fn attack(t_ms: f32) -> f32 {
    (t_ms / 0.25).clamp(0., 1.)
}

impl DrumOscState {
    pub fn reset(&mut self, phase_deg: f32) {
        self.phase = flush_denormal(phase_deg).clamp(0., 360.) as f64 / 360. % 1.;
        self.mod_phase = 0.;
    }
    pub fn sample(&mut self, p: &ShynkickLayerParams, hz: f32, sr: f32) -> f32 {
        let inc = flush_denormal(hz).clamp(0., 20000.) as f64 / rate(sr) as f64;
        let angle = self.phase * TAU;
        let out = match p.osc_mode {
            OscMode::Sine => angle.sin(),
            OscMode::Triangle => 1. - 4. * (self.phase - 0.5).abs(),
            OscMode::Saw => 2. * self.phase - 1.,
            OscMode::Harmonic => {
                let amount = flush_denormal(p.harm_amount).clamp(0., 1.) as f64;
                let tilt = flush_denormal(p.harm_tilt).clamp(-1., 1.) as f64;
                let mut sum = angle.sin();
                let mut norm = 1.;
                for k in 2..=9 {
                    let h = k as f64;
                    if h * inc >= 0.5 {
                        break;
                    }
                    let gain = amount * h.powf(tilt - 1.);
                    sum += gain * (angle * h).sin();
                    norm += gain;
                }
                sum / norm
            }
            OscMode::FmPair => {
                let modulation =
                    (TAU * self.mod_phase).sin() * flush_denormal(p.fm_index).clamp(0., 10.) as f64;
                self.mod_phase = (self.mod_phase
                    + inc * flush_denormal(p.fm_ratio).clamp(0.25, 16.) as f64)
                    .fract();
                (angle + modulation).sin()
            }
        };
        self.phase = (self.phase + inc).fract();
        flush_denormal(out as f32)
    }
}
