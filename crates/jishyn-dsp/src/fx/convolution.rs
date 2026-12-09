//! Zero-latency, zero-allocation, zero-drop 2-tier non-uniform partitioned stereo/true-stereo
//! Convolution Reverb engine (`ConvolutionStereo`), async IR preparation (`RawImpulse`,
//! `PreparedImpulse`), and wait-free SPSC swap/garbage-return bridge (`ConvolutionBank`).
//!
//! Partitioning layout (Gardner 2-tier, exact `0`-sample latency):
//! - Direct Head (`0..64` samples): 64-tap time-domain FIR.
//! - Tier 1 (`64..1024` samples): 15 uniform partitions of `64` samples (`128`-pt FFT, `65` unique bins).
//! - Tier 2 (`1024..N` samples, up to `10.0 s`): uniform partitions of `1024` samples (`2048`-pt FFT, `1025` unique bins).

use std::cell::UnsafeCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::oversample::Biquad;

use super::modulation::{fx_high_cut_hz, fx_low_cut_hz};
use super::{butterworth_hp_coeffs, butterworth_lp_coeffs, flush_denormal, track_idle};

pub const CONV_MAX_IR_SECS: f32 = 10.0;
pub const CONV_MAX_IR_SAMPLES: usize = 1_920_000; // 10.0 s @ 192 kHz
pub const CONV_WAVEFORM_BINS: usize = 128;

pub const CONV_SIZE_DEFAULT_NORM: f32 = 0.50; // 100% (1.00x)
pub const CONV_DECAY_DEFAULT_NORM: f32 = 1.00; // 100% (natural tail)
pub const CONV_PREDELAY_DEFAULT_NORM: f32 = 0.00; // 0.0 ms
pub const CONV_MIX_DEFAULT_NORM: f32 = 0.50; // 50%
pub const CONV_LOW_CUT_DEFAULT_NORM: f32 = 0.24; // ~60 Hz
pub const CONV_HIGH_CUT_DEFAULT_NORM: f32 = 1.00; // 20.0 kHz (Off)
pub const CONV_WIDTH_DEFAULT_NORM: f32 = 0.50; // 100%
pub const CONV_IR_GAIN_DEFAULT_NORM: f32 = 0.50; // 0.0 dB

const HEAD_LEN: usize = 64;
const HEAD_MASK: usize = HEAD_LEN - 1;
const T1_BLOCK: usize = 64;
const T1_FFT: usize = 128;
const T1_BINS: usize = T1_FFT / 2 + 1; // 65
const T1_PARTS: usize = 15; // covers 64..1024
const T2_BLOCK: usize = 1024;
const T2_FFT: usize = 2048;
const T2_BINS: usize = T2_FFT / 2 + 1; // 1025
const MAX_PREDELAY_SAMPLES: usize = 48_008; // > 250 ms @ 192 kHz

const SWAP_RING_CAP: usize = 256;
const SWAP_RING_MASK: usize = SWAP_RING_CAP - 1;

static NEXT_IR_GENERATION: AtomicU64 = AtomicU64::new(1);

#[inline]
pub fn conv_size_ratio(norm: f32) -> f32 {
    0.25 * 16.0_f32.powf(norm.clamp(0.0, 1.0))
}

#[inline]
pub fn conv_size_ratio_to_norm(ratio: f32) -> f32 {
    ((ratio.clamp(0.25, 4.0) / 0.25).log2() * 0.25).clamp(0.0, 1.0)
}

#[inline]
pub fn conv_decay_pct(norm: f32) -> f32 {
    5.0 + 95.0 * norm.clamp(0.0, 1.0)
}

#[inline]
pub fn conv_decay_pct_to_norm(pct: f32) -> f32 {
    ((pct.clamp(5.0, 100.0) - 5.0) / 95.0).clamp(0.0, 1.0)
}

#[inline]
pub fn conv_predelay_ms(norm: f32) -> f32 {
    let n = norm.clamp(0.0, 1.0);
    250.0 * n * n
}

#[inline]
pub fn conv_predelay_ms_to_norm(ms: f32) -> f32 {
    (ms.clamp(0.0, 250.0) / 250.0).sqrt().clamp(0.0, 1.0)
}

#[inline]
pub fn conv_width_pct(norm: f32) -> f32 {
    norm.clamp(0.0, 1.0) * 200.0
}

#[inline]
pub fn conv_ir_gain_db(norm: f32) -> f32 {
    (norm.clamp(0.0, 1.0) - 0.5) * 48.0
}

#[inline]
pub fn conv_ir_gain_db_to_norm(db: f32) -> f32 {
    (db.clamp(-24.0, 24.0) / 48.0 + 0.5).clamp(0.0, 1.0)
}

/// Channel topology of a decoded/prepared impulse response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpulseChannels {
    /// 1 kernel shared by L->L and R->R.
    Mono,
    /// 2 kernels: `[0] = L->L`, `[1] = R->R`.
    Stereo,
    /// 4 kernels: `[0] = L->L`, `[1] = L->R`, `[2] = R->L`, `[3] = R->R`.
    TrueStereo,
}

impl ImpulseChannels {
    #[inline]
    pub const fn kernel_count(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
            Self::TrueStereo => 4,
        }
    }
}

/// Key identifying the exact preparation parameters of a `PreparedImpulse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImpulsePrepKey {
    pub size_bits: u32,
    pub decay_bits: u32,
    pub reverse: bool,
    pub normalize: bool,
    pub sample_rate_bits: u32,
}

impl ImpulsePrepKey {
    #[inline]
    pub fn new(
        size_norm: f32,
        decay_norm: f32,
        reverse: bool,
        normalize: bool,
        sample_rate: f32,
    ) -> Self {
        // Quantize continuous knobs slightly for cache stability without audible stepping.
        let s = (size_norm.clamp(0.0, 1.0) * 1000.0).round() as u32;
        let d = (decay_norm.clamp(0.0, 1.0) * 1000.0).round() as u32;
        Self {
            size_bits: s,
            decay_bits: d,
            reverse,
            normalize,
            sample_rate_bits: sample_rate.max(1_000.0).round() as u32,
        }
    }
}

/// Decoded raw `.wav` impulse response cached off-RT so `SIZE`/`DECAY`/`REV`/`NORM`
/// changes can re-prepare without hitting disk again.
#[derive(Debug, Clone)]
pub struct RawImpulse {
    pub name: String,
    pub sample_rate: f32,
    pub channels: ImpulseChannels,
    /// `1`, `2`, or `4` equal-length channel buffers.
    pub data: Vec<Vec<f32>>,
}

impl RawImpulse {
    /// Decodes a 1-, 2-, or 4-channel `.wav` file (16/24/32-bit int or 32-bit float).
    pub fn load_wav(path: &Path) -> Result<Self, String> {
        let mut reader = hound::WavReader::open(path)
            .map_err(|e| format!("Failed to open IR '{}': {e}", path.display()))?;
        let spec = reader.spec();
        let ch = spec.channels as usize;
        if ch == 0 {
            return Err("IR WAV file has 0 channels".to_string());
        }
        let sample_rate = (spec.sample_rate as f32).max(1_000.0);

        let interleaved: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
            (hound::SampleFormat::Float, _) => reader
                .samples::<f32>()
                .map(|s| s.map(|v| if v.is_finite() { v } else { 0.0 }))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Failed reading float WAV samples: {e}"))?,
            (hound::SampleFormat::Int, bits) => {
                let scale = if bits <= 1 {
                    1.0_f32
                } else if bits >= 32 {
                    1.0_f32 / (i32::MAX as f32)
                } else {
                    1.0_f32 / ((1u64 << (bits - 1)) as f32)
                };
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| (v as f32) * scale))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("Failed reading int WAV samples: {e}"))?
            }
        };

        let total_frames = interleaved.len() / ch;
        if total_frames == 0 {
            return Err("IR WAV file is empty".to_string());
        }

        // Map channel counts: 1 -> Mono, 2 -> Stereo, 4 -> TrueStereo; 3 or >4 -> first 2 channels.
        let (channels, take_ch) = match ch {
            1 => (ImpulseChannels::Mono, 1),
            2 => (ImpulseChannels::Stereo, 2),
            4 => (ImpulseChannels::TrueStereo, 4),
            _ => (ImpulseChannels::Stereo, 2),
        };

        let mut data = vec![Vec::with_capacity(total_frames); take_ch];
        for frame in interleaved.chunks_exact(ch) {
            for c in 0..take_ch {
                data[c].push(frame[c]);
            }
        }

        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Impulse")
            .to_string();

        Ok(Self {
            name,
            sample_rate,
            channels,
            data,
        })
    }

    /// Constructs a `RawImpulse` directly from in-memory channel buffers (useful for tests).
    pub fn from_channels(
        name: impl Into<String>,
        sample_rate: f32,
        channels: ImpulseChannels,
        data: Vec<Vec<f32>>,
    ) -> Self {
        Self {
            name: name.into(),
            sample_rate: sample_rate.max(1_000.0),
            channels,
            data,
        }
    }
}

