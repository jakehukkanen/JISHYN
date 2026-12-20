use super::*;
use arc_swap::ArcSwap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default)]
pub struct DrumMsegNode {
    pub time_ms: f32,
    pub value: f32,
    pub tension: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct DrumMsegCurve {
    nodes: [DrumMsegNode; MAX_SHYNKICK_MSEG_NODES],
    len: usize,
}
impl DrumMsegCurve {
    pub fn new(nodes: &[DrumMsegNode], global_len_ms: f32) -> Self {
        let mut curve = Self {
            nodes: [DrumMsegNode::default(); MAX_SHYNKICK_MSEG_NODES],
            len: nodes.len().clamp(1, MAX_SHYNKICK_MSEG_NODES),
        };
        let end = flush_denormal(global_len_ms).clamp(20., 4000.);
        for (dst, src) in curve.nodes.iter_mut().zip(nodes) {
            *dst = DrumMsegNode {
                time_ms: flush_denormal(src.time_ms).clamp(0., end),
                value: flush_denormal(src.value),
                tension: flush_denormal(src.tension).clamp(-1., 1.),
            };
        }
        // Insertion sort preserves input order for vertical segments.
        for i in 1..curve.len {
            let mut j = i;
            while j > 0 && curve.nodes[j].time_ms < curve.nodes[j - 1].time_ms {
                curve.nodes.swap(j, j - 1);
                j -= 1;
            }
        }
        curve
    }
    pub fn nodes(&self) -> &[DrumMsegNode] {
        &self.nodes[..self.len]
    }
    fn evaluate(&self, t: f32, log: bool) -> f32 {
        let nodes = self.nodes();
        let t = if t.is_nan() { 0. } else { t };
        let i = nodes.partition_point(|n| n.time_ms <= t);
        let bound = |v: f32| {
            if log {
                v.clamp(20., 20000.)
            } else {
                v.clamp(0., 1.)
            }
        };
        if i == 0 {
            return bound(nodes[0].value);
        }
        let a = nodes[i - 1];
        let x = bound(a.value);
        if i == self.len {
            return x;
        }
        let b = nodes[i];
        let y = bound(b.value);
        let u =
            crate::evaluate_mseg_segment_t((t - a.time_ms) / (b.time_ms - a.time_ms), a.tension);
        if log {
            bound((x.log2() + u * (y.log2() - x.log2())).exp2())
        } else {
            flush_denormal(x + u * (y - x))
        }
    }
}
pub fn evaluate_pitch_hz(c: &DrumMsegCurve, t_ms: f32) -> f32 {
    c.evaluate(t_ms, true)
}
pub fn evaluate_cutoff_hz(c: &DrumMsegCurve, t_ms: f32) -> f32 {
    c.evaluate(t_ms, true)
}
pub fn evaluate_amp(c: &DrumMsegCurve, t_ms: f32) -> f32 {
    c.evaluate(t_ms, false)
}

#[derive(Clone, Copy, Debug)]
pub struct LayerMsegSet {
    pub pitch: DrumMsegCurve,
    pub amp: DrumMsegCurve,
    pub cutoff: DrumMsegCurve,
}
impl Default for LayerMsegSet {
    fn default() -> Self {
        let ramp = |start, end, time_ms| {
            DrumMsegCurve::new(
                &[
                    DrumMsegNode {
                        value: start,
                        ..Default::default()
                    },
                    DrumMsegNode {
                        time_ms,
                        value: end,
                        tension: 0.,
                    },
                ],
                420.,
            )
        };
        Self {
            pitch: ramp(150., 50., 50.),
            amp: ramp(1., 0., 420.),
            cutoff: ramp(20000., 20000., 420.),
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ShynkickMsegBank {
    pub layers: [LayerMsegSet; SHYNKICK_MAX_LAYERS],
}

/// Single control-thread writer. Retain the previous owner until all readers
/// have released it so a concurrent guard release cannot free a bank.
pub struct MsegPublisher {
    current: Arc<ArcSwap<ShynkickMsegBank>>,
    retired: Vec<Arc<ShynkickMsegBank>>,
}
#[derive(Clone)]
pub struct MsegReader(Arc<ArcSwap<ShynkickMsegBank>>);
impl MsegPublisher {
    pub fn new(bank: ShynkickMsegBank) -> (Self, MsegReader) {
        let current = Arc::new(ArcSwap::from_pointee(bank));
        let reader = MsegReader(current.clone());
        (
            Self {
                current,
                retired: Vec::new(),
            },
            reader,
        )
    }
    /// Call off the audio thread. Keep this publisher alive through audio shutdown.
    pub fn publish(&mut self, bank: ShynkickMsegBank) {
        self.retired.push(self.current.swap(Arc::new(bank)));
        self.retired.retain(|b| Arc::strong_count(b) > 1);
    }
}
impl MsegReader {
    /// Retain the publication off-thread to detect edits by identity.
    pub fn shared_snapshot(&self) -> Arc<ShynkickMsegBank> {
        self.0.load_full()
    }

    /// Prime ArcSwap's thread-local storage once on the render thread before playback.
    pub fn snapshot(&self) -> ShynkickMsegBank {
        **self.0.load()
    }
}

// Integrate the same left-endpoint frequency as the oscillator, including
// fractional samples. A sine crosses zero every half cycle.
fn step(c: &DrumMsegCurve, i: usize, sr: f64) -> f64 {
    evaluate_pitch_hz(c, (i as f64 * 1000. / sr) as f32) as f64 / sr
}
/// Includes a crossing at the onset.
pub fn first_zero_crossing_ms(c: &DrumMsegCurve, phase_deg: f32, sample_rate: f32) -> f32 {
    let sr = rate(sample_rate) as f64;
    let mut left = (-flush_denormal(phase_deg) as f64).rem_euclid(180.) / 360.;
    for i in 0..=(sr / 40.).ceil() as usize {
        let inc = step(c, i, sr);
        if left <= inc {
            return ((i as f64 + left / inc) * 1000. / sr) as f32;
        }
        left -= inc;
    }
    25.
}
/// Select the positive-going crossing. Targets past half a cycle also
/// have an earlier crossing. Phase is periodic and polarity is ambiguous.
pub fn phase_for_zero_crossing_ms(c: &DrumMsegCurve, target_ms: f32, sample_rate: f32) -> f32 {
    let sr = rate(sample_rate) as f64;
    let n = flush_denormal(target_ms).clamp(0., 4000.) as f64 * sr / 1000.;
    let cycles =
        (0..n as usize).map(|i| step(c, i, sr)).sum::<f64>() + n.fract() * step(c, n as usize, sr);
    (-cycles * 360.).rem_euclid(360.) as f32
}
