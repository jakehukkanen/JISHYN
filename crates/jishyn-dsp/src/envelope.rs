pub const ADSR_PREVIEW_POINTS: usize = 90;

const ADSR_MIN_ATTACK_S: f32 = 0.001;
const ADSR_MAX_ATTACK_S: f32 = 5.0;
const ADSR_MIN_DECAY_S: f32 = 0.002;
const ADSR_MAX_DECAY_S: f32 = 5.0;
const ADSR_MIN_RELEASE_S: f32 = 0.002;
const ADSR_MAX_RELEASE_S: f32 = 8.0;

// Concave/exponential rise targeting 1.25 so it crosses 1.0 at exact attack time.
// ln(1.25 / 0.25) = ln(5) ≈ 1.609438, 1.0 / 1.25 = 0.8
const ATTACK_TARGET: f32 = 1.25;
const ATTACK_LN: f32 = 1.609_438;
const ATTACK_NORM_DIV: f32 = 0.8;

// -60 dB decay constant: ln(1000) ≈ 6.9077554
const DECAY_LN: f32 = 6.907_755_4;

// -80 dB release constant: ln(10000) ≈ 9.21034
const RELEASE_LN: f32 = 9.210_34;

// ~2 ms time constant for sustain parameter tracking across audio & control rates.
const SUSTAIN_SMOOTH_TAU_S: f32 = 0.002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdsrStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Parameters for an ADSR envelope generator.
#[derive(Debug, Clone, Copy)]
pub struct AdsrParams {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
}

impl Default for AdsrParams {
    fn default() -> Self {
        Self {
            attack_s: 0.01,
            decay_s: 0.30,
            sustain: 0.50,
            release_s: 0.25,
        }
    }
}

/// Evaluates an approximate ADSR curve amplitude in `[0.0, 1.0]` over normalized preview time
/// `t_norm in 0.0..=1.0` for the UI envelope display.
pub fn evaluate_adsr_preview(params: &AdsrParams, t_norm: f32) -> f32 {
    let atk = params.attack_s.clamp(ADSR_MIN_ATTACK_S, ADSR_MAX_ATTACK_S);
    let dec = params.decay_s.clamp(ADSR_MIN_DECAY_S, ADSR_MAX_DECAY_S);
    let sus = params.sustain.clamp(0.0, 1.0);
    let rel = params
        .release_s
        .clamp(ADSR_MIN_RELEASE_S, ADSR_MAX_RELEASE_S);
    let hold = 0.25 * (atk + dec + rel).clamp(0.05, 1.0);
    let total = (atk + dec + hold + rel).max(0.01);
    let t = t_norm.clamp(0.0, 1.0) * total;

    if t < atk {
        let x = t / atk;
        let curve = (1.0 - (-ATTACK_LN * x).exp()) / ATTACK_NORM_DIV;
        curve.clamp(0.0, 1.0)
    } else if t < atk + dec {
        let x = (t - atk) / dec;
        let curve = (-DECAY_LN * x).exp();
        (sus + (1.0 - sus) * curve).clamp(0.0, 1.0)
    } else if t < atk + dec + hold {
        sus
    } else {
        let x = (t - atk - dec - hold) / rel;
        (sus * (-RELEASE_LN * x).exp()).clamp(0.0, 1.0)
    }
}