/// Pre-partitioned single-kernel FFT spectra for 2-tier Gardner convolution.
#[derive(Debug, Clone)]
pub struct PartitionedKernel {
    pub head: [f32; HEAD_LEN],
    /// `num_t1 <= 15` partitions, each `T1_BINS` (`65`) complex bins (pre-scaled by `1 / T1_FFT`).
    pub t1_spectra: Vec<[Complex32; T1_BINS]>,
    /// `num_t2` partitions, each `T2_BINS` (`1025`) complex bins (pre-scaled by `1 / T2_FFT`).
    pub t2_spectra: Vec<Box<[Complex32; T2_BINS]>>,
}

/// Immutable, pre-partitioned impulse response ready for lock-free audio-thread consumption.
#[derive(Debug, Clone)]
pub struct PreparedImpulse {
    pub generation: u64,
    pub name: String,
    pub channels: ImpulseChannels,
    pub sample_rate: f32,
    pub length_samples: usize,
    pub duration_secs: f32,
    pub kernels: Vec<PartitionedKernel>,
    pub waveform_env: [f32; CONV_WAVEFORM_BINS],
    pub prep_key: ImpulsePrepKey,
}

impl PreparedImpulse {
    /// Prepares a `RawImpulse` off the audio thread: resamples for host rate & `SIZE`,
    /// applies `REV`, `DECAY`, `NORM`, computes waveform preview bins, and pre-partitions FFTs.
    pub fn prepare(
        raw: &RawImpulse,
        host_sample_rate: f32,
        size_norm: f32,
        decay_norm: f32,
        reverse: bool,
        normalize: bool,
    ) -> Self {
        let host_sr = host_sample_rate.max(1_000.0);
        let size_ratio = conv_size_ratio(size_norm);
        let effective_ratio = ((host_sr / raw.sample_rate.max(1_000.0)) * size_ratio).max(0.01);
        let max_len = ((host_sr * CONV_MAX_IR_SECS).round() as usize).clamp(1, CONV_MAX_IR_SAMPLES);

        let src_len = raw.data.first().map_or(0, Vec::len);
        let out_len =
            ((src_len as f64 * effective_ratio as f64).round() as usize).clamp(1, max_len);
        let truncated = (src_len as f64 * effective_ratio as f64).round() as usize > max_len;

        let ch_count = raw.channels.kernel_count().min(raw.data.len()).max(1);
        let mut shaped: Vec<Vec<f32>> = Vec::with_capacity(ch_count);

        for src in raw.data.iter().take(ch_count) {
            let mut buf = vec![0.0_f32; out_len];
            if (effective_ratio - 1.0).abs() < 1e-5 && src.len() >= out_len {
                buf.copy_from_slice(&src[..out_len]);
            } else {
                let inv_ratio = 1.0_f64 / effective_ratio as f64;
                let max_idx = src.len().saturating_sub(1);
                for (i, dst) in buf.iter_mut().enumerate() {
                    let pos = i as f64 * inv_ratio;
                    let idx0 = (pos as usize).min(max_idx);
                    let idx1 = (idx0 + 1).min(max_idx);
                    let frac = (pos - idx0 as f64).clamp(0.0, 1.0) as f32;
                    let s0 = src[idx0];
                    let s1 = src[idx1];
                    *dst = s0 + (s1 - s0) * frac;
                }
            }

            if truncated {
                let fade = ((host_sr * 0.010) as usize).min(out_len / 4);
                if fade > 1 {
                    let start = out_len - fade;
                    for i in 0..fade {
                        let t = i as f32 / (fade - 1) as f32;
                        let w = 0.5 * (1.0 + (std::f32::consts::PI * t).cos());
                        buf[start + i] *= w;
                    }
                }
            }

            if reverse {
                buf.reverse();
            }

            // Exponential DECAY shaping (100% = unity; lower values hit -60 dB at decay_pct of IR).
            let decay_pct = conv_decay_pct(decay_norm);
            if decay_norm < 0.999 && out_len > 1 {
                let frac = (decay_pct / 100.0).clamp(0.05, 1.0);
                let k = 6.907_755_4 * (1.0 / frac - 1.0);
                let inv_len = 1.0 / (out_len - 1) as f32;
                for (i, s) in buf.iter_mut().enumerate() {
                    let t = i as f32 * inv_len;
                    *s *= (-k * t).exp();
                }
            }

            shaped.push(buf);
        }

        // RMS / energy auto-gain normalization across channels.
        if normalize {
            let mut sum_sq = 0.0_f64;
            for ch_buf in &shaped {
                for &s in ch_buf {
                    sum_sq += (s as f64) * (s as f64);
                }
            }
            let energy = (sum_sq / ch_count as f64).sqrt() as f32;
            if energy > 1e-6 {
                let gain = (0.25 / energy).clamp(0.015_625, 16.0);
                for ch_buf in &mut shaped {
                    for s in ch_buf.iter_mut() {
                        *s *= gain;
                    }
                }
            }
        }

        // Downsampled peak waveform envelope for UI scope rendering.
        let mut waveform_env = [0.0_f32; CONV_WAVEFORM_BINS];
        let mut max_env = 0.0_f32;
        for (bin, dst) in waveform_env.iter_mut().enumerate() {
            let start = (bin * out_len) / CONV_WAVEFORM_BINS;
            let end = (((bin + 1) * out_len) / CONV_WAVEFORM_BINS)
                .max(start + 1)
                .min(out_len);
            let mut peak = 0.0_f32;
            for ch_buf in &shaped {
                for &s in &ch_buf[start..end] {
                    peak = peak.max(s.abs());
                }
            }
            *dst = peak;
            max_env = max_env.max(peak);
        }
        if max_env > 1e-6 {
            let inv_max = 1.0 / max_env;
            for v in &mut waveform_env {
                *v = (*v * inv_max).clamp(0.0, 1.0);
            }
        }

        // Partition each kernel into Head + Tier 1 + Tier 2 spectra.
        let mut planner = FftPlanner::<f32>::new();
        let fft_t1 = planner.plan_fft_forward(T1_FFT);
        let fft_t2 = planner.plan_fft_forward(T2_FFT);
        let mut t1_buf = [Complex32::new(0.0, 0.0); T1_FFT];
        let mut t2_buf = vec![Complex32::new(0.0, 0.0); T2_FFT];

        let t1_scale = 1.0 / T1_FFT as f32;
        let t2_scale = 1.0 / T2_FFT as f32;

        let mut kernels = Vec::with_capacity(ch_count);
        for ch_buf in &shaped {
            let mut head = [0.0_f32; HEAD_LEN];
            let head_n = out_len.min(HEAD_LEN);
            head[..head_n].copy_from_slice(&ch_buf[..head_n]);

            let mut t1_spectra = Vec::new();
            if out_len > HEAD_LEN {
                let t1_end = out_len.min(HEAD_LEN + T1_PARTS * T1_BLOCK);
                let num_t1 = (t1_end - HEAD_LEN).div_ceil(T1_BLOCK);
                t1_spectra.reserve(num_t1);
                for p in 0..num_t1 {
                    let offset = HEAD_LEN + p * T1_BLOCK;
                    let end = (offset + T1_BLOCK).min(out_len);
                    for v in &mut t1_buf {
                        *v = Complex32::new(0.0, 0.0);
                    }
                    for (i, &s) in ch_buf[offset..end].iter().enumerate() {
                        t1_buf[i] = Complex32::new(s, 0.0);
                    }
                    fft_t1.process(&mut t1_buf);
                    let mut spec = [Complex32::new(0.0, 0.0); T1_BINS];
                    for k in 0..T1_BINS {
                        spec[k] = t1_buf[k] * t1_scale;
                    }
                    t1_spectra.push(spec);
                }
            }

            let mut t2_spectra = Vec::new();
            let t2_start = HEAD_LEN + T1_PARTS * T1_BLOCK; // 1024
            if out_len > t2_start {
                let num_t2 = (out_len - t2_start).div_ceil(T2_BLOCK);
                t2_spectra.reserve(num_t2);
                for p in 0..num_t2 {
                    let offset = t2_start + p * T2_BLOCK;
                    let end = (offset + T2_BLOCK).min(out_len);
                    for v in &mut t2_buf {
                        *v = Complex32::new(0.0, 0.0);
                    }
                    for (i, &s) in ch_buf[offset..end].iter().enumerate() {
                        t2_buf[i] = Complex32::new(s, 0.0);
                    }
                    fft_t2.process(&mut t2_buf);
                    let mut spec = Box::new([Complex32::new(0.0, 0.0); T2_BINS]);
                    for k in 0..T2_BINS {
                        spec[k] = t2_buf[k] * t2_scale;
                    }
                    t2_spectra.push(spec);
                }
            }

            kernels.push(PartitionedKernel {
                head,
                t1_spectra,
                t2_spectra,
            });
        }

        let generation = NEXT_IR_GENERATION.fetch_add(1, Ordering::Relaxed);
        Self {
            generation,
            name: raw.name.clone(),
            channels: raw.channels,
            sample_rate: host_sr,
            length_samples: out_len,
            duration_secs: out_len as f32 / host_sr,
            kernels,
            waveform_env,
            prep_key: ImpulsePrepKey::new(size_norm, decay_norm, reverse, normalize, host_sr),
        }
    }
}

