//! Lock-free atomic UI telemetry rings and snapshots for scopes, meters, and modulation arcs.

use std::sync::atomic::{AtomicU32, Ordering};

use super::destinations::{
    FX_MOD_BUSES, FX_MOD_SLOTS_PER_BUS, ModDestination, ModMatrixSource, NUM_ACTIVE_SOURCES,
    NUM_MOD_DESTS,
};
use crate::modseq::{NUM_ENVS, NUM_MODSEQS};

pub const FX_SCOPE_LEN: usize = 256;
pub const FX_SCOPE_HZ: f32 = 50.0;

/// Sample-rate-compensated peak-hold accumulator feeding an [`FxScopeRing`] at [`FX_SCOPE_HZ`].
#[derive(Clone, Copy, Debug)]
pub struct FxScopeAccum {
    pre_peak: f32,
    post_peak: f32,
    activity: f32,
    band_deltas: [f32; 3],
    sample_count: usize,
    samples_per_col: usize,
}

impl Default for FxScopeAccum {
    fn default() -> Self {
        Self::new(44_100.0)
    }
}

impl FxScopeAccum {
    #[inline]
    pub fn calc_samples_per_col(sample_rate: f32) -> usize {
        (sample_rate.max(1_000.0) / FX_SCOPE_HZ).round().max(1.0) as usize
    }

    #[inline]
    pub fn new(sample_rate: f32) -> Self {
        Self {
            pre_peak: 0.0,
            post_peak: 0.0,
            activity: 0.0,
            band_deltas: [0.0; 3],
            sample_count: 0,
            samples_per_col: Self::calc_samples_per_col(sample_rate),
        }
    }

    #[inline]
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.samples_per_col = Self::calc_samples_per_col(sample_rate);
    }

    #[inline]
    pub fn reset(&mut self) {
        self.pre_peak = 0.0;
        self.post_peak = 0.0;
        self.activity = 0.0;
        self.band_deltas = [0.0; 3];
        self.sample_count = 0;
    }

    #[inline]
    pub fn samples_per_col(&self) -> usize {
        self.samples_per_col
    }

    #[inline]
    pub fn push_stereo(
        &mut self,
        in_l: f32,
        in_r: f32,
        out_l: f32,
        out_r: f32,
        activity: f32,
        ring: &FxScopeRing,
    ) {
        let pre_peak = in_l.abs().max(in_r.abs());
        let post_peak = out_l.abs().max(out_r.abs());
        self.push_peaks_with_bands(pre_peak, post_peak, activity, [0.0; 3], ring);
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn push_stereo_with_bands(
        &mut self,
        in_l: f32,
        in_r: f32,
        out_l: f32,
        out_r: f32,
        activity: f32,
        band_deltas: [f32; 3],
        ring: &FxScopeRing,
    ) {
        let pre_peak = in_l.abs().max(in_r.abs());
        let post_peak = out_l.abs().max(out_r.abs());
        self.push_peaks_with_bands(pre_peak, post_peak, activity, band_deltas, ring);
    }

    #[inline]
    pub fn push_peaks(&mut self, pre_peak: f32, post_peak: f32, activity: f32, ring: &FxScopeRing) {
        self.push_peaks_with_bands(pre_peak, post_peak, activity, [0.0; 3], ring);
    }

    #[inline]
    pub fn push_peaks_with_bands(
        &mut self,
        pre_peak: f32,
        post_peak: f32,
        activity: f32,
        band_deltas: [f32; 3],
        ring: &FxScopeRing,
    ) {
        self.pre_peak = self.pre_peak.max(pre_peak);
        self.post_peak = self.post_peak.max(post_peak);
        self.activity = self.activity.max(activity);
        for (dst, src) in self.band_deltas.iter_mut().zip(band_deltas.iter()) {
            if src.abs() >= dst.abs() {
                *dst = *src;
            }
        }
        self.sample_count += 1;
        if self.sample_count >= self.samples_per_col {
            ring.push_with_bands(
                self.pre_peak,
                self.post_peak,
                self.activity,
                self.band_deltas,
            );
            self.reset();
        }
    }
}

/// Lock-free atomic ring buffer storing downsampled pre/post peak waveforms & activity for an FX slot.
pub struct FxScopeRing {
    pre_peaks: [AtomicU32; FX_SCOPE_LEN],
    post_peaks: [AtomicU32; FX_SCOPE_LEN],
    write_idx: AtomicU32,
    activity_bits: AtomicU32,
    band_delta_bits: [AtomicU32; 3],
}

