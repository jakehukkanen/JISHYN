use super::*;
use crate::StereoZdfSvf;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShynkickLayerParams {
    pub kind: LayerKind,
    pub sampler: SamplerParams,
    pub bus: LayerBusDest,
    /// Left and right linear gains latched before summing into the bus.
    pub channel_gain: [f32; 2],
    pub pitch_enabled: bool,
    pub link_to_layer0: bool,
    pub anti_click: bool,
    pub filter: DrumFilterMode,
    pub resonance: f32,
    pub osc_mode: OscMode,
    pub harm_amount: f32,
    pub harm_tilt: f32,
    pub fm_ratio: f32,
    pub fm_index: f32,
    pub phase_deg: f32,
    pub tune_st: f32,
    pub fine_cents: f32,
    pub keytrack: bool,
    pub root_midi: u8,
    pub noise_mode: NoiseClapMode,
    pub color: NoiseColor,
    pub taps: u8,
    pub spread_ms: f32,
    pub jitter: f32,
    pub tail_decay_ms: f32,
    pub humanize: f32,
}
impl ShynkickLayerParams {
    pub fn new(kind: LayerKind) -> Self {
        Self {
            kind,
            sampler: Default::default(),
            bus: LayerBusDest::BusA,
            channel_gain: [1.; 2],
            pitch_enabled: kind == LayerKind::Osc,
            link_to_layer0: false,
            anti_click: kind != LayerKind::Sampler,
            filter: DrumFilterMode::Bypass,
            resonance: 0.,
            osc_mode: OscMode::Sine,
            harm_amount: 0.,
            harm_tilt: 0.,
            fm_ratio: 1.,
            fm_index: 0.,
            phase_deg: 0.,
            tune_st: 0.,
            fine_cents: 0.,
            keytrack: false,
            root_midi: 36,
            noise_mode: NoiseClapMode::Noise,
            color: NoiseColor::White,
            taps: 4,
            spread_ms: 14.,
            jitter: 0.,
            tail_decay_ms: 100.,
            humanize: 0.,
        }
    }
}
impl Default for ShynkickLayerParams {
    fn default() -> Self {
        Self::new(LayerKind::Off)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShynkickProcessParams {
    pub global_len_ms: f32,
    pub layers: [ShynkickLayerParams; SHYNKICK_MAX_LAYERS],
}
impl Default for ShynkickProcessParams {
    fn default() -> Self {
        let mut layers = [ShynkickLayerParams::default(); SHYNKICK_MAX_LAYERS];
        layers[0] = ShynkickLayerParams::new(LayerKind::Osc);
        layers[1] = ShynkickLayerParams::new(LayerKind::Sampler);
        Self {
            global_len_ms: 420.,
            layers,
        }
    }
}

fn offset_ms(p: &ShynkickLayerParams) -> f32 {
    if p.kind == LayerKind::Sampler {
        flush_denormal(p.sampler.offset_ms).clamp(-50., 100.)
    } else {
        0.
    }
}

/// Host compensation for the earliest active sampler, in frames.
pub fn shynkick_pdc_samples(params: &ShynkickProcessParams, sample_rate: f32) -> usize {
    let pre = params
        .layers
        .iter()
        .map(|p| -offset_ms(p))
        .fold(0., f32::max);
    (pre * 0.001 * rate(sample_rate)).round() as usize
}

#[derive(Default)]
struct Layer {
    sampler: SamplerState,
    delay_samples: usize,
    elapsed: usize,
    osc: DrumOscState,
    noise: ClapNoiseState,
    filters: [StereoZdfSvf; 2],
    ratio: f32,
}
impl Layer {
    fn filter(
        &mut self,
        mut frame: [f32; 2],
        p: &ShynkickLayerParams,
        hz: f32,
        sr: f32,
    ) -> [f32; 2] {
        use DrumFilterMode::*;
        let g = (std::f32::consts::PI * (hz / sr).min(0.49)).tan();
        let k = 2. * (1. - flush_denormal(p.resonance).clamp(0., 0.95));
        let inv = 1. / (1. + g * (g + k));
        let stages = if matches!(p.filter, LP24 | HP24) {
            2
        } else {
            1
        };
        for state in &mut self.filters[..stages] {
            for (ch, x) in frame.iter_mut().enumerate() {
                let s1 = state.ic1eq[ch];
                let s2 = state.ic2eq[ch];
                let bp = (s1 + g * (*x - s2)) * inv;
                let lp = s2 + g * bp;
                let hp = *x - k * bp - lp;
                state.ic1eq[ch] = flush_denormal(2. * bp - s1);
                state.ic2eq[ch] = flush_denormal(2. * lp - s2);
                *x = flush_denormal(match p.filter {
                    LP12 | LP24 => lp,
                    HP12 | HP24 => hp,
                    BP12 => bp,
                    Notch => lp + hp,
                    Bypass => *x,
                });
            }
        }
        frame
    }
}

type Buses = [[f32; 2]; 4];
pub struct ShynkickTelemetry {
    peaks: [AtomicU32; SHYNKICK_MAX_LAYERS],
    ring: [AtomicU32; SHYNKICK_WAVEFORM_LEN],
    cursor: AtomicUsize,
}
impl ShynkickTelemetry {
    /// Read and clear a single meter between editor frames.
    pub fn take_peak(&self, layer: usize) -> f32 {
        f32::from_bits(self.peaks[layer].swap(0, Ordering::Relaxed))
    }
    pub fn peaks(&self) -> [f32; SHYNKICK_MAX_LAYERS] {
        self.peaks
            .each_ref()
            .map(|x| f32::from_bits(x.load(Ordering::Relaxed)))
    }
    /// Latest mono mix, oldest first, left padded with silence after a trigger.
    pub fn snapshot(&self) -> [f32; SHYNKICK_WAVEFORM_LEN] {
        let end = self.cursor.load(Ordering::Acquire);
        std::array::from_fn(|i| {
            let pos = end + i;
            if pos < SHYNKICK_WAVEFORM_LEN {
                0.
            } else {
                f32::from_bits(self.ring[pos % SHYNKICK_WAVEFORM_LEN].load(Ordering::Relaxed))
            }
        })
    }
}

pub struct ShynkickEngine {
    /// Edit before trigger. Changes take effect on the next hit.
    pub params: ShynkickProcessParams,
    pub telemetry: Arc<ShynkickTelemetry>,
    receiver: SampleReceiver,
    duration: usize,
    active: ShynkickProcessParams,
    bank: ShynkickMsegBank,
    layers: [Layer; SHYNKICK_MAX_LAYERS],
    sr: f32,
    cursor: usize,
    length: usize,
    velocity: f32,
    last: Buses,
    tail: Buses,
    retrigger: bool,
}
impl Default for ShynkickEngine {
    fn default() -> Self {
        Self::new(44100.)
    }
}
impl ShynkickEngine {
    pub fn new(sr: f32) -> Self {
        Self {
            params: Default::default(),
            receiver: Default::default(),
            duration: 0,
            active: Default::default(),
            bank: Default::default(),
            layers: std::array::from_fn(|i| Layer {
                noise: ClapNoiseState::new((i as u32 + 1) * 0x23456789),
                ..Default::default()
            }),
            sr: rate(sr),
            cursor: 0,
            length: 0,
            velocity: 0.,
            last: [[0.; 2]; 4],
            tail: [[0.; 2]; 4],
            retrigger: false,
            telemetry: Arc::new(ShynkickTelemetry {
                peaks: Default::default(),
                ring: std::array::from_fn(|_| AtomicU32::new(0)),
                cursor: AtomicUsize::new(0),
            }),
        }
    }
    /// Configure between hits. Discard state scheduled at the old rate.
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = rate(sr);
        self.length = 0;
        self.last = [[0.; 2]; 4];
    }
    pub fn sample_queue(&self) -> Arc<SampleSwapQueue> {
        self.receiver.queue()
    }
    fn install_samples(&mut self) {
        self.receiver
            .install(|i, s| std::mem::swap(&mut self.layers[i].sampler.sample, s));
    }
    pub fn trigger(&mut self, midi_note: u8, velocity: f32, mseg_bank: &ShynkickMsegBank) {
        self.install_samples();
        self.tail = self.last;
        self.retrigger = self.cursor < self.length;
        self.active = self.params;
        self.bank = *mseg_bank;
        self.velocity = flush_denormal(velocity).clamp(0., 1.);
        self.cursor = 0;
        let pdc = shynkick_pdc_samples(&self.active, self.sr);
        self.duration = (flush_denormal(self.active.global_len_ms).clamp(20., 4000.) * self.sr
            / 1000.)
            .round() as usize;
        self.length = self.duration;
        self.telemetry.cursor.store(0, Ordering::Release);
        for (i, l) in self.layers.iter_mut().enumerate() {
            self.telemetry.peaks[i].store(0, Ordering::Relaxed);
            l.elapsed = 0;
            l.delay_samples = pdc.saturating_add_signed(
                (offset_ms(&self.active.layers[i]) * 0.001 * self.sr).round() as isize,
            );
            let p = &self.active.layers[i];
            if p.kind == LayerKind::Off {
                // Linked layers still read layer zero's timing while it is off.
                l.noise.timing = 1.;
                continue;
            }
            self.length = self.length.max(self.duration + l.delay_samples);
            l.filters = Default::default();
            l.osc.reset(p.phase_deg);
            let mut variation = *p;
            if p.kind == LayerKind::Sampler {
                l.sampler.trigger(&p.sampler, self.sr);
                variation.humanize = p.sampler.humanize;
            }
            l.noise.trigger(&variation, self.sr);
            l.ratio = keytrack_ratio(p, midi_note) * l.noise.pitch_ratio;
        }
    }
    pub fn process_sample(&mut self) -> [[f32; 2]; 4] {
        self.install_samples();
        let mut buses = [[0.; 2]; 4];
        if self.cursor >= self.length {
            return buses;
        }
        let t = (self.cursor as f64 * 1000. / self.sr as f64) as f32;
        let fade = attack(t);
        let master_time = (self.layers[0].elapsed as f64 * 1000. / self.sr as f64) as f32
            / self.layers[0].noise.timing;
        for (i, l) in self.layers.iter_mut().enumerate() {
            let p = &self.active.layers[i];
            if l.delay_samples > 0 {
                l.delay_samples -= 1;
                continue;
            }
            if l.elapsed >= self.duration {
                continue;
            }
            let t = (l.elapsed as f64 * 1000. / self.sr as f64) as f32;
            let end = attack((self.duration - 1 - l.elapsed) as f32 * 1000. / self.sr);
            l.elapsed += 1;
            let fade = attack(t);
            if p.kind == LayerKind::Off {
                continue;
            }
            let curves = &self.bank.layers[i];
            let time = t / l.noise.timing;
            let root = 440. * ((p.root_midi as f32 - 69.) / 12.).exp2();
            let hz = if !p.pitch_enabled {
                root
            } else if p.link_to_layer0 {
                evaluate_pitch_hz(&self.bank.layers[0].pitch, master_time)
            } else {
                evaluate_pitch_hz(&curves.pitch, time)
            };
            let freq = hz * l.ratio;
            let mut frame = match p.kind {
                LayerKind::Osc => [l.osc.sample(p, freq, self.sr); 2],
                LayerKind::NoiseClap => [l.noise.sample(p, self.sr, freq / root); 2],
                LayerKind::Sampler => l.sampler.process_sample(freq / root),
                LayerKind::Off => continue,
            };
            if p.filter != DrumFilterMode::Bypass {
                frame = l.filter(frame, p, evaluate_cutoff_hz(&curves.cutoff, time), self.sr)
            }
            let gain = self.velocity
                * l.noise.gain
                * evaluate_amp(&curves.amp, time)
                * end
                * if p.anti_click || self.retrigger {
                    fade
                } else {
                    1.
                };
            let mut peak = 0_f32;
            for ((dst, x), level) in buses[p.bus as usize]
                .iter_mut()
                .zip(frame)
                .zip(p.channel_gain)
            {
                let y = flush_denormal(x * gain * level);
                peak = peak.max(y.abs());
                *dst += y;
            }
            self.telemetry.peaks[i].fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        let mut mono = 0.;
        for (bus, tail) in buses.iter_mut().zip(self.tail) {
            for (x, old) in bus.iter_mut().zip(tail) {
                *x = flush_denormal(*x + old * (1. - fade));
                mono += 0.5 * *x;
            }
        }
        self.last = buses;
        self.telemetry.ring[self.cursor % SHYNKICK_WAVEFORM_LEN]
            .store(flush_denormal(mono).to_bits(), Ordering::Relaxed);
        self.cursor += 1;
        self.telemetry.cursor.store(self.cursor, Ordering::Release);
        buses
    }
}

#[test]
fn linked_pitch_ignores_previous_humanization_when_layer_zero_is_off() {
    let mut engine = ShynkickEngine::default();
    let bank = ShynkickMsegBank::default();
    engine.params.layers[0].humanize = 1.;
    engine.trigger(36, 1., &bank);
    assert_ne!(engine.layers[0].noise.timing, 1.);

    // Compare the linked oscillator with an identical, unlinked pitch sweep.
    engine.params.layers[0].kind = LayerKind::Off;
    engine.params.layers[1] = ShynkickLayerParams::new(LayerKind::Osc);
    engine.params.layers[1].link_to_layer0 = true;
    engine.params.layers[2] = ShynkickLayerParams::new(LayerKind::Osc);
    engine.params.layers[2].bus = LayerBusDest::BusB;
    engine.trigger(36, 1., &bank);
    for _ in 0..512 {
        let [linked, reference, ..] = engine.process_sample();
        assert_eq!(linked, reference);
    }
}

#[test]
fn retrigger_crossfades_across_buses_and_resets_capture() {
    let mut engine = ShynkickEngine::new(48000.);
    let bank = ShynkickMsegBank::default();
    let p = &mut engine.params.layers[0];
    p.anti_click = false;
    p.phase_deg = 90.;
    p.bus = LayerBusDest::Direct;
    engine.trigger(36, 1., &bank);
    let mut expected = [[0.; 2]; 4];
    expected[3] = [1.; 2];
    assert_eq!(engine.process_sample(), expected);
    assert_eq!(engine.telemetry.snapshot()[SHYNKICK_WAVEFORM_LEN - 1], 1.);
    engine.params.layers[0].bus = LayerBusDest::BusC;
    engine.trigger(36, 1., &bank);
    assert_eq!(engine.telemetry.snapshot(), [0.; SHYNKICK_WAVEFORM_LEN]);
    assert_eq!(engine.process_sample(), expected);
    for _ in 1..12 {
        engine.process_sample();
    }
    let frame = engine.process_sample();
    assert_eq!(frame[3], [0.; 2]);
    assert!(frame[2][0] > 0.9);
}

#[test]
fn negative_offset_aligns_onsets() {
    let mut e = ShynkickEngine::new(48000.);
    e.params.layers[0].anti_click = false;
    e.params.layers[0].phase_deg = 90.;
    e.params.layers[1].sampler.offset_ms = -10.;
    e.params.layers[1].bus = LayerBusDest::BusB;
    assert_eq!(shynkick_pdc_samples(&e.params, 48000.), 480);
    e.sample_queue()
        .enqueue(
            1,
            Some(Arc::new(LoadedSample::new(
                vec![1.],
                vec![1.],
                48000.,
                String::new(),
            ))),
        )
        .unwrap();
    e.trigger(36, 1., &Default::default());
    for i in 0..=480 {
        let [osc, sample, ..] = e.process_sample();
        assert_eq!(sample[0] > 0., i == 0);
        assert_eq!(osc[0] != 0., i == 480);
    }
}