/// UI-readable snapshot of the currently loaded IR for a convolution slot (read off-RT).
#[derive(Debug, Clone)]
pub struct ConvolutionUiInfo {
    pub has_ir: bool,
    pub name: String,
    pub duration_secs: f32,
    pub waveform_env: [f32; CONV_WAVEFORM_BINS],
    pub prep_key: Option<ImpulsePrepKey>,
}

impl Default for ConvolutionUiInfo {
    fn default() -> Self {
        Self {
            has_ir: false,
            name: "<None>".to_string(),
            duration_secs: 0.0,
            waveform_env: [0.0; CONV_WAVEFORM_BINS],
            prep_key: None,
        }
    }
}

/// Single command pushed off-RT to swap an IR slot on the audio thread.
pub struct ImpulseSwapCmd {
    pub slot_flat: usize,
    pub impulse: Option<Arc<PreparedImpulse>>,
}

struct LockFreeRing<T> {
    slots: [UnsafeCell<Option<T>>; SWAP_RING_CAP],
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: Single producer / single consumer protocol synchronized via Acquire/Release head/tail.
unsafe impl<T: Send> Sync for LockFreeRing<T> {}
unsafe impl<T: Send> Send for LockFreeRing<T> {}

impl<T> LockFreeRing<T> {
    fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| UnsafeCell::new(None)),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn has_space(&self) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        head.wrapping_sub(tail) < SWAP_RING_CAP
    }

    #[inline]
    fn try_push(&self, item: T) -> Result<(), T> {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= SWAP_RING_CAP {
            return Err(item);
        }
        let idx = head & SWAP_RING_MASK;
        // SAFETY: Producer exclusively owns `slots[idx]` until `head` is published.
        unsafe {
            *self.slots[idx].get() = Some(item);
        }
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    #[inline]
    fn try_pop(&self) -> Option<T> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail == head {
            return None;
        }
        let idx = tail & SWAP_RING_MASK;
        // SAFETY: Consumer exclusively owns `slots[idx]` after observing `head` with Acquire.
        let item = unsafe { (*self.slots[idx].get()).take() };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        item
    }
}

/// Wait-free bridge for swapping `PreparedImpulse` instances into RT-owned storage and
/// returning displaced `Arc<PreparedImpulse>`s off-RT for zero-drop audio-thread safety.
pub struct ConvolutionBank {
    num_slots: usize,
    cmd_ring: LockFreeRing<ImpulseSwapCmd>,
    garbage_ring: LockFreeRing<Arc<PreparedImpulse>>,
    cmd_producer_lock: Mutex<()>,
    garbage_consumer_lock: Mutex<()>,
    sync_requested: AtomicBool,
    ui_rev: AtomicU64,
    ui_info: Mutex<Vec<ConvolutionUiInfo>>,
}

impl ConvolutionBank {
    pub fn new(num_slots: usize) -> Self {
        let n = num_slots.max(1);
        Self {
            num_slots: n,
            cmd_ring: LockFreeRing::new(),
            garbage_ring: LockFreeRing::new(),
            cmd_producer_lock: Mutex::new(()),
            garbage_consumer_lock: Mutex::new(()),
            sync_requested: AtomicBool::new(false),
            ui_rev: AtomicU64::new(0),
            ui_info: Mutex::new(vec![ConvolutionUiInfo::default(); n]),
        }
    }

    #[inline]
    pub fn num_slots(&self) -> usize {
        self.num_slots
    }

    /// Signals the background convolution loader/provisioning thread to wake and resync slots.
    #[inline]
    pub fn request_sync(&self) {
        self.sync_requested.store(true, Ordering::Release);
    }

    /// Wait-free predicate polled by the audio thread to wake a parked provisioning worker.
    #[inline]
    pub fn has_sync_request(&self) -> bool {
        self.sync_requested.load(Ordering::Acquire)
    }

    /// Atomically clears and returns whether a convolution sync was requested.
    #[inline]
    pub fn take_sync_request(&self) -> bool {
        self.sync_requested.swap(false, Ordering::AcqRel)
    }

    /// Monotonic revision counter bumped whenever any slot's prepared impulse changes.
    #[inline]
    pub fn ui_rev(&self) -> u64 {
        self.ui_rev.load(Ordering::Acquire)
    }

    /// Non-RT: drains and drops any `Arc<PreparedImpulse>` retired by the audio thread.
    pub fn drain_garbage(&self) {
        if let Ok(_g) = self.garbage_consumer_lock.lock() {
            while let Some(retired) = self.garbage_ring.try_pop() {
                drop(retired);
            }
        }
    }

