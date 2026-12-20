use super::{SHYNKICK_MAX_LAYERS, flush_denormal};
use std::{
    cell::UnsafeCell,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Debug)]
pub struct LoadedSample {
    pub samples_l: Vec<f32>,
    pub samples_r: Vec<f32>,
    pub sample_rate: f32,
    pub preview_peaks: [f32; 256],
    pub source_name: String,
}

impl LoadedSample {
    pub fn new(
        samples_l: Vec<f32>,
        samples_r: Vec<f32>,
        sample_rate: f32,
        source_name: String,
    ) -> Self {
        let mut preview_peaks = [0f32; 256];
        let n = samples_l.len().min(samples_r.len());
        for (i, (&l, &r)) in samples_l.iter().zip(&samples_r).enumerate() {
            let peak = &mut preview_peaks[i * 256 / n];
            *peak = peak
                .max(flush_denormal(l).abs())
                .max(flush_denormal(r).abs());
        }
        Self {
            samples_l,
            samples_r,
            sample_rate,
            preview_peaks,
            source_name,
        }
    }
}

/// Offline only. Pass None to keep the file rate.
pub fn decode_wav_file(path: &Path, target_sr: Option<u32>) -> Result<LoadedSample, String> {
    // Some malformed format chunks can panic inside the decoder.
    std::panic::catch_unwind(|| decode(path, target_sr, hound::WavReader::open(path)))
        .map_err(|_| "Malformed WAV header".to_owned())?
}