/// Samples a fixed-size `(t_norm, amp)` polyline for `AdsrPreviewScope`, allocating
/// subdivisions per A/D/S/R segment so exact segment endpoints `(0, 0)`, `(x_atk, 1.0)`,
/// `(x_dec, sus)`, `(x_sus, sus)`, and `(1.0, 0.0)` are always hit.
pub fn sample_adsr_preview_points(params: &AdsrParams) -> [(f32, f32); ADSR_PREVIEW_POINTS] {
    const ATK_STEPS: usize = 24;
    const DEC_STEPS: usize = 32;
    const REL_STEPS: usize = 32;

    let atk = params.attack_s.clamp(ADSR_MIN_ATTACK_S, ADSR_MAX_ATTACK_S);
    let dec = params.decay_s.clamp(ADSR_MIN_DECAY_S, ADSR_MAX_DECAY_S);
    let sus = params.sustain.clamp(0.0, 1.0);
    let rel = params
        .release_s
        .clamp(ADSR_MIN_RELEASE_S, ADSR_MAX_RELEASE_S);
    let hold = 0.25 * (atk + dec + rel).clamp(0.05, 1.0);
    let total = (atk + dec + hold + rel).max(0.01);

    let x_atk = atk / total;
    let x_dec = (atk + dec) / total;
    let x_sus = (atk + dec + hold) / total;

    let mut pts = [(0.0_f32, 0.0_f32); ADSR_PREVIEW_POINTS];
    let mut idx = 0;

    // Start at exact (0.0, 0.0)
    pts[idx] = (0.0, 0.0);
    idx += 1;

    // Attack: 24 subdivisions ending at exact (x_atk, 1.0)
    for i in 1..ATK_STEPS {
        let u = i as f32 / ATK_STEPS as f32;
        let t = u * x_atk;
        let amp = ((1.0 - (-ATTACK_LN * u).exp()) / ATTACK_NORM_DIV).clamp(0.0, 1.0);
        pts[idx] = (t, amp);
        idx += 1;
    }
    pts[idx] = (x_atk, 1.0);
    idx += 1;

    // Decay: 32 subdivisions ending at exact (x_dec, sus)
    for i in 1..DEC_STEPS {
        let u = i as f32 / DEC_STEPS as f32;
        let t = x_atk + u * (x_dec - x_atk);
        let amp = (sus + (1.0 - sus) * (-DECAY_LN * u).exp()).clamp(0.0, 1.0);
        pts[idx] = (t, amp);
        idx += 1;
    }
    pts[idx] = (x_dec, sus);
    idx += 1;

    // Sustain: single endpoint (x_sus, sus)
    pts[idx] = (x_sus, sus);
    idx += 1;

    // Release: 32 subdivisions ending at exact (1.0, 0.0)
    for i in 1..REL_STEPS {
        let u = i as f32 / REL_STEPS as f32;
        let t = x_sus + u * (1.0 - x_sus);
        let amp = (sus * (-RELEASE_LN * u).exp()).clamp(0.0, 1.0);
        pts[idx] = (t, amp);
        idx += 1;
    }
    pts[idx] = (1.0, 0.0);

    pts
}

/// Per-voice exponential/concave ADSR amplitude envelope.
#[derive(Debug, Clone, Copy)]
pub struct AmpAdsr {
    stage: AdsrStage,
    level: f32,
}

impl Default for AmpAdsr {
    fn default() -> Self {
        Self::new()
    }
}

impl AmpAdsr {
    pub fn new() -> Self {
        Self {
            stage: AdsrStage::Idle,
            level: 0.0,
        }
    }

    #[inline]
    pub fn trigger(&mut self) {
        self.stage = AdsrStage::Attack;
    }

    #[inline]
    pub fn reset_and_trigger(&mut self) {
        self.level = 0.0;
        self.stage = AdsrStage::Attack;
    }

    #[inline]
    pub fn release(&mut self) {
        if self.stage != AdsrStage::Idle {
            self.stage = AdsrStage::Release;
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.stage = AdsrStage::Idle;
        self.level = 0.0;
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.stage != AdsrStage::Idle
    }

    #[inline]
    pub fn level(&self) -> f32 {
        self.level
    }

    #[inline]
    pub fn stage(&self) -> AdsrStage {
        self.stage
    }

    /// Advances the envelope by 1 sample and returns the current amplitude in `[0.0, 1.0]`.
    #[inline]
    pub fn process(
        &mut self,
        sample_rate: f32,
        attack_s: f32,
        decay_s: f32,
        sustain: f32,
        release_s: f32,
    ) -> f32 {
        let sr = sample_rate.max(1.0);
        let sus = sustain.clamp(0.0, 1.0);

        match self.stage {
            AdsrStage::Idle => {
                self.level = 0.0;
            }
            AdsrStage::Attack => {
                let atk_samples = (attack_s.max(ADSR_MIN_ATTACK_S) * sr).max(1.0);
                let coeff = 1.0 - (-ATTACK_LN / atk_samples).exp();
                self.level += (ATTACK_TARGET - self.level) * coeff;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = AdsrStage::Decay;
                }
            }
            AdsrStage::Decay => {
                let dec_samples = (decay_s.max(ADSR_MIN_DECAY_S) * sr).max(1.0);
                let coeff = (-DECAY_LN / dec_samples).exp();
                self.level = sus + (self.level - sus) * coeff;
                if (self.level - sus).abs() <= 1e-4 {
                    self.level = sus;
                    self.stage = AdsrStage::Sustain;
                }
            }
            AdsrStage::Sustain => {
                // Sample-rate-invariant tracking of sustain parameter changes.
                let coeff = 1.0 - (-1.0 / (SUSTAIN_SMOOTH_TAU_S * sr)).exp();
                self.level += (sus - self.level) * coeff;
            }
            AdsrStage::Release => {
                let rel_samples = (release_s.max(ADSR_MIN_RELEASE_S) * sr).max(1.0);
                let coeff = (-RELEASE_LN / rel_samples).exp();
                self.level *= coeff;
                if self.level <= 3e-5 {
                    self.level = 0.0;
                    self.stage = AdsrStage::Idle;
                }
            }
        }

        self.level
    }
}