    /// Non-RT: installs a new `PreparedImpulse` (or `None` to clear) for `slot_flat`.
    /// Returns `true` if queued for the audio thread, or `false` if the command ring is full
    /// (in which case `sync_requested` is set so the caller/worker retries).
    pub fn set_slot_impulse(
        &self,
        slot_flat: usize,
        impulse: Option<Arc<PreparedImpulse>>,
    ) -> bool {
        if slot_flat >= self.num_slots {
            return false;
        }
        self.drain_garbage();
        let next_info = if let Some(ref ir) = impulse {
            ConvolutionUiInfo {
                has_ir: true,
                name: ir.name.clone(),
                duration_secs: ir.duration_secs,
                waveform_env: ir.waveform_env,
                prep_key: Some(ir.prep_key),
            }
        } else {
            ConvolutionUiInfo::default()
        };

        let pushed = if let Ok(_g) = self.cmd_producer_lock.lock() {
            self.cmd_ring
                .try_push(ImpulseSwapCmd { slot_flat, impulse })
                .is_ok()
        } else {
            false
        };

        if pushed {
            if let Ok(mut infos) = self.ui_info.lock() {
                if let Some(info) = infos.get_mut(slot_flat) {
                    *info = next_info;
                }
            }
            self.ui_rev.fetch_add(1, Ordering::Release);
            true
        } else {
            self.request_sync();
            false
        }
    }

    /// Non-RT: reads the current UI info snapshot for `slot_flat`.
    pub fn ui_info(&self, slot_flat: usize) -> ConvolutionUiInfo {
        if let Ok(infos) = self.ui_info.lock() {
            infos.get(slot_flat).cloned().unwrap_or_default()
        } else {
            ConvolutionUiInfo::default()
        }
    }

    /// Audio thread (wait-free, zero alloc, zero drop): installs any pending impulse swaps into
    /// `rt_slots` and retires displaced `Arc<PreparedImpulse>`s to `garbage_ring`.
    #[inline]
    pub fn poll_rt(&self, rt_slots: &mut [Option<Arc<PreparedImpulse>>]) {
        while self.garbage_ring.has_space() {
            let Some(cmd) = self.cmd_ring.try_pop() else {
                return;
            };
            if let Some(dst) = rt_slots.get_mut(cmd.slot_flat) {
                let old = std::mem::replace(dst, cmd.impulse);
                if let Some(old_arc) = old {
                    let _ = self.garbage_ring.try_push(old_arc);
                }
            } else if let Some(unused) = cmd.impulse {
                let _ = self.garbage_ring.try_push(unused);
            }
        }
    }
}

/// Real-time 2-tier Gardner stereo/true-stereo convolution processor.
/// Zero heap allocations and zero drops inside `process()`.
pub struct ConvolutionStereo {
    sample_rate: f32,
    fft_t1_fwd: Arc<dyn Fft<f32>>,
    fft_t1_inv: Arc<dyn Fft<f32>>,
    fft_t2_fwd: Arc<dyn Fft<f32>>,
    fft_t2_inv: Arc<dyn Fft<f32>>,

    // Direct head 64-sample input ring per channel (L, R).
    head_in: [[f32; HEAD_LEN]; 2],
    head_pos: usize,

    // Tier 1 (64-sample blocks, 128-pt FFT, 15 partitions).
    t1_in: [[f32; T1_BLOCK]; 2],
    t1_out: [[f32; T1_BLOCK]; 2],
    t1_overlap: [[f32; T1_BLOCK]; 2],
    t1_pos: usize,
    t1_fdl: [Box<[[Complex32; T1_BINS]; T1_PARTS]>; 2],
    t1_fdl_head: usize,
    t1_fft_buf: [Complex32; T1_FFT],
    t1_acc_l: [Complex32; T1_BINS],
    t1_acc_r: [Complex32; T1_BINS],

    // Tier 2 (1024-sample blocks, 2048-pt FFT, dynamic max partitions for 10 s at host SR).
    t2_in: [Box<[f32; T2_BLOCK]>; 2],
    t2_out: [Box<[f32; T2_BLOCK]>; 2],
    t2_overlap: [Box<[f32; T2_BLOCK]>; 2],
    t2_pos: usize,
    t2_fdl: [Vec<Box<[Complex32; T2_BINS]>>; 2],
    t2_fdl_head: usize,
    t2_max_parts: usize,
    t2_fft_buf: Box<[Complex32; T2_FFT]>,
    t2_acc_l: Box<[Complex32; T2_BINS]>,
    t2_acc_r: Box<[Complex32; T2_BINS]>,

    // Pre-delay stereo ring buffer (0..250 ms).
    predelay_buf: [Vec<f32>; 2],
    predelay_write: usize,
    predelay_smoothed: f32,
    predelay_smooth_coeff: f32,

    // Wet-path Butterworth 2nd-order HPF / LPF.
    hp: [Biquad; 2],
    lp: [Biquad; 2],
    last_lo_cut_hz: f32,
    last_hi_cut_hz: f32,
    last_filter_sr: f32,

    // Click-free swap crossfade & idle tracking.
    last_ir_gen: u64,
    xfade_samples_left: u32,
    xfade_total_samples: u32,
    xfade_hold_l: f32,
    xfade_hold_r: f32,
    last_wet_l: f32,
    last_wet_r: f32,
    idle_samples: u32,
}

impl ConvolutionStereo {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        let mut planner = FftPlanner::<f32>::new();
        let fft_t1_fwd = planner.plan_fft_forward(T1_FFT);
        let fft_t1_inv = planner.plan_fft_inverse(T1_FFT);
        let fft_t2_fwd = planner.plan_fft_forward(T2_FFT);
        let fft_t2_inv = planner.plan_fft_inverse(T2_FFT);

        let t2_max_parts = Self::max_t2_parts_for_sr(sr);
        let t2_fdl = [
            Self::alloc_t2_fdl(t2_max_parts),
            Self::alloc_t2_fdl(t2_max_parts),
        ];