/// Decode a portable preset on the sample loader thread.
pub fn decode_wav_bytes(path: &Path, bytes: &[u8]) -> Result<LoadedSample, String> {
    std::panic::catch_unwind(|| {
        decode(
            path,
            None,
            hound::WavReader::new(std::io::Cursor::new(bytes)),
        )
    })
    .map_err(|_| "Malformed WAV header".to_owned())?
}
fn decode<R: std::io::Read>(
    path: &Path,
    target_sr: Option<u32>,
    reader: Result<hound::WavReader<R>, hound::Error>,
) -> Result<LoadedSample, String> {
    let mut reader = reader.map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let sr = target_sr.unwrap_or(spec.sample_rate);
    if !(1..=768000).contains(&spec.sample_rate)
        || !(1..=768000).contains(&sr)
        || !matches!(spec.channels, 1 | 2)
    {
        return Err("Unsupported WAV channels or sample rate".into());
    }
    let limit = (spec.sample_rate * 10 * spec.channels as u32) as usize;
    let data = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .take(limit)
            .map(|v| v.map(|x| flush_denormal(x).clamp(-1., 1.)))
            .collect::<Result<Vec<_>, _>>(),
        (hound::SampleFormat::Int, bits @ (8 | 16 | 24 | 32)) => {
            let scale = 2f32.powi(1 - bits as i32);
            reader
                .samples::<i32>()
                .take(limit)
                .map(|v| v.map(|x| x as f32 * scale))
                .collect()
        }
        _ => return Err("Unsupported WAV encoding".into()),
    }
    .map_err(|e| e.to_string())?;
    let stride = spec.channels as usize;
    let frames = data.len() / stride;
    if frames == 0 || !data.len().is_multiple_of(stride) {
        return Err("Missing WAV frames".into());
    }
    let step = spec.sample_rate as f64 / sr as f64;
    let count = ((frames as f64 / step).round() as usize).clamp(1, 10 * sr as usize);
    let channel = |ch: usize| {
        (0..count)
            .map(|i| {
                let pos = i as f64 * step;
                let j = (pos as usize).min(frames - 1);
                let a = data[j * stride + ch];
                let b = data[(j + 1).min(frames - 1) * stride + ch];
                a + (b - a) * pos.fract() as f32
            })
            .collect()
    };
    Ok(LoadedSample::new(
        channel(0),
        channel(stride - 1),
        sr as f32,
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerParams {
    pub start_norm: f32,
    pub end_norm: f32,
    pub fade_in_ms: f32,
    pub fade_out_ms: f32,
    pub offset_ms: f32,
    pub pitch_st: f32,
    pub fine_cents: f32,
    pub phase_invert: bool,
    pub hp_hz: f32,
    pub lp_hz: f32,
    pub tilt_db: f32,
    pub humanize: f32,
}
impl Default for SamplerParams {
    fn default() -> Self {
        Self {
            start_norm: 0.,
            end_norm: 1.,
            fade_in_ms: 0.,
            fade_out_ms: 0.,
            offset_ms: 0.,
            pitch_st: 0.,
            fine_cents: 0.,
            phase_invert: false,
            hp_hz: 20.,
            lp_hz: 20000.,
            tilt_db: 0.,
            humanize: 0.,
        }
    }
}

#[derive(Default)]
pub struct SamplerState {
    pub(super) sample: Option<Arc<LoadedSample>>,
    position: f64,
    position_error: f64,
    age: usize,
    start: f32,
    end: f32,
    fades: [f32; 2],
    speed: f64,
    poles: [f32; 3],
    memory: [[f32; 3]; 2],
    gains: [f32; 2],
}

impl SamplerState {
    pub fn trigger(&mut self, p: &SamplerParams, sr: f32) {
        let sr = super::rate(sr);
        self.position = 0.;
        self.position_error = 0.;
        self.age = 0;
        self.memory = Default::default();
        self.start = flush_denormal(p.start_norm).clamp(0., 0.999);
        self.end = flush_denormal(p.end_norm).clamp(self.start + 0.001, 1.);
        self.fades = [
            flush_denormal(p.fade_in_ms).clamp(0., 20.),
            flush_denormal(p.fade_out_ms).clamp(0., 50.),
        ]
        .map(|ms| ms * 0.001 * sr);
        let tune = flush_denormal(p.pitch_st).clamp(-24., 24.)
            + flush_denormal(p.fine_cents).clamp(-100., 100.) * 0.01;
        self.speed = (tune / 12.).exp2() as f64 / sr as f64;
        self.poles = [
            flush_denormal(p.hp_hz).clamp(20., 2000.),
            flush_denormal(p.lp_hz).clamp(1000., 20000.),
            1000.,
        ]
        .map(|hz| 1. - (-std::f32::consts::TAU * hz / sr).exp());
        let tilt = 10f32.powf(flush_denormal(p.tilt_db).clamp(-12., 12.) / 40.);
        let sign = if p.phase_invert { -1. } else { 1. };
        self.gains = [sign / tilt, sign * tilt];
    }

    pub fn process_sample(&mut self, ratio: f32) -> [f32; 2] {
        let Some(s) = self.sample.as_deref() else {
            return [0.; 2];
        };
        let n = s.samples_l.len().min(s.samples_r.len());
        let start = (self.start * n as f32) as usize;
        let end = ((self.end * n as f32).ceil() as usize).min(n);
        let pos = start as f64 + self.position;
        let step = self.speed * flush_denormal(s.sample_rate) as f64 * flush_denormal(ratio) as f64;
        if pos >= end as f64 || step <= 0. {
            return [0.; 2];
        }
        let fade = |age: f32, len: f32| {
            if len > 0. {
                (age / len).clamp(0., 1.)
            } else {
                1.
            }
        };
        let gain = fade(self.age as f32, self.fades[0])
            * fade(((end as f64 - pos) / step - 1.) as f32, self.fades[1]);
        self.age += 1;
        // Compensated summation keeps fractional steps from accumulating
        // enough drift to play an extra frame at the exclusive trim end.
        let adjusted = step - self.position_error;
        let next = self.position + adjusted;
        self.position_error = (next - self.position) - adjusted;
        self.position = next;
        let i = pos as usize;
        let t = pos.fract() as f32;
        std::array::from_fn(|ch| {
            let data = if ch == 0 { &s.samples_l } else { &s.samples_r };
            let [a, b, c, d] = [
                i.saturating_sub(1).max(start),
                i,
                (i + 1).min(end - 1),
                (i + 2).min(end - 1),
            ]
            .map(|j| flush_denormal(data[j]));
            let m = (c - a) * 0.5;
            let k = (d - b) * 0.5;
            let x = flush_denormal(
                b + t * (m + t * (3. * (c - b) - 2. * m - k + t * (2. * (b - c) + m + k))),
            );
            let mem = &mut self.memory[ch];
            let mut low = |idx: usize, v: f32| {
                mem[idx] = flush_denormal(mem[idx] + self.poles[idx] * (v - mem[idx]));
                mem[idx]
            };
            let high = x - low(0, x);
            let band = low(1, high);
            let bass = low(2, band);
            flush_denormal(gain * (bass * self.gains[0] + (band - bass) * self.gains[1]))
        })
    }
}

// Each command slot doubles as its own garbage slot. The audio consumer
// always has room to retire the displaced Arc, even if the worker stalls.
const FREE: u8 = 0;
const READY: u8 = 1;
const RETIRED: u8 = 2;
struct Slot<T> {
    state: AtomicU8,
    command: UnsafeCell<(usize, Option<Arc<T>>)>,
}
// SAFETY: Only the mutex-serialized producer accesses FREE/RETIRED data.
// The sole engine consumer accesses READY data. Release/acquire transitions
// transfer exclusive ownership in both directions.
unsafe impl<T: Send + Sync> Sync for Slot<T> {}
/// Live replacement retains the last strong reference until worker cleanup.
///
/// ```rust,standalone_crate
/// use jishyn_dsp::*;
/// use std::sync::Arc;
/// #[global_allocator]
/// static GUARD: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
/// let mut engine=ShynkickEngine::new(48000.);
/// engine.params.layers[1].bus=LayerBusDest::BusB;
/// let queue=engine.sample_queue();
/// let make=|x|Arc::new(LoadedSample::new(vec![x;512],vec![x;512],48000.,String::new()));
/// let original=make(1.);
/// let weak=Arc::downgrade(&original);
/// queue.enqueue(1,Some(original)).unwrap();
/// let bank=ShynkickMsegBank::default();
/// assert_no_alloc::assert_no_alloc(||{
///     engine.trigger(36,1.,&bank);
///     assert!(engine.process_sample()[1][0]>0.);
///     for _ in 0..32 {engine.process_sample();}
/// });
/// queue.enqueue(1,Some(make(-1.))).unwrap();
/// assert_no_alloc::assert_no_alloc(||{
///     let [osc,sample,..]=engine.process_sample();
///     assert_ne!(osc[0],0.);
///     assert!(sample[0]<0.);
/// });
/// assert_eq!(weak.strong_count(),1);
/// queue.drain_garbage();
/// assert_eq!(weak.strong_count(),0);
/// ```
pub struct SampleSwapQueue<T = LoadedSample> {
    slots: [Slot<T>; 16],
    writer: Mutex<usize>,
}
impl<T> Default for SampleSwapQueue<T> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot {
                state: AtomicU8::new(FREE),
                command: UnsafeCell::new((0, None)),
            }),
            writer: Mutex::new(0),
        }
    }
}
impl<T> SampleSwapQueue<T> {
    /// Background thread. A full ring or invalid layer returns ownership.
    pub fn enqueue(&self, layer: usize, sample: Option<Arc<T>>) -> Result<(), Option<Arc<T>>> {
        let mut index = self.writer.lock().unwrap();
        let slot = &self.slots[*index];
        if layer >= SHYNKICK_MAX_LAYERS || slot.state.load(Ordering::Acquire) != FREE {
            return Err(sample);
        }
        // SAFETY: FREE slot under the producer lock.
        unsafe { *slot.command.get() = (layer, sample) };
        slot.state.store(READY, Ordering::Release);
        *index = (*index + 1) % self.slots.len();
        Ok(())
    }
    pub fn drain_garbage(&self) {
        let _guard = self.writer.lock().unwrap();
        for slot in &self.slots {
            if slot.state.load(Ordering::Acquire) == RETIRED {
                // SAFETY: RETIRED slot under the producer lock.
                unsafe { (*slot.command.get()).1 = None };
                slot.state.store(FREE, Ordering::Release);
            }
        }
    }
}

