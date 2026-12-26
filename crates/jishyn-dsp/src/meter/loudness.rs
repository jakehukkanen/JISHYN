use std::f64::consts::PI;
#[derive(Clone, Copy)]
pub struct Levels {
    pub momentary: f32,
    pub short: f32,
    pub integrated: f32,
    pub lra: f32,
    pub peak: [f32; 2],
    pub max: [f32; 2],
    pub clips: [u8; 2],
}
impl Default for Levels {
    fn default() -> Self {
        let off = f32::NEG_INFINITY;
        Self {
            momentary: off,
            short: off,
            integrated: off,
            lra: 0.,
            peak: [off; 2],
            max: [off; 2],
            clips: [0; 2],
        }
    }
}
impl Levels {
    pub fn plr(&self) -> Option<f32> {
        let v = self.max[0].max(self.max[1]) - self.integrated;
        v.is_finite().then_some(v)
    }
}
#[derive(Clone, Copy)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Filter {
    fn new(sr: f64, f: f64, q: f64, shelf: bool) -> Self {
        let k = (PI * f / sr).tan();
        let t = k * k;
        let u = k / q;
        let d = 1. + u + t;
        let h = 10f64.powf(3.999843853973347 / 20.);
        let v = h.powf(0.4996667741545416);
        Self {
            b: if shelf {
                [(h + v * u + t) / d, 2. * (t - h) / d, (h - v * u + t) / d]
            } else {
                [1., -2., 1.]
            },
            a: [2. * (t - 1.) / d, (1. - u + t) / d],
            z: [0.; 2],
        }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z = [
            self.b[1] * x - self.a[0] * y + self.z[1],
            self.b[2] * x - self.a[1] * y,
        ]
        .map(|x| if x.abs() < 1e-30 { 0. } else { x });
        y
    }
}
fn lu(e: f64) -> f32 {
    (10. * e.log10() - 0.691) as f32
}
struct Histogram {
    counts: [u64; 800],
    energy: [f64; 800],
    sum: f64,
    n: u64,
}
impl Histogram {
    fn new() -> Self {
        Self {
            counts: [0; 800],
            energy: [0.; 800],
            sum: 0.,
            n: 0,
        }
    }
    fn add(&mut self, e: f64, range: bool) -> f32 {
        let l = lu(e);
        if l >= -70. {
            let i = (((l + 70.) * 10.) as usize).min(799);
            self.counts[i] += 1;
            self.energy[i] += e;
            self.sum += e;
            self.n += 1;
        }
        if self.n == 0 {
            return if range { 0. } else { f32::NEG_INFINITY };
        }
        let gate = lu(self.sum / self.n as f64) - if range { 20. } else { 10. };
        let start = (((gate + 70.) * 10.) as usize).min(799);
        let n: u64 = self.counts[start..].iter().sum();
        if !range {
            return lu(self.energy[start..].iter().sum::<f64>() / n as f64);
        }
        if n < 2 {
            return 0.;
        }
        let percentile = |p: u64| {
            let mut acc = 0;
            self.counts[start..]
                .iter()
                .position(|&x| {
                    acc += x;
                    acc * 100 >= p * n
                })
                .unwrap_or(0)
        };
        (percentile(95) - percentile(10)) as f32 / 10.
    }
}
// Annex 2 coefficients in units of 1/8192. Mirror phases 0 and 1.
// Distribute DC correction equally across taps to preserve the fs/4 response.
fn fir() -> [[f32; 12]; 4] {
    let table = [
        [
            14, 90, -161, 272, -487, 1125, 7964, -838, 390, -218, 122, -68,
        ],
        [
            -239, 240, -424, 730, -1364, 3810, 6388, -1641, 832, -477, 271, -155,
        ],
    ];
    std::array::from_fn(|i| {
        let mut row = table[i.min(3 - i)];
        if i >= 2 {
            row.reverse()
        }
        let dc = (8192 - row.iter().sum::<i32>()) as f32 / 12.;
        row.map(|x| (x as f32 + dc) / 8192.)
    })
}
pub struct Loudness {
    filters: [[Filter; 2]; 2],
    fir: [[f32; 12]; 4],
    delay: [[f32; 12]; 2],
    peak: [f32; 2],
    size: usize,
    pos: usize,
    count: usize,
    sum: f64,
    blocks: [f64; 30],
    integrated: Histogram,
    range: Histogram,
    pub levels: Levels,
}
impl Loudness {
    pub fn new(sr: f32) -> Self {
        let rate = sr as f64;
        Self {
            filters: [[
                Filter::new(rate, 1681.974450955533, 0.7071752369554196, true),
                Filter::new(rate, 38.13547087602444, 0.5003270373238773, false),
            ]; 2],
            fir: fir(),
            delay: [[0.; 12]; 2],
            peak: [0.; 2],
            size: (sr / 10.).round() as usize,
            pos: 0,
            count: 0,
            sum: 0.,
            blocks: [0.; 30],
            integrated: Histogram::new(),
            range: Histogram::new(),
            levels: Levels::default(),
        }
    }
    pub fn push(&mut self, input: [f32; 2]) {
        for (c, x) in input.into_iter().enumerate() {
            let [s, h] = &mut self.filters[c];
            let y = h.run(s.run(x as f64));
            self.sum += y * y;
            let d = &mut self.delay[c];
            d.rotate_right(1);
            d[0] = x;
            let mut peak = x.abs();
            for taps in &self.fir {
                let mut y = 0.;
                for i in 0..12 {
                    y += taps[i] * d[i]
                }
                peak = peak.max(y.abs())
            }
            self.peak[c] = self.peak[c].max(peak);
            self.levels.clips[c] = self.levels.clips[c].max(if peak >= 1. {
                2
            } else if peak >= 0.8912509 {
                1
            } else {
                0
            });
        }
        self.pos += 1;
        if self.pos < self.size {
            return;
        }
        self.pos = 0;
        self.blocks.rotate_right(1);
        self.blocks[0] = self.sum / self.size as f64;
        self.sum = 0.;
        self.count += 1;
        let l = &mut self.levels;
        for c in 0..2 {
            l.peak[c] = 20. * self.peak[c].log10();
            l.max[c] = l.max[c].max(l.peak[c]);
            self.peak[c] = 0.;
        }
        if self.count >= 4 {
            let e = self.blocks[..4].iter().sum::<f64>() / 4.;
            l.momentary = lu(e);
            l.integrated = self.integrated.add(e, false);
        }
        if self.count >= 30 {
            let e = self.blocks.iter().sum::<f64>() / 30.;
            l.short = lu(e);
            if self.count.is_multiple_of(10) {
                l.lra = self.range.add(e, true);
            }
        }
    }
}
