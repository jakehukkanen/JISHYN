use super::*;
// Extend history in whole pages for four-bar windows at slow tempos.
// Only partial summary blocks need sample-by-sample scans.
const PAGE: usize = 262_144;
const BLOCK: usize = 64;
type Envelope = [[f32; 2]; 4];
const EMPTY: Envelope = [[f32::INFINITY, f32::NEG_INFINITY]; 4];
fn mid_side(mut v: [f32; 4]) -> [f32; 4] {
    for j in [0, 2] {
        let (l, r) = (v[j], v[j + 1]);
        v[j] = (l + r) * 0.5;
        v[j + 1] = (l - r) * 0.5;
    }
    v
}
fn merge(env: &mut Envelope, other: Envelope) {
    for (e, [low, high]) in env.iter_mut().zip(other) {
        e[0] = e[0].min(low);
        e[1] = e[1].max(high);
    }
}
pub struct Scope {
    ring: Box<[[f32; 4]]>,
    head: usize,
    blocks: Box<[[Envelope; 2]]>,
    pub hold: [[[f32; 2]; 640]; 2],
    pub(super) last: Option<(usize, ScopeChannel, ScopeTrigger)>,
}
impl Scope {
    pub fn new(sr: f32) -> Self {
        let size = ((sr * 32.2).ceil() as usize)
            .max(PAGE)
            .next_multiple_of(PAGE);
        Self {
            ring: vec![[0.; 4]; size].into_boxed_slice(),
            blocks: vec![[[[0.; 2]; 4]; 2]; size / BLOCK].into_boxed_slice(),
            head: 0,
            hold: [[[0.; 2]; 640]; 2],
            last: None,
        }
    }
    pub fn clear(&mut self) {
        self.ring.fill([0.; 4]);
        self.blocks.fill([[[0.; 2]; 4]; 2]);
        self.head = 0;
        self.last = None;
    }
    pub fn push(&mut self, x: [f32; 4]) {
        self.ring[self.head] = x;
        let block = &mut self.blocks[self.head / BLOCK];
        if self.head.is_multiple_of(BLOCK) {
            *block = [EMPTY; 2]
        }
        merge(&mut block[0], x.map(|v| [v, v]));
        merge(&mut block[1], mid_side(x).map(|v| [v, v]));
        self.head = (self.head + 1) % self.ring.len()
    }
    pub fn ago(&self, n: usize) -> [f32; 4] {
        self.ring[self.index(n)]
    }
    fn index(&self, n: usize) -> usize {
        let end = self.head + self.ring.len() - 1 - n;
        if end >= self.ring.len() {
            end - self.ring.len()
        } else {
            end
        }
    }
    fn pitch(&self, sr: f32, offset: usize) -> usize {
        // Compare a fixed-duration, uniformly spaced set of pairs. Take the
        // earliest local maximum close to the global autocorrelation maximum.
        let step = (sr / 12000.).floor().max(1.) as usize;
        let max = (sr / 20.) as usize / step;
        let mut best = 0.;
        let mut lag = max;
        let mut prev = 0.;
        let mut rising = false;
        for k in ((sr / 4000.) as usize / step).max(1)..=max + 1 {
            let mut xy = 0.;
            let mut norm = 0.;
            for i in 0..128 {
                let n = offset + i * max * step / 128;
                let x = self.ago(n)[0];
                let y = self.ago(n + k * step)[0];
                xy += 2. * x * y;
                norm += x * x + y * y;
            }
            let score = xy / (norm + 1e-20);
            if rising && score <= prev && prev > best + 0.01 {
                best = prev;
                lag = k - 1;
                if best > 0.99 {
                    break;
                }
            }
            rising = score > prev;
            prev = score;
        }
        lag * step
    }
    fn trigger(&self, sr: f32, n: usize, t: ScopeTrigger) -> f32 {
        if t == ScopeTrigger::Free {
            return (n - 1) as f32;
        }
        let limit = if t == ScopeTrigger::Pitch {
            self.pitch(sr, n) + 2
        } else {
            (sr / 20.) as usize
        };
        let mut best = 0.;
        let mut start = (n - 1) as f32;
        for i in n..=(n + limit).min(self.ring.len() - 1) {
            let a = self.ago(i)[0];
            let b = self.ago(i - 1)[0];
            if if t == ScopeTrigger::Falling {
                a >= 0. && b < 0.
            } else {
                a <= 0. && b > 0.
            } {
                let slope = (b - a).abs();
                if slope > best {
                    start = i as f32 + a / (b - a);
                    best = slope;
                }
                if t != ScopeTrigger::Pitch {
                    break;
                }
            }
        }
        start
    }
    pub fn render(&mut self, sr: f32, p: &MeterProcessParams, s: &mut MeterSnapshot) {
        let secs = if p.scope_sync {
            60. / p.tempo as f32 * [0.25, 0.5, 1., 2., 4., 8., 16.][p.scope_time_div as usize]
        } else {
            p.scope_time_ms * 0.001
        };
        let n = ((secs * sr).round() as usize).clamp(2, self.ring.len() - (sr * 0.12) as usize);
        s.span_ms = n as f32 * 1000. / sr;
        s.samples = n;
        let key = (n, p.scope_ch, p.scope_trig);
        if self.last != Some(key) || !p.scope_peak {
            self.hold = [[[0.; 2]; 640]; 2];
            self.last = Some(key)
        }
        let start = self.trigger(sr, n, p.scope_trig);
        let base = start.ceil() as usize;
        let frac = base as f32 - start;
        for x in 0..n.min(640) {
            let mut env = EMPTY;
            let range = if n > 640 {
                x * n / 640..(x + 1) * n / 640
            } else {
                x..x + 1
            };
            let ms = p.scope_ch == ScopeChannel::MidSide;
            let mut i = range.start;
            while i < range.end {
                let pos = self.index(base - i);
                if range.end - i >= BLOCK && pos.is_multiple_of(BLOCK) {
                    merge(&mut env, self.blocks[pos / BLOCK][usize::from(ms)]);
                    i += BLOCK;
                    continue;
                }
                let mut v = self.ago(base - i);
                if n <= 640 && frac > 0. {
                    let next = self.ago(base - i - 1);
                    for c in 0..4 {
                        v[c] += frac * (next[c] - v[c])
                    }
                }
                if ms {
                    v = mid_side(v);
                }
                merge(&mut env, v.map(|x| [x, x]));
                i += 1;
            }
            for (c, e) in env.into_iter().enumerate() {
                s.wave[c][x] = e;
                if c < 2 {
                    let h = &mut self.hold[c][x];
                    h[0] = h[0].min(e[0]);
                    h[1] = h[1].max(e[1]);
                }
            }
        }
        s.hold = self.hold;
        let (mut ll, mut rr, mut lr) = (0., 0., 0.);
        for i in 0..512 {
            let [l, r, a, b] = self.ago(511 - i);
            s.points[0][i] = [l, r];
            s.points[1][i] = [a, b];
            ll += l * l;
            rr += r * r;
            lr += l * r
        }
        s.correlation = (lr / (ll * rr).sqrt().max(1e-20)).clamp(-1., 1.);
    }
}