pub(super) struct SampleReceiver<T = LoadedSample> {
    queue: Arc<SampleSwapQueue<T>>,
    index: usize,
}
impl<T> Default for SampleReceiver<T> {
    fn default() -> Self {
        Self {
            queue: Arc::default(),
            index: 0,
        }
    }
}
impl<T> SampleReceiver<T> {
    pub fn queue(&self) -> Arc<SampleSwapQueue<T>> {
        self.queue.clone()
    }
    pub fn install(&mut self, mut swap: impl FnMut(usize, &mut Option<Arc<T>>)) {
        for _ in 0..self.queue.slots.len() {
            let slot = &self.queue.slots[self.index];
            if slot.state.load(Ordering::Acquire) != READY {
                break;
            }
            // SAFETY: private queue and non-cloneable receiver ensure one consumer.
            let (layer, sample) = unsafe { &mut *slot.command.get() };
            swap(*layer, sample);
            slot.state.store(RETIRED, Ordering::Release);
            self.index = (self.index + 1) % self.queue.slots.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playback(data: &[f32], source_sr: f32, host_sr: f32, params: SamplerParams) -> SamplerState {
        let mut state = SamplerState {
            sample: Some(Arc::new(LoadedSample::new(
                data.to_vec(),
                data.to_vec(),
                source_sr,
                String::new(),
            ))),
            ..Default::default()
        };
        state.trigger(&params, host_sr);
        state
    }

    // Isolate playback and envelope gain from the always-on tone filters.
    fn unfiltered(data: &[f32], params: SamplerParams) -> SamplerState {
        let mut state = playback(data, 48000., 48000., params);
        state.poles = [0., 1., 1.];
        state
    }

    #[test]
    fn trim_is_half_open_and_inverted_bounds_keep_a_minimum_slice() {
        let mut params = SamplerParams {
            start_norm: 0.25,
            end_norm: 0.75,
            ..Default::default()
        };
        let mut state = unfiltered(&[-1., -1., 0.25, 0.5, 0.75, 1., -1., -1.], params);
        for expected in [0.25, 0.5, 0.75, 1., 0., 0.] {
            assert_eq!(state.process_sample(1.), [expected; 2]);
        }

        params.start_norm = 0.75;
        params.end_norm = 0.25;
        let mut data = [1.; 2000];
        data[1500] = 0.5;
        let mut state = unfiltered(&data, params);
        for expected in [0.5, 1., 0.] {
            assert_eq!(state.process_sample(1.), [expected; 2]);
        }
    }

    #[test]
    fn fades_are_linear_with_independent_zero_length_bypass() {
        for (attack, release) in [(0., 0.), (1., 0.), (0., 2.), (1., 2.)] {
            let mut state = unfiltered(
                &[1.; 193],
                SamplerParams {
                    fade_in_ms: attack,
                    fade_out_ms: release,
                    ..Default::default()
                },
            );
            for i in 0..=192 {
                let expected = if attack > 0. && i < 48 {
                    i as f32 / 48.
                } else if release > 0. && i > 96 {
                    (192 - i) as f32 / 96.
                } else {
                    1.
                };
                let frame = state.process_sample(1.);
                assert!((frame[0] - expected).abs() < 1e-6, "frame {i}: {frame:?}");
            }
            assert_eq!(state.process_sample(1.), [0.; 2]);
        }
    }

    #[test]
    fn half_speed_hermite_reproduces_cubic_midpoint_weights() {
        // Combined tuning is -12 semitones. At position 1.5 the four
        // Hermite weights are [-1, 9, 9, -1] / 16.
        for (i, weight) in [-1., 9., 9., -1.].into_iter().enumerate() {
            let mut data = [0.; 4];
            data[i] = 1.;
            let mut state = unfiltered(
                &data,
                SamplerParams {
                    pitch_st: -11.,
                    fine_cents: -100.,
                    ..Default::default()
                },
            );
            for _ in 0..3 {
                assert!(state.process_sample(1.).into_iter().all(f32::is_finite));
            }
            assert_eq!(state.process_sample(1.), [weight / 16.; 2]);
        }
    }

    fn tone(hz: f32, sr: f32) -> Vec<f32> {
        (0..(sr as usize / 10))
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / sr).cos())
            .collect()
    }