        Self {
            sample_rate: sr,
            fft_t1_fwd,
            fft_t1_inv,
            fft_t2_fwd,
            fft_t2_inv,
            head_in: [[0.0; HEAD_LEN]; 2],
            head_pos: 0,
            t1_in: [[0.0; T1_BLOCK]; 2],
            t1_out: [[0.0; T1_BLOCK]; 2],
            t1_overlap: [[0.0; T1_BLOCK]; 2],
            t1_pos: 0,
            t1_fdl: [
                Box::new([[Complex32::new(0.0, 0.0); T1_BINS]; T1_PARTS]),
                Box::new([[Complex32::new(0.0, 0.0); T1_BINS]; T1_PARTS]),
            ],
            t1_fdl_head: 0,
            t1_fft_buf: [Complex32::new(0.0, 0.0); T1_FFT],
            t1_acc_l: [Complex32::new(0.0, 0.0); T1_BINS],
            t1_acc_r: [Complex32::new(0.0, 0.0); T1_BINS],
            t2_in: [Box::new([0.0; T2_BLOCK]), Box::new([0.0; T2_BLOCK])],
            t2_out: [Box::new([0.0; T2_BLOCK]), Box::new([0.0; T2_BLOCK])],
            t2_overlap: [Box::new([0.0; T2_BLOCK]), Box::new([0.0; T2_BLOCK])],
            t2_pos: 0,
            t2_fdl,
            t2_fdl_head: 0,
            t2_max_parts,
            t2_fft_buf: Box::new([Complex32::new(0.0, 0.0); T2_FFT]),
            t2_acc_l: Box::new([Complex32::new(0.0, 0.0); T2_BINS]),
            t2_acc_r: Box::new([Complex32::new(0.0, 0.0); T2_BINS]),
            predelay_buf: [
                vec![0.0; MAX_PREDELAY_SAMPLES],
                vec![0.0; MAX_PREDELAY_SAMPLES],
            ],
            predelay_write: 0,
            predelay_smoothed: 0.0,
            predelay_smooth_coeff: 1.0 - (-1.0 / (0.0025 * sr)).exp(),
            hp: [Biquad::default(); 2],
            lp: [Biquad::default(); 2],
            last_lo_cut_hz: -1.0,
            last_hi_cut_hz: -1.0,
            last_filter_sr: 0.0,
            last_ir_gen: 0,
            xfade_samples_left: 0,
            xfade_total_samples: ((sr * 0.020).round() as u32).max(16),
            xfade_hold_l: 0.0,
            xfade_hold_r: 0.0,
            last_wet_l: 0.0,
            last_wet_r: 0.0,
            idle_samples: 0,
        }
    }

    #[inline]
    fn max_t2_parts_for_sr(sr: f32) -> usize {
        let max_len = ((sr * CONV_MAX_IR_SECS).round() as usize).clamp(1, CONV_MAX_IR_SAMPLES);
        let t2_start = HEAD_LEN + T1_PARTS * T1_BLOCK;
        max_len.saturating_sub(t2_start).div_ceil(T2_BLOCK).max(1)
    }

    fn alloc_t2_fdl(parts: usize) -> Vec<Box<[Complex32; T2_BINS]>> {
        (0..parts)
            .map(|_| Box::new([Complex32::new(0.0, 0.0); T2_BINS]))
            .collect()
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.xfade_total_samples = ((sr * 0.020).round() as u32).max(16);
        self.predelay_smooth_coeff = 1.0 - (-1.0 / (0.0025 * sr)).exp();
        let needed = Self::max_t2_parts_for_sr(sr);
        if needed > self.t2_max_parts {
            self.t2_max_parts = needed;
            self.t2_fdl = [Self::alloc_t2_fdl(needed), Self::alloc_t2_fdl(needed)];
        }
        self.last_filter_sr = 0.0;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.head_in = [[0.0; HEAD_LEN]; 2];
        self.head_pos = 0;
        self.t1_in = [[0.0; T1_BLOCK]; 2];
        self.t1_out = [[0.0; T1_BLOCK]; 2];
        self.t1_overlap = [[0.0; T1_BLOCK]; 2];
        self.t1_pos = 0;
        for fdl_ch in &mut self.t1_fdl {
            for slot in fdl_ch.iter_mut() {
                slot.fill(Complex32::new(0.0, 0.0));
            }
        }
        self.t1_fdl_head = 0;

        for ch in 0..2 {
            self.t2_in[ch].fill(0.0);
            self.t2_out[ch].fill(0.0);
            self.t2_overlap[ch].fill(0.0);
            for slot in &mut self.t2_fdl[ch] {
                slot.fill(Complex32::new(0.0, 0.0));
            }
            self.predelay_buf[ch].fill(0.0);
        }
        self.t2_pos = 0;
        self.t2_fdl_head = 0;
        self.predelay_write = 0;
        self.hp = [Biquad::default(); 2];
        self.lp = [Biquad::default(); 2];
        self.xfade_samples_left = 0;
        self.xfade_hold_l = 0.0;
        self.xfade_hold_r = 0.0;
        self.last_wet_l = 0.0;
        self.last_wet_r = 0.0;
        self.idle_samples = 0;
    }

    fn reset_convolution_state(&mut self) {
        self.head_in = [[0.0; HEAD_LEN]; 2];
        self.head_pos = 0;
        self.t1_in = [[0.0; T1_BLOCK]; 2];
        self.t1_out = [[0.0; T1_BLOCK]; 2];
        self.t1_overlap = [[0.0; T1_BLOCK]; 2];
        self.t1_pos = 0;
        for fdl_ch in &mut self.t1_fdl {
            for slot in fdl_ch.iter_mut() {
                slot.fill(Complex32::new(0.0, 0.0));
            }
        }
        self.t1_fdl_head = 0;

        for ch in 0..2 {
            self.t2_in[ch].fill(0.0);
            self.t2_out[ch].fill(0.0);
            self.t2_overlap[ch].fill(0.0);
            for slot in &mut self.t2_fdl[ch] {
                slot.fill(Complex32::new(0.0, 0.0));
            }
        }
        self.t2_pos = 0;
        self.t2_fdl_head = 0;
    }

    #[inline]
    fn update_filters(&mut self, lo_norm: f32, hi_norm: f32) {
        let lo_hz = fx_low_cut_hz(lo_norm);
        let hi_hz = fx_high_cut_hz(hi_norm);
        let sr = self.sample_rate;
        if (sr - self.last_filter_sr).abs() > 1.0 || (lo_hz - self.last_lo_cut_hz).abs() > 0.25 {
            let coeffs = butterworth_hp_coeffs(sr as f64, lo_hz as f64);
            self.hp[0].set_coeffs(coeffs);
            self.hp[1].set_coeffs(coeffs);
            self.last_lo_cut_hz = lo_hz;
        }
        if (sr - self.last_filter_sr).abs() > 1.0 || (hi_hz - self.last_hi_cut_hz).abs() > 0.5 {
            let coeffs = butterworth_lp_coeffs(sr as f64, hi_hz as f64);
            self.lp[0].set_coeffs(coeffs);
            self.lp[1].set_coeffs(coeffs);
            self.last_hi_cut_hz = hi_hz;
        }
        self.last_filter_sr = sr;
    }

    fn process_tier1_block(&mut self, ir: &PreparedImpulse) {
        // Forward FFT both input channels into t1_fdl[ch][t1_fdl_head].
        for ch in 0..2 {
            for i in 0..T1_BLOCK {
                self.t1_fft_buf[i] = Complex32::new(self.t1_in[ch][i], 0.0);
            }
            for v in self.t1_fft_buf.iter_mut().take(T1_FFT).skip(T1_BLOCK) {
                *v = Complex32::new(0.0, 0.0);
            }
            self.fft_t1_fwd.process(&mut self.t1_fft_buf);
            self.t1_fdl[ch][self.t1_fdl_head].copy_from_slice(&self.t1_fft_buf[..T1_BINS]);
        }

        let num_parts = ir.kernels[0].t1_spectra.len().min(T1_PARTS);
        if num_parts == 0 {
            self.t1_out[0] = self.t1_overlap[0];
            self.t1_out[1] = self.t1_overlap[1];
            self.t1_overlap = [[0.0; T1_BLOCK]; 2];
            self.t1_fdl_head = (self.t1_fdl_head + 1) % T1_PARTS;
            return;
        }

        self.t1_acc_l.fill(Complex32::new(0.0, 0.0));
        self.t1_acc_r.fill(Complex32::new(0.0, 0.0));

        match ir.channels {
            ImpulseChannels::Mono => {
                let k_spec = &ir.kernels[0].t1_spectra;
                for (p, h) in k_spec.iter().enumerate().take(num_parts) {
                    let fdl_idx = (self.t1_fdl_head + T1_PARTS - p) % T1_PARTS;
                    let xl = &self.t1_fdl[0][fdl_idx];
                    let xr = &self.t1_fdl[1][fdl_idx];
                    for k in 0..T1_BINS {
                        self.t1_acc_l[k] += xl[k] * h[k];
                        self.t1_acc_r[k] += xr[k] * h[k];
                    }
                }
            }
            ImpulseChannels::Stereo => {
                let hl_spec = &ir.kernels[0].t1_spectra;
                let hr_spec = &ir.kernels[1].t1_spectra;
                for p in 0..num_parts {
                    let fdl_idx = (self.t1_fdl_head + T1_PARTS - p) % T1_PARTS;
                    let xl = &self.t1_fdl[0][fdl_idx];
                    let xr = &self.t1_fdl[1][fdl_idx];
                    let hl = &hl_spec[p];
                    let hr = &hr_spec[p];
                    for k in 0..T1_BINS {
                        self.t1_acc_l[k] += xl[k] * hl[k];
                        self.t1_acc_r[k] += xr[k] * hr[k];
                    }
                }
            }
            ImpulseChannels::TrueStereo => {
                let h_ll = &ir.kernels[0].t1_spectra;
                let h_lr = &ir.kernels[1].t1_spectra;
                let h_rl = &ir.kernels[2].t1_spectra;
                let h_rr = &ir.kernels[3].t1_spectra;
                for p in 0..num_parts {
                    let fdl_idx = (self.t1_fdl_head + T1_PARTS - p) % T1_PARTS;
                    let xl = &self.t1_fdl[0][fdl_idx];
                    let xr = &self.t1_fdl[1][fdl_idx];
                    let ll = &h_ll[p];
                    let lr = &h_lr[p];
                    let rl = &h_rl[p];
                    let rr = &h_rr[p];
                    for k in 0..T1_BINS {
                        self.t1_acc_l[k] += xl[k] * ll[k] + xr[k] * rl[k];
                        self.t1_acc_r[k] += xl[k] * lr[k] + xr[k] * rr[k];
                    }
                }
            }
        }

        // Reconstruct conjugate-symmetric full spectrum and IFFT L then R.
        for ch in 0..2 {
            let acc = if ch == 0 {
                &self.t1_acc_l
            } else {
                &self.t1_acc_r
            };
            self.t1_fft_buf[..T1_BINS].copy_from_slice(acc);
            for k in 1..(T1_BINS - 1) {
                self.t1_fft_buf[T1_FFT - k] = acc[k].conj();
            }
            self.fft_t1_inv.process(&mut self.t1_fft_buf);
            for i in 0..T1_BLOCK {
                self.t1_out[ch][i] = self.t1_overlap[ch][i] + self.t1_fft_buf[i].re;
                self.t1_overlap[ch][i] = self.t1_fft_buf[T1_BLOCK + i].re;
            }
        }

        self.t1_fdl_head = (self.t1_fdl_head + 1) % T1_PARTS;
    }

    fn process_tier2_block(&mut self, ir: &PreparedImpulse) {
        let fdl_cap = self.t2_max_parts;
        for ch in 0..2 {
            for i in 0..T2_BLOCK {
                self.t2_fft_buf[i] = Complex32::new(self.t2_in[ch][i], 0.0);
            }
            for i in T2_BLOCK..T2_FFT {
                self.t2_fft_buf[i] = Complex32::new(0.0, 0.0);
            }
            self.fft_t2_fwd.process(self.t2_fft_buf.as_mut_slice());
            self.t2_fdl[ch][self.t2_fdl_head].copy_from_slice(&self.t2_fft_buf[..T2_BINS]);
        }

        let num_parts = ir.kernels[0].t2_spectra.len().min(fdl_cap);
        if num_parts == 0 {
            self.t2_out[0].copy_from_slice(self.t2_overlap[0].as_slice());
            self.t2_out[1].copy_from_slice(self.t2_overlap[1].as_slice());
            self.t2_overlap[0].fill(0.0);
            self.t2_overlap[1].fill(0.0);
            self.t2_fdl_head = (self.t2_fdl_head + 1) % fdl_cap;
            return;
        }

        self.t2_acc_l.fill(Complex32::new(0.0, 0.0));
        self.t2_acc_r.fill(Complex32::new(0.0, 0.0));

        match ir.channels {
            ImpulseChannels::Mono => {
                let k_spec = &ir.kernels[0].t2_spectra;
                for (p, h) in k_spec.iter().enumerate().take(num_parts) {
                    let fdl_idx = (self.t2_fdl_head + fdl_cap - p) % fdl_cap;
                    let xl = &self.t2_fdl[0][fdl_idx];
                    let xr = &self.t2_fdl[1][fdl_idx];
                    for k in 0..T2_BINS {
                        self.t2_acc_l[k] += xl[k] * h[k];
                        self.t2_acc_r[k] += xr[k] * h[k];
                    }
                }
            }
            ImpulseChannels::Stereo => {
                let hl_spec = &ir.kernels[0].t2_spectra;
                let hr_spec = &ir.kernels[1].t2_spectra;
                for p in 0..num_parts {
                    let fdl_idx = (self.t2_fdl_head + fdl_cap - p) % fdl_cap;
                    let xl = &self.t2_fdl[0][fdl_idx];
                    let xr = &self.t2_fdl[1][fdl_idx];
                    let hl = &hl_spec[p];
                    let hr = &hr_spec[p];
                    for k in 0..T2_BINS {
                        self.t2_acc_l[k] += xl[k] * hl[k];
                        self.t2_acc_r[k] += xr[k] * hr[k];
                    }
                }
            }
            ImpulseChannels::TrueStereo => {
                let h_ll = &ir.kernels[0].t2_spectra;
                let h_lr = &ir.kernels[1].t2_spectra;
                let h_rl = &ir.kernels[2].t2_spectra;
                let h_rr = &ir.kernels[3].t2_spectra;
                for p in 0..num_parts {
                    let fdl_idx = (self.t2_fdl_head + fdl_cap - p) % fdl_cap;
                    let xl = &self.t2_fdl[0][fdl_idx];
                    let xr = &self.t2_fdl[1][fdl_idx];
                    let ll = &h_ll[p];
                    let lr = &h_lr[p];
                    let rl = &h_rl[p];
                    let rr = &h_rr[p];
                    for k in 0..T2_BINS {
                        self.t2_acc_l[k] += xl[k] * ll[k] + xr[k] * rl[k];
                        self.t2_acc_r[k] += xl[k] * lr[k] + xr[k] * rr[k];
                    }
                }
            }
        }

        for ch in 0..2 {
            let acc = if ch == 0 {
                self.t2_acc_l.as_slice()
            } else {
                self.t2_acc_r.as_slice()
            };
            self.t2_fft_buf[..T2_BINS].copy_from_slice(acc);
            for k in 1..(T2_BINS - 1) {
                self.t2_fft_buf[T2_FFT - k] = acc[k].conj();
            }
            self.fft_t2_inv.process(self.t2_fft_buf.as_mut_slice());
            for i in 0..T2_BLOCK {
                self.t2_out[ch][i] = self.t2_overlap[ch][i] + self.t2_fft_buf[i].re;
                self.t2_overlap[ch][i] = self.t2_fft_buf[T2_BLOCK + i].re;
            }
        }

        self.t2_fdl_head = (self.t2_fdl_head + 1) % fdl_cap;
    }

    /// Processes a single stereo sample with zero heap allocations and zero drops.
    ///
    /// - `p`: `[SIZE, DECAY, PRE-DLY, MIX]`
    /// - `eq`: `[LOW CUT, HIGH CUT, WIDTH, IR GAIN]`
    /// - `impulse`: current `PreparedImpulse` (if `None`, passes dry signal through unchanged).
    #[inline]
    pub fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        p: [f32; 4],
        eq: [f32; 4],
        impulse: Option<&PreparedImpulse>,
    ) -> (f32, f32, f32) {
        let Some(ir) = impulse else {
            if self.last_ir_gen != 0 {
                self.last_ir_gen = 0;
                self.reset_convolution_state();
            }
            return (in_l, in_r, 0.0);
        };

        if ir.generation != self.last_ir_gen {
            self.last_ir_gen = ir.generation;
            self.xfade_hold_l = self.last_wet_l;
            self.xfade_hold_r = self.last_wet_r;
            self.xfade_samples_left = self.xfade_total_samples;
            self.reset_convolution_state();
        }

        let target_pd = (conv_predelay_ms(p[2]) * 0.001 * self.sample_rate)
            .clamp(0.0, (MAX_PREDELAY_SAMPLES - 2) as f32);
        // Smooth pre-delay with a sample-rate-invariant ~2.5 ms time constant.
        if (target_pd - self.predelay_smoothed).abs() < 0.01 {
            self.predelay_smoothed = target_pd;
        } else {
            self.predelay_smoothed +=
                (target_pd - self.predelay_smoothed) * self.predelay_smooth_coeff;
        }

        let idle_limit = (ir.length_samples as u32)
            .saturating_add(target_pd as u32)
            .saturating_add((T2_BLOCK * 2) as u32);
        let is_silent = track_idle(&mut self.idle_samples, in_l, in_r);
        if is_silent && self.idle_samples > idle_limit && self.xfade_samples_left == 0 {
            self.last_wet_l = 0.0;
            self.last_wet_r = 0.0;
            return (0.0, 0.0, 0.0);
        }

        // Pre-delay stereo ring buffer (0-sample bypass when pre-delay == 0).
        let (pd_l, pd_r) = if self.predelay_smoothed < 0.5 && target_pd < 0.5 {
            self.predelay_buf[0][self.predelay_write] = in_l;
            self.predelay_buf[1][self.predelay_write] = in_r;
            self.predelay_write = (self.predelay_write + 1) % MAX_PREDELAY_SAMPLES;
            (in_l, in_r)
        } else {
            self.predelay_buf[0][self.predelay_write] = in_l;
            self.predelay_buf[1][self.predelay_write] = in_r;
            let delay_i = self.predelay_smoothed.floor() as usize;
            let frac = self.predelay_smoothed - delay_i as f32;
            let r0 = (self.predelay_write + MAX_PREDELAY_SAMPLES - delay_i) % MAX_PREDELAY_SAMPLES;
            let r1 = (r0 + MAX_PREDELAY_SAMPLES - 1) % MAX_PREDELAY_SAMPLES;
            let out_l = self.predelay_buf[0][r0] * (1.0 - frac) + self.predelay_buf[0][r1] * frac;
            let out_r = self.predelay_buf[1][r0] * (1.0 - frac) + self.predelay_buf[1][r1] * frac;
            self.predelay_write = (self.predelay_write + 1) % MAX_PREDELAY_SAMPLES;
            (out_l, out_r)
        };

        // 1. Direct Head 64-tap FIR (exact 0-sample latency).
        self.head_in[0][self.head_pos] = pd_l;
        self.head_in[1][self.head_pos] = pd_r;
        let (mut wet_l, mut wet_r) = match ir.channels {
            ImpulseChannels::Mono => {
                let h = &ir.kernels[0].head;
                let mut sl = 0.0_f32;
                let mut sr = 0.0_f32;
                for (k, &hk) in h.iter().enumerate().take(HEAD_LEN) {
                    let idx = self.head_pos.wrapping_sub(k) & HEAD_MASK;
                    sl += hk * self.head_in[0][idx];
                    sr += hk * self.head_in[1][idx];
                }
                (sl, sr)
            }
            ImpulseChannels::Stereo => {
                let hl = &ir.kernels[0].head;
                let hr = &ir.kernels[1].head;
                let mut sl = 0.0_f32;
                let mut sr = 0.0_f32;
                for k in 0..HEAD_LEN {
                    let idx = self.head_pos.wrapping_sub(k) & HEAD_MASK;
                    sl += hl[k] * self.head_in[0][idx];
                    sr += hr[k] * self.head_in[1][idx];
                }
                (sl, sr)
            }
            ImpulseChannels::TrueStereo => {
                let h_ll = &ir.kernels[0].head;
                let h_lr = &ir.kernels[1].head;
                let h_rl = &ir.kernels[2].head;
                let h_rr = &ir.kernels[3].head;
                let mut sl = 0.0_f32;
                let mut sr = 0.0_f32;
                for k in 0..HEAD_LEN {
                    let idx = self.head_pos.wrapping_sub(k) & HEAD_MASK;
                    let xl = self.head_in[0][idx];
                    let xr = self.head_in[1][idx];
                    sl += h_ll[k] * xl + h_rl[k] * xr;
                    sr += h_lr[k] * xl + h_rr[k] * xr;
                }
                (sl, sr)
            }
        };
        self.head_pos = (self.head_pos + 1) & HEAD_MASK;

        // 2. Tier 1 (64..1024 samples).
        wet_l += self.t1_out[0][self.t1_pos];
        wet_r += self.t1_out[1][self.t1_pos];
        self.t1_in[0][self.t1_pos] = pd_l;
        self.t1_in[1][self.t1_pos] = pd_r;
        self.t1_pos += 1;
        if self.t1_pos == T1_BLOCK {
            self.t1_pos = 0;
            self.process_tier1_block(ir);
        }

        // 3. Tier 2 (1024..N samples).
        wet_l += self.t2_out[0][self.t2_pos];
        wet_r += self.t2_out[1][self.t2_pos];
        self.t2_in[0][self.t2_pos] = pd_l;
        self.t2_in[1][self.t2_pos] = pd_r;
        self.t2_pos += 1;
        if self.t2_pos == T2_BLOCK {
            self.t2_pos = 0;
            self.process_tier2_block(ir);
        }

        // Click-free swap crossfade from outgoing wet level.
        if self.xfade_samples_left > 0 {
            let t = 1.0 - (self.xfade_samples_left as f32 / self.xfade_total_samples as f32);
            let old_decay = 1.0 - t;
            wet_l = self.xfade_hold_l * old_decay + wet_l * t;
            wet_r = self.xfade_hold_r * old_decay + wet_r * t;
            self.xfade_samples_left -= 1;
        }
        self.last_wet_l = wet_l;
        self.last_wet_r = wet_r;

        // 4. Wet-path EQ (Low Cut / High Cut), Stereo Width, and IR Gain.
        self.update_filters(eq[0], eq[1]);
        if eq[0] > 0.005 {
            wet_l = self.hp[0].process(wet_l);
            wet_r = self.hp[1].process(wet_r);
        }
        if eq[1] < 0.995 {
            wet_l = self.lp[0].process(wet_l);
            wet_r = self.lp[1].process(wet_r);
        }

        let width = (eq[2].clamp(0.0, 1.0)) * 2.0; // 0..200%
        let mid = 0.5 * (wet_l + wet_r);
        let side = 0.5 * (wet_l - wet_r) * width;
        wet_l = mid + side;
        wet_r = mid - side;

        let ir_gain = 10.0_f32.powf(conv_ir_gain_db(eq[3]) * 0.05);
        wet_l = flush_denormal(wet_l * ir_gain);
        wet_r = flush_denormal(wet_r * ir_gain);

        let mix = p[3].clamp(0.0, 1.0);
        let out_l = flush_denormal(in_l * (1.0 - mix) + wet_l * mix);
        let out_r = flush_denormal(in_r * (1.0 - mix) + wet_r * mix);
        let activity = wet_l.abs().max(wet_r.abs()).clamp(0.0, 1.0);
        (out_l, out_r, activity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_stereo_ir(len: usize, sr: f32) -> RawImpulse {
        let mut l = vec![0.0_f32; len];
        let mut r = vec![0.0_f32; len];
        for i in 0..len {
            let env = (-(i as f32) / (len as f32 * 0.35)).exp();
            l[i] = env * ((i as f32 * 0.13).sin());
            r[i] = env * ((i as f32 * 0.19 + 0.7).cos());
        }
        l[0] = 0.8;
        r[0] = -0.6;
        // Distinct impulses spanning Head (10), Tier 1 (300), and Tier 2 (1500, 2600).
        if len > 2600 {
            l[10] = 0.5;
            l[300] = -0.4;
            l[1500] = 0.35;
            l[2600] = -0.25;
            r[10] = -0.3;
            r[300] = 0.45;
            r[1500] = -0.2;
            r[2600] = 0.3;
        }
        RawImpulse::from_channels("TestIR", sr, ImpulseChannels::Stereo, vec![l, r])
    }

    #[test]
    fn dirac_impulse_exact_zero_latency_across_all_tiers() {
        let sr = 48_000.0;
        let len = 3000;
        let raw = synthetic_stereo_ir(len, sr);
        let ir = PreparedImpulse::prepare(&raw, sr, 0.5, 1.0, false, false);
        assert_eq!(ir.length_samples, len);

        let mut conv = ConvolutionStereo::new(sr);
        // Disable crossfade on very first install by priming gen or checking from sample 0:
        // Set last_ir_gen so we verify exact convolution impulse response from sample 0.
        conv.last_ir_gen = ir.generation;

        // 100% wet, Low Cut bypassed (0.0), High Cut bypassed (1.0), Width 100% (0.5), IR Gain 0 dB (0.5).
        let p = [0.5, 1.0, 0.0, 1.0];
        let eq = [0.0, 1.0, 0.5, 0.5];

        let mut max_err = 0.0_f32;
        for n in 0..len {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let (yl, yr, _) = conv.process(x, x, p, eq, Some(&ir));
            max_err = max_err
                .max((yl - raw.data[0][n]).abs())
                .max((yr - raw.data[1][n]).abs());
        }
        assert!(
            max_err < 1e-4,
            "Dirac impulse response mismatch across Head/Tier1/Tier2: max_err={max_err}"
        );
    }

    #[test]
    fn dirac_true_stereo_matrix_exactness() {
        let sr = 48_000.0;
        let len = 1200;
        let mut ll = vec![0.0_f32; len];
        let mut lr = vec![0.0_f32; len];
        let mut rl = vec![0.0_f32; len];
        let mut rr = vec![0.0_f32; len];
        ll[0] = 0.7;
        ll[1100] = 0.3;
        lr[100] = 0.5;
        rl[200] = -0.4;
        rr[0] = 0.6;
        rr[1150] = -0.25;

        let raw = RawImpulse::from_channels(
            "TrueStereo",
            sr,
            ImpulseChannels::TrueStereo,
            vec![ll.clone(), lr.clone(), rl.clone(), rr.clone()],
        );
        let ir = PreparedImpulse::prepare(&raw, sr, 0.5, 1.0, false, false);
        let mut conv = ConvolutionStereo::new(sr);
        conv.last_ir_gen = ir.generation;

        let p = [0.5, 1.0, 0.0, 1.0];
        let eq = [0.0, 1.0, 0.5, 0.5];

        // Feed Dirac on Left only -> L out = ll, R out = lr.
        let mut max_err = 0.0_f32;
        for n in 0..len {
            let xl = if n == 0 { 1.0 } else { 0.0 };
            let (yl, yr, _) = conv.process(xl, 0.0, p, eq, Some(&ir));
            max_err = max_err.max((yl - ll[n]).abs()).max((yr - lr[n]).abs());
        }
        assert!(max_err < 1e-4, "True-stereo L-in mismatch: {max_err}");
    }

    #[test]
    fn none_impulse_passes_dry_unchanged() {
        let mut conv = ConvolutionStereo::new(48_000.0);
        let (l, r, act) = conv.process(
            0.42,
            -0.73,
            [0.5, 1.0, 0.0, 1.0],
            [0.24, 1.0, 0.5, 0.5],
            None,
        );
        assert!((l - 0.42).abs() < 1e-6);
        assert!((r + 0.73).abs() < 1e-6);
        assert_eq!(act, 0.0);
    }

    #[test]
    fn reverse_size_decay_and_norm_transforms() {
        let sr = 48_000.0;
        let mut data = vec![0.0_f32; 1000];
        data[0] = 1.0;
        let raw = RawImpulse::from_channels("Pulse", sr, ImpulseChannels::Mono, vec![data]);

        // Reverse moves impulse from sample 0 to sample 999.
        let ir_rev = PreparedImpulse::prepare(&raw, sr, 0.5, 1.0, true, false);
        assert!(ir_rev.kernels[0].head[0].abs() < 1e-6);
        assert!(ir_rev.waveform_env[CONV_WAVEFORM_BINS - 1] > 0.9);

        // Size 200% (norm = 0.75) doubles length; 50% (norm = 0.25) halves length.
        let ir_2x = PreparedImpulse::prepare(&raw, sr, 0.75, 1.0, false, false);
        assert_eq!(ir_2x.length_samples, 2000);
        let ir_half = PreparedImpulse::prepare(&raw, sr, 0.25, 1.0, false, false);
        assert_eq!(ir_half.length_samples, 500);

        // Decay attenuates tail energy.
        let raw_flat =
            RawImpulse::from_channels("Flat", sr, ImpulseChannels::Mono, vec![vec![0.1; 2000]]);
        let ir_full = PreparedImpulse::prepare(&raw_flat, sr, 0.5, 1.0, false, false);
        let ir_short = PreparedImpulse::prepare(&raw_flat, sr, 0.5, 0.2, false, false);
        assert!(ir_short.waveform_env[120] < ir_full.waveform_env[120] * 0.1);

        // Norm scales quiet IR up toward reference energy.
        let raw_quiet =
            RawImpulse::from_channels("Quiet", sr, ImpulseChannels::Mono, vec![vec![0.001; 64]]);
        let ir_norm = PreparedImpulse::prepare(&raw_quiet, sr, 0.5, 1.0, false, true);
        assert!(ir_norm.kernels[0].head[0] > 0.01);
    }

    #[test]
    fn zero_alloc_and_zero_drop_on_audio_thread_including_swaps() {
        let sr = 48_000.0;
        let raw1 = synthetic_stereo_ir(2500, sr);
        let raw2 = synthetic_stereo_ir(1800, sr);
        let ir1 = Arc::new(PreparedImpulse::prepare(&raw1, sr, 0.5, 1.0, false, true));
        let ir2 = Arc::new(PreparedImpulse::prepare(&raw2, sr, 0.6, 0.8, true, true));

        let bank = ConvolutionBank::new(2);
        let mut rt_slots: Vec<Option<Arc<PreparedImpulse>>> = vec![None; 2];
        let mut conv = ConvolutionStereo::new(sr);

        bank.set_slot_impulse(0, Some(ir1));

        let p = [0.5, 1.0, 0.1, 0.75];
        let eq = [0.24, 0.85, 0.6, 0.55];

        // First swap + processing strictly inside assert_no_alloc.
        assert_no_alloc::assert_no_alloc(|| {
            bank.poll_rt(&mut rt_slots);
            for i in 0..2048 {
                let x = if i % 256 == 0 { 0.5 } else { 0.0 };
                let (l, r, _) = conv.process(x, -x, p, eq, rt_slots[0].as_deref());
                assert!(l.is_finite() && r.is_finite());
            }
        });

        // Push second IR off-RT, then swap + process strictly inside assert_no_alloc (zero drop!).
        bank.set_slot_impulse(0, Some(ir2));
        assert_no_alloc::assert_no_alloc(|| {
            bank.poll_rt(&mut rt_slots);
            for i in 0..2048 {
                let x = if i == 0 { 0.8 } else { 0.0 };
                let (l, r, _) = conv.process(x, x, p, eq, rt_slots[0].as_deref());
                assert!(l.is_finite() && r.is_finite());
            }
        });

        // Drain retired garbage off-RT.
        bank.drain_garbage();
    }

    #[test]
    fn idle_sleep_returns_exact_zero_after_tail() {
        let sr = 48_000.0;
        let raw =
            RawImpulse::from_channels("Short", sr, ImpulseChannels::Mono, vec![vec![0.5; 128]]);
        let ir = PreparedImpulse::prepare(&raw, sr, 0.5, 1.0, false, false);
        let mut conv = ConvolutionStereo::new(sr);
        let p = [0.5, 1.0, 0.0, 1.0];
        let eq = [0.0, 1.0, 0.5, 0.5];

        let _ = conv.process(1.0, 1.0, p, eq, Some(&ir));
        for _ in 0..4000 {
            let (l, r, _) = conv.process(0.0, 0.0, p, eq, Some(&ir));
            assert!(l.is_finite() && r.is_finite());
        }
        let (l, r, act) = conv.process(0.0, 0.0, p, eq, Some(&ir));
        assert_eq!(l, 0.0);
        assert_eq!(r, 0.0);
        assert_eq!(act, 0.0);
    }
}
