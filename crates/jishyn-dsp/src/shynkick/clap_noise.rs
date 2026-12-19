use super::*;

pub struct ClapNoiseState {
    seed: u32,
    offsets: [u32; 6],
    taps: usize,
    cursor: u32,
    pink: [f32; 3],
    brown: f32,
    poles: [f32; 4],
    held: f32,
    phase: f32,
    pub pitch_ratio: f32,
    pub gain: f32,
    pub(super) timing: f32,
}
impl Default for ClapNoiseState {
    fn default() -> Self {
        Self::new(1)
    }
}
impl ClapNoiseState {
    pub fn new(seed: u32) -> Self {
        Self {
            seed: seed.max(1),
            offsets: [0; 6],
            taps: 0,
            cursor: 0,
            pink: [0.; 3],
            brown: 0.,
            poles: [0.; 4],
            held: 0.,
            phase: 1.,
            pitch_ratio: 1.,
            gain: 1.,
            timing: 1.,
        }
    }
    fn random(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x as f32 * (2. / u32::MAX as f32) - 1.
    }
    pub fn trigger(&mut self, p: &ShynkickLayerParams, sr: f32) {
        *self = Self::new(self.seed);
        let sr = rate(sr);
        let depth = flush_denormal(p.humanize).clamp(0., 1.) * 0.05;
        self.pitch_ratio += depth * self.random();
        self.gain += depth * self.random();
        self.timing += depth * self.random();
        self.poles = [40., 400., 4000., 15.].map(|hz| (-std::f32::consts::TAU * hz / sr).exp());
        self.taps = p.taps.clamp(1, 6) as usize;
        let span = flush_denormal(p.spread_ms).clamp(2., 40.) * sr * 0.001 * self.timing;
        let jitter = flush_denormal(p.jitter).clamp(0., 1.);
        for i in 1..self.taps {
            let offset = if i + 1 == self.taps {
                0.
            } else {
                self.random() * 0.4 * jitter
            };
            self.offsets[i] = (span * (i as f32 + offset) / (self.taps - 1) as f32).round() as u32;
        }
    }
    pub fn tap_offsets(&self) -> &[u32] {
        &self.offsets[..self.taps]
    }
    fn envelope(&self, p: &ShynkickLayerParams, sr: f32) -> f32 {
        if p.noise_mode == NoiseClapMode::Noise {
            return 1.;
        }
        // Each onset restarts the decay. Only the most recent tap contributes.
        for (i, &onset) in self.tap_offsets().iter().enumerate().rev() {
            if self.cursor < onset {
                continue;
            }
            let age = (self.cursor - onset) as f32 * 1000. / sr;
            let decay = if i + 1 == self.taps {
                flush_denormal(p.tail_decay_ms).clamp(20., 800.)
            } else {
                1.5
            };
            return flush_denormal((-age / decay).exp());
        }
        0.
    }
    pub(super) fn sample(&mut self, p: &ShynkickLayerParams, sr: f32, ratio: f32) -> f32 {
        // Vary the noise source clock independently of the burst schedule.
        while self.phase >= 1. {
            self.held = self.random();
            self.phase -= 1.;
        }
        self.phase += ratio.min(4.);
        let x = self.held;
        let noise = match p.color {
            NoiseColor::White => x,
            NoiseColor::Pink => {
                let mut sum = x * 0.12;
                for (v, a) in self.pink.iter_mut().zip(self.poles) {
                    *v = flush_denormal(a * *v + (1. - a).sqrt() * x);
                    sum += 0.24 * *v;
                }
                sum
            }
            NoiseColor::Brown => {
                let a = self.poles[3];
                self.brown = flush_denormal(a * self.brown + (1. - a).sqrt() * x);
                self.brown
            }
            NoiseColor::Velvet => {
                if x.abs() > 1. - 2000. / sr {
                    x.signum()
                } else {
                    0.
                }
            }
            NoiseColor::Crackle => {
                if self.random().abs() < 500. / sr {
                    x
                } else {
                    0.
                }
            }
        };
        let out = noise * self.envelope(p, sr);
        self.cursor += 1;
        flush_denormal(out)
    }
}

#[test]
fn burst_peaks_span_requested_spread() {
    for sr in [44100., 48000., 96000.] {
        for taps in 1..=6 {
            let p = ShynkickLayerParams {
                noise_mode: NoiseClapMode::Clap,
                taps,
                ..ShynkickLayerParams::new(LayerKind::NoiseClap)
            };
            let mut state = ClapNoiseState::default();
            state.trigger(&p, sr);
            let mut last = 0.;
            let mut count = 0;
            let span = (sr * p.spread_ms / 1000.).round() as u32;
            for i in 0..=span + 2 {
                let gain = state.envelope(&p, sr);
                if gain > last {
                    let expected = (sr * p.spread_ms / 1000. * count as f32
                        / (taps - 1).max(1) as f32)
                        .round() as u32;
                    assert_eq!(i, expected);
                    count += 1;
                }
                last = gain;
                state.sample(&p, sr, 1.);
            }
            assert_eq!(count, taps);
        }
    }
}