    fn rms(state: &mut SamplerState, frames: usize) -> f32 {
        let mut power = 0.;
        for _ in 0..frames {
            let frame = state.process_sample(1.);
            assert!(frame.into_iter().all(f32::is_finite));
            power += frame[0] * frame[0];
        }
        (power / frames as f32).sqrt()
    }

    #[test]
    fn resampling_preserves_duration_and_rms() {
        let data = tone(440., 44100.);
        let levels = [44100., 96000.].map(|sr| {
            let mut state = playback(&data, 44100., sr, Default::default());
            let frames = sr as usize / 10;
            let level = rms(&mut state, frames - 1);
            assert!(state.process_sample(1.)[0] > 0.9);
            assert_eq!(state.process_sample(1.), [0.; 2], "host rate {sr}");
            level
        });
        assert!((levels[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
        assert!((levels[0] - levels[1]).abs() < 0.005);
    }

    #[test]
    fn tone_controls_attenuate_stop_bands_and_reverse_spectral_balance() {
        let response = |params| {
            [100., 8000.].map(|hz| {
                let mut state = playback(&tone(hz, 48000.), 48000., 48000., params);
                rms(&mut state, 2400); // Let the filters settle.
                rms(&mut state, 2400)
            })
        };
        let flat = SamplerParams::default();
        let [low, high] = response(flat);
        let hp = response(SamplerParams {
            hp_hz: 2000.,
            ..flat
        });
        let lp = response(SamplerParams {
            lp_hz: 1000.,
            ..flat
        });
        assert!(hp[0] < low * 0.1 && hp[1] > high * 0.8);
        assert!(lp[1] < high * 0.2 && lp[0] > low * 0.95);
        let bright = response(SamplerParams {
            tilt_db: 12.,
            ..flat
        });
        let dark = response(SamplerParams {
            tilt_db: -12.,
            ..flat
        });
        assert!(bright[0] < low * 0.6 && bright[1] > high * 1.5);
        assert!(dark[0] > low * 1.5 && dark[1] < high * 0.7);
    }

    #[test]
    fn mono_formats_duration_limit_and_invalid_input() {
        let path = std::env::temp_dir().join(format!("mono-{}.wav", std::process::id()));
        for bits in [8, 16, 24, 32] {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: bits,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::create(&path, spec).unwrap();
            writer.write_sample(1i32 << (bits - 2)).unwrap();
            writer.write_sample(0i32).unwrap();
            writer.finalize().unwrap();
            let sample = decode_wav_file(&path, None).unwrap();
            assert_eq!(sample.samples_l, [0.5, 0.]);
            assert_eq!(sample.samples_l, sample.samples_r);
        }
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        writer.write_sample(f32::NAN).unwrap();
        for _ in 0..80000 {
            writer.write_sample(0.25f32).unwrap();
        }
        writer.finalize().unwrap();
        let sample = decode_wav_file(&path, Some(48000)).unwrap();
        assert_eq!(sample.samples_r.len(), 480000);
        assert_eq!(sample.samples_r[0], 0.);
        std::fs::write(&path, b"RIFF").unwrap();
        assert!(decode_wav_file(&path, None).is_err());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn stalled_worker_preserves_retired_samples_until_drain() {
        let mut receiver = SampleReceiver::default();
        let queue = receiver.queue();
        let mut active = None;
        for _ in 0..2 {
            for _ in 0..queue.slots.len() {
                queue
                    .enqueue(
                        0,
                        Some(Arc::new(LoadedSample::new(
                            vec![1.],
                            vec![1.],
                            48000.,
                            String::new(),
                        ))),
                    )
                    .unwrap();
            }
            receiver.install(|_, s| std::mem::swap(&mut active, s));
            assert!(queue.enqueue(0, None).is_err());
            queue.drain_garbage();
        }
    }
}