impl Default for FxScopeRing {
    fn default() -> Self {
        Self::new()
    }
}

impl FxScopeRing {
    pub fn new() -> Self {
        Self {
            pre_peaks: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            post_peaks: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            write_idx: AtomicU32::new(0),
            activity_bits: AtomicU32::new(0.0_f32.to_bits()),
            band_delta_bits: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
        }
    }

    #[inline]
    pub fn push(&self, pre_peak: f32, post_peak: f32, activity: f32) {
        self.push_with_bands(pre_peak, post_peak, activity, [0.0; 3]);
    }

    #[inline]
    pub fn push_with_bands(
        &self,
        pre_peak: f32,
        post_peak: f32,
        activity: f32,
        band_deltas: [f32; 3],
    ) {
        let idx = (self.write_idx.load(Ordering::Relaxed) as usize) % FX_SCOPE_LEN;
        self.pre_peaks[idx].store(pre_peak.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        self.post_peaks[idx].store(post_peak.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        self.write_idx
            .store(((idx + 1) % FX_SCOPE_LEN) as u32, Ordering::Relaxed);
        self.activity_bits
            .store(activity.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        for (slot, val) in self.band_delta_bits.iter().zip(band_deltas.iter()) {
            slot.store(val.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn clear(&self) {
        for v in &self.pre_peaks {
            v.store(0.0_f32.to_bits(), Ordering::Relaxed);
        }
        for v in &self.post_peaks {
            v.store(0.0_f32.to_bits(), Ordering::Relaxed);
        }
        self.activity_bits
            .store(0.0_f32.to_bits(), Ordering::Relaxed);
        for slot in &self.band_delta_bits {
            slot.store(0.0_f32.to_bits(), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn read_band_deltas(&self) -> [f32; 3] {
        std::array::from_fn(|i| f32::from_bits(self.band_delta_bits[i].load(Ordering::Relaxed)))
    }

    pub fn read_snapshot(
        &self,
        pre_out: &mut [f32; FX_SCOPE_LEN],
        post_out: &mut [f32; FX_SCOPE_LEN],
    ) -> f32 {
        let head = (self.write_idx.load(Ordering::Relaxed) as usize) % FX_SCOPE_LEN;
        for i in 0..FX_SCOPE_LEN {
            let idx = (head + i) % FX_SCOPE_LEN;
            pre_out[i] = f32::from_bits(self.pre_peaks[idx].load(Ordering::Relaxed));
            post_out[i] = f32::from_bits(self.post_peaks[idx].load(Ordering::Relaxed));
        }
        f32::from_bits(self.activity_bits.load(Ordering::Relaxed))
    }
}

/// Lock-free atomic telemetry published by the audio thread for 60 Hz UI mod-ring animations.
pub struct ModUiTelemetry {
    pub dest_offsets: Box<[AtomicU32]>,
    pub source_levels: [AtomicU32; NUM_ACTIVE_SOURCES],
    pub modseq_phases: [AtomicU32; NUM_MODSEQS],
    pub modseq_display_phases: [AtomicU32; NUM_MODSEQS],
    pub env_levels: [AtomicU32; NUM_ENVS],
    /// Post-modulation `[cutoff_hz, resonance, drive, aux, mix]` for `FILTER 1` and `FILTER 2`.
    pub filter_live: [[AtomicU32; 5]; 2],
    /// Lock-free FX scopes for `Bus A` (`0..30`), `Bus B` (`30..60`), and `Bus C` (`60..90`).
    pub color_telemetry: Box<[crate::ColorTelemetry]>,
    pub mbc_telemetry: Box<[std::sync::Arc<crate::MbCompTelemetry>]>,
    pub comp_telemetry: Box<[std::sync::Arc<crate::CurveBandTelemetry>]>,
    pub eq_telemetry: Box<[crate::EqTelemetry]>,
    pub fx_scopes: Box<[FxScopeRing]>,
    /// Lock-free Sub Bus clipper scope (`pre_driven`, `post_clipped`, `clip_activity`).
    pub sub_scope: FxScopeRing,
    /// Lock-free Master Output / Limiter scope (`pre_limit`, `post_out`, `limit_activity`).
    pub master_scope: FxScopeRing,
    pub master_peak_l: AtomicU32,
    pub master_peak_r: AtomicU32,
    pub master_rms_l: AtomicU32,
    pub master_rms_r: AtomicU32,
    pub master_clip_l: AtomicU32,
    pub master_clip_r: AtomicU32,
}

impl Default for ModUiTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl ModUiTelemetry {
    pub fn new() -> Self {
        Self {
            dest_offsets: (0..NUM_MOD_DESTS)
                .map(|_| AtomicU32::new(0.0_f32.to_bits()))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            source_levels: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            modseq_phases: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            modseq_display_phases: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            env_levels: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            filter_live: std::array::from_fn(|_| {
                [
                    AtomicU32::new(0.0_f32.to_bits()),
                    AtomicU32::new(0.0_f32.to_bits()),
                    AtomicU32::new(0.0_f32.to_bits()),
                    AtomicU32::new(0.0_f32.to_bits()),
                    AtomicU32::new(1.0_f32.to_bits()),
                ]
            }),
            color_telemetry: (0..FX_MOD_BUSES * FX_MOD_SLOTS_PER_BUS)
                .map(|_| crate::ColorTelemetry::default())
                .collect(),
            mbc_telemetry: (0..FX_MOD_BUSES * FX_MOD_SLOTS_PER_BUS)
                .map(|_| Default::default())
                .collect(),
            comp_telemetry: (0..FX_MOD_BUSES * FX_MOD_SLOTS_PER_BUS)
                .map(|_| Default::default())
                .collect(),
            eq_telemetry: (0..FX_MOD_BUSES * FX_MOD_SLOTS_PER_BUS)
                .map(|_| crate::EqTelemetry::default())
                .collect(),
            fx_scopes: (0..(FX_MOD_BUSES * FX_MOD_SLOTS_PER_BUS))
                .map(|_| FxScopeRing::new())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            sub_scope: FxScopeRing::new(),
            master_scope: FxScopeRing::new(),
            master_peak_l: AtomicU32::new(0.0_f32.to_bits()),
            master_peak_r: AtomicU32::new(0.0_f32.to_bits()),
            master_rms_l: AtomicU32::new(0.0_f32.to_bits()),
            master_rms_r: AtomicU32::new(0.0_f32.to_bits()),
            master_clip_l: AtomicU32::new(0),
            master_clip_r: AtomicU32::new(0),
        }
    }

    #[inline]
    pub fn store_master_meters(
        &self,
        peak_l: f32,
        peak_r: f32,
        rms_l: f32,
        rms_r: f32,
        clip_l: bool,
        clip_r: bool,
    ) {
        self.master_peak_l
            .store(peak_l.to_bits(), Ordering::Relaxed);
        self.master_peak_r
            .store(peak_r.to_bits(), Ordering::Relaxed);
        self.master_rms_l.store(rms_l.to_bits(), Ordering::Relaxed);
        self.master_rms_r.store(rms_r.to_bits(), Ordering::Relaxed);
        if clip_l {
            self.master_clip_l.store(1, Ordering::Relaxed);
        }
        if clip_r {
            self.master_clip_r.store(1, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn master_meters(&self) -> (f32, f32, f32, f32, bool, bool) {
        (
            f32::from_bits(self.master_peak_l.load(Ordering::Relaxed)),
            f32::from_bits(self.master_peak_r.load(Ordering::Relaxed)),
            f32::from_bits(self.master_rms_l.load(Ordering::Relaxed)),
            f32::from_bits(self.master_rms_r.load(Ordering::Relaxed)),
            self.master_clip_l.load(Ordering::Relaxed) != 0,
            self.master_clip_r.load(Ordering::Relaxed) != 0,
        )
    }

    #[inline]
    pub fn reset_master_clip(&self) {
        self.master_clip_l.store(0, Ordering::Relaxed);
        self.master_clip_r.store(0, Ordering::Relaxed);
    }

    #[inline]
    pub fn store_filter_live(
        &self,
        idx: usize,
        cutoff_hz: f32,
        resonance: f32,
        drive: f32,
        aux: f32,
        mix: f32,
    ) {
        if idx < 2 {
            self.filter_live[idx][0].store(cutoff_hz.to_bits(), Ordering::Relaxed);
            self.filter_live[idx][1].store(resonance.to_bits(), Ordering::Relaxed);
            self.filter_live[idx][2].store(drive.to_bits(), Ordering::Relaxed);
            self.filter_live[idx][3].store(aux.to_bits(), Ordering::Relaxed);
            self.filter_live[idx][4].store(mix.to_bits(), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn filter_live(&self, idx: usize) -> [f32; 5] {
        if idx < 2 {
            [
                f32::from_bits(self.filter_live[idx][0].load(Ordering::Relaxed)),
                f32::from_bits(self.filter_live[idx][1].load(Ordering::Relaxed)),
                f32::from_bits(self.filter_live[idx][2].load(Ordering::Relaxed)),
                f32::from_bits(self.filter_live[idx][3].load(Ordering::Relaxed)),
                f32::from_bits(self.filter_live[idx][4].load(Ordering::Relaxed)),
            ]
        } else {
            [0.0; 5]
        }
    }

    #[inline]
    pub fn store_voice_snapshot(
        &self,
        dest_offsets: &[f32; NUM_MOD_DESTS],
        source_levels: &[f32; NUM_ACTIVE_SOURCES],
        modseq_phases: &[f32; NUM_MODSEQS],
        modseq_display_phases: &[f32; NUM_MODSEQS],
        env_levels: &[f32; NUM_ENVS],
    ) {
        for (dst, &val) in self.dest_offsets.iter().zip(dest_offsets.iter()) {
            dst.store(val.to_bits(), Ordering::Relaxed);
        }
        for (dst, &val) in self.source_levels.iter().zip(source_levels.iter()) {
            dst.store(val.to_bits(), Ordering::Relaxed);
        }
        for (dst, &val) in self.modseq_phases.iter().zip(modseq_phases.iter()) {
            dst.store(val.to_bits(), Ordering::Relaxed);
        }
        for (dst, &val) in self
            .modseq_display_phases
            .iter()
            .zip(modseq_display_phases.iter())
        {
            dst.store(val.to_bits(), Ordering::Relaxed);
        }
        for (dst, &val) in self.env_levels.iter().zip(env_levels.iter()) {
            dst.store(val.to_bits(), Ordering::Relaxed);
        }
    }

    #[inline]
    fn fx_index(bus: usize, slot: usize) -> usize {
        bus.min(FX_MOD_BUSES - 1) * FX_MOD_SLOTS_PER_BUS + slot.min(FX_MOD_SLOTS_PER_BUS - 1)
    }

    #[inline]
    pub fn color_telemetry(&self, bus: usize, slot: usize) -> &crate::ColorTelemetry {
        &self.color_telemetry[Self::fx_index(bus, slot)]
    }
    #[inline]
    pub fn mbc_telemetry(
        &self,
        bus: usize,
        slot: usize,
    ) -> &std::sync::Arc<crate::MbCompTelemetry> {
        &self.mbc_telemetry[Self::fx_index(bus, slot)]
    }
    pub fn comp_telemetry(
        &self,
        bus: usize,
        slot: usize,
    ) -> &std::sync::Arc<crate::CurveBandTelemetry> {
        &self.comp_telemetry[Self::fx_index(bus, slot)]
    }
    pub fn eq_telemetry(&self, bus: usize, slot: usize) -> &crate::EqTelemetry {
        &self.eq_telemetry[Self::fx_index(bus, slot)]
    }
    #[inline]
    pub fn fx_scope(&self, bus: usize, slot: usize) -> &FxScopeRing {
        &self.fx_scopes[Self::fx_index(bus, slot)]
    }

    #[inline]
    pub fn dest_offset(&self, dest: ModDestination) -> f32 {
        f32::from_bits(self.dest_offsets[dest.index()].load(Ordering::Relaxed))
    }

    #[inline]
    pub fn source_level(&self, src: ModMatrixSource) -> f32 {
        if let Some(idx) = src.active_index() {
            f32::from_bits(self.source_levels[idx].load(Ordering::Relaxed))
        } else {
            0.0
        }
    }

    #[inline]
    pub fn modseq_phase(&self, idx: usize) -> f32 {
        if idx < NUM_MODSEQS {
            f32::from_bits(self.modseq_phases[idx].load(Ordering::Relaxed))
        } else {
            0.0
        }
    }

    #[inline]
    pub fn modseq_display_phase(&self, idx: usize) -> f32 {
        if idx < NUM_MODSEQS {
            f32::from_bits(self.modseq_display_phases[idx].load(Ordering::Relaxed))
        } else {
            0.0
        }
    }

    #[inline]
    pub fn env_level(&self, idx: usize) -> f32 {
        if idx < NUM_ENVS {
            f32::from_bits(self.env_levels[idx].load(Ordering::Relaxed))
        } else {
            0.0
        }
    }
}

#[test]
fn color_telemetry_clamps_bus_and_slot_independently() {
    let ui = ModUiTelemetry::new();
    assert!(std::ptr::eq(
        ui.color_telemetry(usize::MAX, 0),
        ui.color_telemetry(FX_MOD_BUSES - 1, 0)
    ));
    assert!(std::ptr::eq(
        ui.color_telemetry(0, usize::MAX),
        ui.color_telemetry(0, FX_MOD_SLOTS_PER_BUS - 1)
    ));
}
