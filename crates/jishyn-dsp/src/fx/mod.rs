//! Parallel 3-bus 30-slot serial Master FX Rack (`Bus A`, `Bus B`, `Bus C` + `Sub Bus`),
//! with lazy per-slot engine provisioning (`ActiveFxEngine`), explicit drag-and-drop ordering
//! (`FxRackOrder`), per-slot stacking (`STACK 1..=4`), and zero audio-thread heap allocations.

pub mod convolution;
pub mod diopser;
pub mod dynamics;
pub mod engine_pool;
pub mod freq_shifter;
pub mod talk_wah;
pub use talk_wah::*;
pub mod limiter;
pub mod modulation;
pub mod multiband_dist;
pub mod tube_resonator;
pub mod utility;

mod fx_filter;
mod types;

use std::f64::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use crate::adaa::TanhAdaa2;
use crate::filter::{FilterMode, FilterParams};
use crate::mod_matrix::{FxScopeAccum, ModDestination, ModUiTelemetry, NUM_MOD_DESTS};
use crate::oversample::{Biquad, BiquadCoeffs, Oversampler4x};
use crate::waveshaper::DistortionMode;

use self::modulation::DelayStereo;

pub use self::convolution::{
    CONV_DECAY_DEFAULT_NORM, CONV_HIGH_CUT_DEFAULT_NORM, CONV_IR_GAIN_DEFAULT_NORM,
    CONV_LOW_CUT_DEFAULT_NORM, CONV_MAX_IR_SAMPLES, CONV_MAX_IR_SECS, CONV_MIX_DEFAULT_NORM,
    CONV_PREDELAY_DEFAULT_NORM, CONV_SIZE_DEFAULT_NORM, CONV_WAVEFORM_BINS,
    CONV_WIDTH_DEFAULT_NORM, ConvolutionBank, ConvolutionStereo, ConvolutionUiInfo,
    ImpulseChannels, ImpulsePrepKey, PreparedImpulse, RawImpulse, conv_decay_pct,
    conv_decay_pct_to_norm, conv_ir_gain_db, conv_ir_gain_db_to_norm, conv_predelay_ms,
    conv_predelay_ms_to_norm, conv_size_ratio, conv_size_ratio_to_norm, conv_width_pct,
};
pub use self::diopser::{
    DIOPSER_STAGE_COUNTS, diopser_freq_hz, diopser_stage_count, evaluate_diopser_ripple,
};
pub use self::dynamics::{
    ott_comp_depth_pct, ott_gain_db, ott_lookahead_ms, ott_lookahead_samples, ott_time_scale,
    ott_time_scale_to_norm,
};
pub use self::engine_pool::{ActiveFxEngine, FxEngineSwapQueue, FxRackOrder, FxSwapCommand};
pub use self::freq_shifter::{
    FREQ_SHIFT_KEYTRACK_REF_HZ, FREQ_SHIFT_MAX_COARSE_HZ, FREQ_SHIFT_MAX_FINE_HZ,
    FreqShifterStereo, SsbShifterStereo, format_freq_shift_hz, freq_shift_coarse_hz,
    freq_shift_coarse_norm, freq_shift_fine_hz, freq_shift_fine_norm, freq_shift_keytrack_scale,
    parse_freq_shift_hz,
};
pub use self::limiter::{
    limiter_ceil_db, limiter_gain_db, limiter_lookahead_ms, limiter_lookahead_samples,
    limiter_release_ms,
};
pub use self::modulation::{
    CHORUS_SYNC_LABELS, DELAY_SYNC_LABELS, MAX_PHASER_STAGES, PHASER_POLE_COUNTS, chorus_delay_ms,
    chorus_delay_ms_to_norm, chorus_rate_hz, chorus_sync_index, evaluate_flanger_scope_response,
    flanger_delay_ms, flanger_feedback, flanger_phase_deg, flanger_rate_hz, fx_high_cut_hz,
    fx_low_cut_hz, phaser_feedback, phaser_freq_hz, phaser_phase_deg, phaser_pole_count,
    phaser_rate_hz, reverb_decay_secs, reverb_decay_secs_to_norm,
};
pub use self::multiband_dist::{
    MB_BAND_LEVEL_DEFAULT_NORM, MB_XOVER_HIGH_DEFAULT_NORM, MB_XOVER_LOW_DEFAULT_NORM,
    MbDistBandParams, mb_band_level_db, mb_band_magnitude_at_hz, mb_ordered_xover_hz,
    mb_out_gain_db, mb_xover_high_hz, mb_xover_high_norm, mb_xover_low_hz, mb_xover_low_norm,
};
pub use self::tube_resonator::{
    evaluate_tube_res_scope_response, format_tube_res_tune, tube_res_decay_ms,
    tube_res_flt_freq_hz, tube_res_flt_width_oct, tube_res_lfo_rate_hz, tube_res_tune_hz,
    tube_res_tune_midi,
};
pub use self::utility::{
    UTILITY_WIDTH_DEFAULT_NORM, format_utility_pan, utility_gain_db_from_norm, utility_pan_bipolar,
    utility_width_from_norm,
};

pub use self::fx_filter::*;
pub use self::types::*;

pub const NUM_FX_BUSES: usize = 3;
pub const NUM_FX_SLOTS: usize = 30;
pub const MAX_FX_STACK: usize = 4;

#[inline]
pub(crate) fn flush_denormal(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= 1e-24 {
        x
    } else {
        0.0
    }
}

#[inline]
pub(crate) fn track_idle(idle_samples: &mut u32, in_l: f32, in_r: f32) -> bool {
    if in_l.abs() < 1e-8 && in_r.abs() < 1e-8 {
        *idle_samples = idle_samples.saturating_add(1);
        true
    } else {
        *idle_samples = 0;
        false
    }
}

#[inline]
pub(crate) fn butterworth_lp_coeffs(sample_rate: f64, freq_hz: f64) -> BiquadCoeffs {
    BiquadCoeffs::low_pass(sample_rate, freq_hz, FRAC_1_SQRT_2)
}

#[inline]
pub(crate) fn butterworth_hp_coeffs(sample_rate: f64, freq_hz: f64) -> BiquadCoeffs {
    BiquadCoeffs::high_pass(sample_rate, freq_hz, FRAC_1_SQRT_2)
}

#[inline]
pub(crate) fn butterworth_allpass_coeffs(sample_rate: f64, freq_hz: f64) -> BiquadCoeffs {
    BiquadCoeffs::all_pass(sample_rate, freq_hz, FRAC_1_SQRT_2)
}

/// Lazy single 30-slot serial FX Bus (`Bus A`, `Bus B`, or `Bus C`).
struct FxBusState {
    sample_rate: f32,
    curves: Box<[[crate::BakedTransferLut; 5]]>,
    mbc: Box<[crate::MbCurveCompParams]>,
    eq: Box<[crate::EqSlotConfig; NUM_FX_SLOTS]>,
    bus_idx: usize,
    stages: Box<[[ActiveFxEngine; MAX_FX_STACK]]>,
    last_stack_count: [u8; NUM_FX_SLOTS],
    scope_accum: [FxScopeAccum; NUM_FX_SLOTS],
}

impl FxBusState {
    fn new(bus_idx: usize, sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        let stages = (0..NUM_FX_SLOTS)
            .map(|_| std::array::from_fn(|_| ActiveFxEngine::Off))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            bus_idx,
            sample_rate: sr,
            curves: vec![
                std::array::from_fn(|_| crate::TransferCurve::default().bake());
                NUM_FX_SLOTS
            ]
            .into(),
            mbc: vec![Default::default(); NUM_FX_SLOTS].into(),
            eq: Box::new([Default::default(); NUM_FX_SLOTS]),
            stages,
            last_stack_count: [0; NUM_FX_SLOTS],
            scope_accum: [FxScopeAccum::new(sr); NUM_FX_SLOTS],
        }
    }

    fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        for accum in &mut self.scope_accum {
            accum.set_sample_rate(sr);
        }
        for slot in self.stages.iter_mut() {
            for stage in slot.iter_mut() {
                stage.set_sample_rate(sr);
            }
        }
    }

    fn reset(&mut self) {
        for slot in self.stages.iter_mut() {
            for stage in slot.iter_mut() {
                stage.reset();
            }
        }
        for accum in &mut self.scope_accum {
            accum.reset();
        }
        self.last_stack_count = [0; NUM_FX_SLOTS];
    }

    /// Synchronously provisions all active engines for `bus` (call off the audio thread).
    fn prepare_for_bus(&mut self, bus: &FxBusParams, sample_rate: f32) {
        for (slot_idx, slot) in bus.slots.iter().enumerate() {
            let active_stages = if slot.fx_type == FxType::Off {
                0
            } else {
                (slot.stack as usize).clamp(1, MAX_FX_STACK)
            };
            for (stack_idx, stage) in self.stages[slot_idx].iter_mut().enumerate() {
                let target_ty = if stack_idx < active_stages {
                    slot.fx_type
                } else {
                    FxType::Off
                };
                if stage.fx_type() != target_ty {
                    *stage = ActiveFxEngine::new_for_type(target_ty, sample_rate);
                }
            }
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_slot(
        &mut self,
        slot_idx: usize,
        slot: &FxSlotParams,
        mut l: f32,
        mut r: f32,
        mod_offsets: &[f32; NUM_MOD_DESTS],
        tempo_bpm: f32,
        keytrack_hz: f32,
        swap_queue: &FxEngineSwapQueue,
        conv_impulse: Option<&PreparedImpulse>,
        telemetry: Option<&ModUiTelemetry>,
        midi: (u16, u16),
    ) -> (f32, f32) {
        let pre_peak = l.abs().max(r.abs());
        let mut slot_activity = 0.0_f32;
        let mut slot_band_deltas = [0.0_f32; 3];

        if slot.enabled && slot.fx_type != FxType::Off {
            let mut eff = [0.0_f32; 4];
            let mut eff_eq = [0.0_f32; 4];
            let mut eff_extra = [0.0_f32; 4];
            for p in 0..4 {
                eff[p] = if slot.fx_type.is_lookahead_param(p) {
                    slot.params[p]
                } else {
                    let offset = mod_offsets
                        [ModDestination::fx_bus_slot_param(self.bus_idx, slot_idx, p).index()];
                    (slot.params[p] + offset).clamp(0.0, 1.0)
                };
                let eq_mod = mod_offsets
                    [ModDestination::fx_bus_slot_param(self.bus_idx, slot_idx, 4 + p).index()];
                eff_eq[p] = (slot.eq_params[p] + eq_mod).clamp(0.0, 1.0);
                if slot.fx_type.is_lookahead_param(8 + p) {
                    eff_extra[p] = slot.extra_params[p];
                } else if matches!(
                    slot.fx_type,
                    FxType::Reverb
                        | FxType::Ott
                        | FxType::Color
                        | FxType::Comp
                        | FxType::MultibandComp
                ) {
                    let extra_mod = mod_offsets
                        [ModDestination::fx_bus_slot_param(self.bus_idx, slot_idx, 8 + p).index()];
                    eff_extra[p] = (slot.extra_params[p] + extra_mod).clamp(0.0, 1.0);
                }
            }

            let eff_bands = if slot.fx_type == FxType::MultibandDist {
                let mut bands = slot.mb_bands;
                for (b, band) in bands.iter_mut().enumerate() {
                    let base = 4 + b * 4;
                    band.drive = (band.drive
                        + mod_offsets[ModDestination::fx_bus_slot_param(
                            self.bus_idx,
                            slot_idx,
                            base,
                        )
                        .index()])
                    .clamp(0.0, 1.0);
                    band.bias = (band.bias
                        + mod_offsets[ModDestination::fx_bus_slot_param(
                            self.bus_idx,
                            slot_idx,
                            base + 1,
                        )
                        .index()])
                    .clamp(0.0, 1.0);
                    band.level = (band.level
                        + mod_offsets[ModDestination::fx_bus_slot_param(
                            self.bus_idx,
                            slot_idx,
                            base + 2,
                        )
                        .index()])
                    .clamp(0.0, 1.0);
                    band.mix = (band.mix
                        + mod_offsets[ModDestination::fx_bus_slot_param(
                            self.bus_idx,
                            slot_idx,
                            base + 3,
                        )
                        .index()])
                    .clamp(0.0, 1.0);
                }
                bands
            } else {
                slot.mb_bands
            };

            let stack_count = (slot.stack as usize).clamp(1, MAX_FX_STACK);
            let prev_stack = (self.last_stack_count[slot_idx] as usize).min(MAX_FX_STACK);
            if stack_count > prev_stack {
                for stage in &mut self.stages[slot_idx][prev_stack..stack_count] {
                    if stage.fx_type() == slot.fx_type {
                        stage.reset();
                    }
                }
            }
            self.last_stack_count[slot_idx] = stack_count as u8;
            let mut needs_provision = false;
            let stages = &mut self.stages[slot_idx][..stack_count];
            if slot.fx_type == FxType::TalkWah {
                if stages
                    .iter()
                    .all(|s| matches!(s, ActiveFxEngine::TalkWah(_)))
                {
                    let engines = stages.iter_mut().filter_map(|s| match s {
                        ActiveFxEngine::TalkWah(e) => Some(e.as_mut()),
                        _ => None,
                    });
                    (l, r, slot_activity) = TalkWahStereo::process_stacked(
                        engines,
                        l,
                        r,
                        eff,
                        eff_eq,
                        slot.talk_wah_bright,
                    );
                } else {
                    needs_provision = true;
                }
            } else {
                for (index, stage) in stages.iter_mut().enumerate() {
                    if stage.fx_type() == slot.fx_type {
                        let (nl, nr, act) = stage.process_sample(
                            slot,
                            l,
                            r,
                            eff,
                            eff_eq,
                            eff_extra,
                            &eff_bands,
                            tempo_bpm,
                            keytrack_hz,
                            conv_impulse,
                            mod_offsets[ModDestination::fx_bus_slot_param(
                                self.bus_idx,
                                slot_idx,
                                12,
                            )
                            .index()],
                            midi,
                            if slot.fx_type == FxType::Color && index + 1 == stack_count {
                                telemetry.map(|tel| tel.color_telemetry(self.bus_idx, slot_idx))
                            } else {
                                None
                            },
                            &self.curves[slot_idx],
                            &self.mbc[slot_idx],
                            telemetry
                                .filter(|_| {
                                    slot.fx_type == FxType::MultibandComp
                                        && index + 1 == stack_count
                                })
                                .map(|t| t.mbc_telemetry(self.bus_idx, slot_idx).as_ref()),
                            telemetry
                                .filter(|_| {
                                    slot.fx_type == FxType::Comp && index + 1 == stack_count
                                })
                                .map(|t| t.comp_telemetry(self.bus_idx, slot_idx).as_ref()),
                            &self.eq[slot_idx],
                            &mod_offsets[ModDestination::fx_bus_slot_param(
                                self.bus_idx,
                                slot_idx,
                                0,
                            )
                            .index()..],
                            telemetry
                                .filter(|_| {
                                    slot.fx_type == FxType::ParametricEq && index + 1 == stack_count
                                })
                                .map(|tel| tel.eq_telemetry(self.bus_idx, slot_idx)),
                        );
                        l = nl;
                        r = nr;
                        slot_activity = slot_activity.max(act);
                        if let Some(bd) = stage.ott_band_deltas() {
                            for (dst, src) in slot_band_deltas.iter_mut().zip(bd.iter()) {
                                if src.abs() >= dst.abs() {
                                    *dst = *src;
                                }
                            }
                        }
                    } else {
                        needs_provision = true;
                    }
                }
            }
            if needs_provision {
                swap_queue.mark_needs_provision(self.bus_idx, slot_idx);
            }
        } else {
            self.last_stack_count[slot_idx] = 0;
        }

        let post_peak = l.abs().max(r.abs());
        if let Some(tel) = telemetry {
            // The slot owns bypass and stack depth. Individual stages only see their own delay.
            if slot.fx_type == FxType::ParametricEq {
                tel.eq_telemetry(self.bus_idx, slot_idx)
                    .reported_latency
                    .store(
                        slot.latency_samples(self.sample_rate),
                        std::sync::atomic::Ordering::Relaxed,
                    );
            }
            self.scope_accum[slot_idx].push_peaks_with_bands(
                pre_peak,
                post_peak,
                slot_activity,
                slot_band_deltas,
                tel.fx_scope(self.bus_idx, slot_idx),
            );
        }

        (l, r)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        bus: &FxBusParams,
        order: &FxRackOrder,
        mod_offsets: &[f32; NUM_MOD_DESTS],
        tempo_bpm: f32,
        keytrack_hz: f32,
        swap_queue: &FxEngineSwapQueue,
        bus_impulses: &[Option<Arc<PreparedImpulse>>],
        telemetry: Option<&ModUiTelemetry>,
        midi: (u16, u16),
    ) -> (f32, f32) {
        if bus.muted {
            return (0.0, 0.0);
        }

        let mut l = in_l;
        let mut r = in_r;

        if bus.enabled {
            if order.explicit {
                for &slot_u8 in order.active_slots(self.bus_idx) {
                    let slot_idx = slot_u8 as usize;
                    if slot_idx < NUM_FX_SLOTS {
                        let slot = &bus.slots[slot_idx];
                        if slot.fx_type != FxType::Off {
                            (l, r) = self.process_slot(
                                slot_idx,
                                slot,
                                l,
                                r,
                                mod_offsets,
                                tempo_bpm,
                                keytrack_hz,
                                swap_queue,
                                bus_impulses.get(slot_idx).and_then(|o| o.as_deref()),
                                telemetry,
                                midi,
                            );
                        }
                    }
                }
            } else {
                for (slot_idx, slot) in bus.slots.iter().enumerate() {
                    if slot.fx_type != FxType::Off {
                        (l, r) = self.process_slot(
                            slot_idx,
                            slot,
                            l,
                            r,
                            mod_offsets,
                            tempo_bpm,
                            keytrack_hz,
                            swap_queue,
                            bus_impulses.get(slot_idx).and_then(|o| o.as_deref()),
                            telemetry,
                            midi,
                        );
                    }
                }
            }
        }

        let (lvl_dest, pan_dest) = match self.bus_idx {
            0 => (ModDestination::BusALevel, ModDestination::BusAPan),
            1 => (ModDestination::BusBLevel, ModDestination::BusBPan),
            _ => (ModDestination::BusCLevel, ModDestination::BusCPan),
        };
        let eff_level = (bus.level + mod_offsets[lvl_dest.index()] * 2.0).clamp(0.0, 2.0);
        let eff_pan = (bus.pan + mod_offsets[pan_dest.index()] * 2.0).clamp(-1.0, 1.0);
        let gain_l = eff_level * (1.0 - eff_pan.max(0.0));
        let gain_r = eff_level * (1.0 + eff_pan.min(0.0));

        (flush_denormal(l * gain_l), flush_denormal(r * gain_r))
    }
}

/// Dedicated Sub / Direct Bus processor (`24 dB/oct LP` -> `4x ADAA2 Clipper` -> `Level`).
struct SubBusProcessor {
    lp1: [Biquad; 2],
    lp2: [Biquad; 2],
    oversamplers: [Oversampler4x; 2],
    adaa: [TanhAdaa2; 2],
    sample_rate: f32,
    last_cutoff_hz: f32,
    last_sr: f32,
    idle_samples: u32,
    scope_accum: FxScopeAccum,
}

impl SubBusProcessor {
    fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        Self {
            lp1: [Biquad::default(); 2],
            lp2: [Biquad::default(); 2],
            oversamplers: [Oversampler4x::new(); 2],
            adaa: [TanhAdaa2::default(); 2],
            sample_rate: sr,
            last_cutoff_hz: -1.0,
            last_sr: 0.0,
            idle_samples: 1024,
            scope_accum: FxScopeAccum::new(sr),
        }
    }

    fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.last_sr = 0.0;
        self.scope_accum.set_sample_rate(sr);
    }

    fn reset(&mut self) {
        for ch in 0..2 {
            self.lp1[ch].reset();
            self.lp2[ch].reset();
            self.oversamplers[ch].reset();
            self.adaa[ch].reset();
        }
        self.last_cutoff_hz = -1.0;
        self.idle_samples = 1024;
        self.scope_accum.reset();
    }

    #[inline]
    fn push_scope(&mut self, telemetry: Option<&ModUiTelemetry>, pre: f32, post: f32, act: f32) {
        if let Some(tel) = telemetry {
            self.scope_accum.push_peaks(pre, post, act, &tel.sub_scope);
        }
    }

    #[inline]
    fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        sub: &SubBusParams,
        mod_offsets: &[f32; NUM_MOD_DESTS],
        telemetry: Option<&ModUiTelemetry>,
    ) -> (f32, f32) {
        let level =
            (sub.level + mod_offsets[ModDestination::SubLevel.index()] * 2.0).clamp(0.0, 2.0);
        if !sub.enabled {
            // Sub FX bypassed: pass raw direct signal straight through scaled by SUB LEVEL.
            let out_l = flush_denormal(in_l * level);
            let out_r = flush_denormal(in_r * level);
            let raw_peak = in_l.abs().max(in_r.abs());
            let out_peak = out_l.abs().max(out_r.abs());
            self.push_scope(telemetry, raw_peak, out_peak, 0.0);
            return (out_l, out_r);
        }
        if track_idle(&mut self.idle_samples, in_l, in_r) && self.idle_samples > 256 {
            if self.idle_samples == 257
                && let Some(tel) = telemetry
            {
                tel.sub_scope.clear();
                self.scope_accum.reset();
            }
            return (0.0, 0.0);
        }

        let cutoff_norm = (sub_cutoff_hz_to_norm(sub.lp_cutoff_hz)
            + mod_offsets[ModDestination::SubCutoff.index()])
        .clamp(0.0, 1.0);
        let lp_off = cutoff_norm >= 0.995;
        let cutoff_hz = sub_cutoff_norm_to_hz(cutoff_norm);
        let drive_db = (sub.clip_drive_db + mod_offsets[ModDestination::SubDrive.index()] * 24.0)
            .clamp(0.0, 24.0);

        if lp_off {
            self.last_cutoff_hz = -1.0;
        } else if (cutoff_hz - self.last_cutoff_hz).abs() > 0.25
            || (self.sample_rate - self.last_sr).abs() > 0.5
        {
            if self.last_cutoff_hz < 0.0 {
                for ch in 0..2 {
                    self.lp1[ch].reset();
                    self.lp2[ch].reset();
                }
            }
            let coeffs = butterworth_lp_coeffs(self.sample_rate as f64, cutoff_hz as f64);
            for ch in 0..2 {
                self.lp1[ch].set_coeffs(coeffs);
                self.lp2[ch].set_coeffs(coeffs);
            }
            self.last_cutoff_hz = cutoff_hz;
            self.last_sr = self.sample_rate;
        }

        let drive_lin = 10.0_f32.powf(drive_db * 0.05);
        let soft_knee = 0.25 + 0.75 * (drive_db / 24.0).clamp(0.0, 1.0);
        let mut out = [0.0_f32; 2];
        let mut pre_peak = 0.0_f32;
        let mut post_peak = 0.0_f32;

        for (ch, &x) in [in_l, in_r].iter().enumerate() {
            let filt = if lp_off {
                x
            } else {
                self.lp2[ch].process(self.lp1[ch].process(x))
            };
            let driven = filt * drive_lin;
            pre_peak = pre_peak.max(driven.abs());
            let adaa = &mut self.adaa[ch];
            let clipped = self.oversamplers[ch].process_sample(driven, |s| {
                let hard = s.clamp(-1.0, 1.0);
                let soft = adaa.process(s as f64) as f32;
                hard + (soft - hard) * soft_knee
            });
            post_peak = post_peak.max(clipped.abs());
            out[ch] = flush_denormal(clipped * level);
        }

        let clip_act = ((pre_peak - post_peak).max(0.0) / pre_peak.max(0.05)).clamp(0.0, 1.0);
        self.push_scope(telemetry, pre_peak, post_peak, clip_act);

        (out[0], out[1])
    }
}

/// Ring capacity shared by rack buses and parallel direct outputs.
pub const MAX_BUS_ALIGN_SAMPLES: usize = 32768;

struct BusDelayLine {
    history: [(f32, f32); MAX_BUS_ALIGN_SAMPLES],
    write: usize,
}

impl BusDelayLine {
    fn new() -> Box<Self> {
        Box::new(Self {
            history: [(0.0, 0.0); MAX_BUS_ALIGN_SAMPLES],
            write: 0,
        })
    }

    fn reset(&mut self) {
        self.history.fill((0.0, 0.0));
        self.write = 0;
    }

    #[inline]
    fn process(&mut self, input: (f32, f32), delay: u32) -> (f32, f32) {
        let delay = (delay as usize).min(MAX_BUS_ALIGN_SAMPLES - 1);
        self.history[self.write] = input;
        let read = (self.write + MAX_BUS_ALIGN_SAMPLES - delay) % MAX_BUS_ALIGN_SAMPLES;
        self.write = (self.write + 1) % MAX_BUS_ALIGN_SAMPLES;
        self.history[read]
    }
}

/// Complete parallel 3-bus 30-slot lazy FX Rack + dedicated Sub Bus.
pub struct FxRackState {
    midi: crate::ColorMidiTracker,
    buses: Box<[FxBusState]>,
    align_b_in: Box<BusDelayLine>,
    align_sub_in: Box<BusDelayLine>,
    align_a_out: Box<BusDelayLine>,
    align_b_out: Box<BusDelayLine>,
    align_c_out: Box<BusDelayLine>,
    sub_bus: SubBusProcessor,
    swap_queue: Arc<FxEngineSwapQueue>,
    conv_bank: Arc<ConvolutionBank>,
    rt_impulses: Box<[Option<Arc<PreparedImpulse>>]>,
    sample_rate: f32,
}

impl FxRackState {
    pub fn latency_samples(&self, rack: &FxRackParams) -> u32 {
        rack.total_latency_samples(self.sample_rate)
    }

    /// Copy only active, pre-baked tables. No shared ownership changes on the render thread.
    pub fn load_curve_bank(
        &mut self,
        bank: &crate::FxCurveBank,
        buses: [&mut FxBusParams; NUM_FX_BUSES],
    ) {
        for (bus, params) in buses.into_iter().enumerate() {
            for (slot, p) in params.slots.iter_mut().enumerate() {
                if p.fx_type == FxType::Comp {
                    self.buses[bus].curves[slot][0].clone_from(bank.table(bus, slot));
                } else if p.fx_type == FxType::MultibandComp {
                    let settings = bank.bands(bus, slot);
                    let config = &mut self.buses[bus].mbc[slot];
                    config.count = p.mbc_band_count;
                    config.bands = std::array::from_fn(|i| settings[i].params());
                    config.master = settings[4].params();
                    p.mbc_latency = config.latency_samples(self.sample_rate);
                    for (i, lut) in self.buses[bus].curves[slot].iter_mut().enumerate() {
                        lut.clone_from(bank.band_table(bus, slot, i));
                    }
                }
            }
        }
    }

    /// Snapshot only active EQs once per block. The latency path sees the same phase as the engine.
    pub fn load_eq_bank(
        &mut self,
        bank: &crate::FxEqBank,
        buses: [&mut FxBusParams; NUM_FX_BUSES],
    ) {
        for (bus, params) in buses.into_iter().enumerate() {
            for (slot, p) in params.slots.iter_mut().enumerate() {
                if p.fx_type == FxType::ParametricEq {
                    let config = bank.slot(bus, slot);
                    self.buses[bus].eq[slot] = *config;
                    p.eq_phase = config.phase_mode;
                }
            }
        }
    }
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        let total_slots = NUM_FX_BUSES * NUM_FX_SLOTS;
        Self {
            midi: Default::default(),
            buses: (0..NUM_FX_BUSES)
                .map(|idx| FxBusState::new(idx, sr))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            align_b_in: BusDelayLine::new(),
            align_sub_in: BusDelayLine::new(),
            align_a_out: BusDelayLine::new(),
            align_b_out: BusDelayLine::new(),
            align_c_out: BusDelayLine::new(),
            sub_bus: SubBusProcessor::new(sr),
            swap_queue: Arc::new(FxEngineSwapQueue::new(sr)),
            conv_bank: Arc::new(ConvolutionBank::new(total_slots)),
            rt_impulses: (0..total_slots)
                .map(|_| None)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            sample_rate: sr,
        }
    }

    pub fn swap_queue(&self) -> Arc<FxEngineSwapQueue> {
        Arc::clone(&self.swap_queue)
    }

    pub fn convolution_bank(&self) -> Arc<ConvolutionBank> {
        Arc::clone(&self.conv_bank)
    }

    #[inline]
    pub fn convolution_bank_ref(&self) -> &ConvolutionBank {
        &self.conv_bank
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1_000.0);
        self.sample_rate = sr;
        self.swap_queue.set_sample_rate(sr);
        self.buses[0].set_sample_rate(sr);
        self.buses[1].set_sample_rate(sr);
        self.buses[2].set_sample_rate(sr);
        self.sub_bus.set_sample_rate(sr);
    }

    pub fn note_on(&mut self, note: u8) {
        self.midi.note_on(note)
    }
    pub fn note_off(&mut self, note: u8) {
        self.midi.note_off(note)
    }
    pub fn clear_midi(&mut self) {
        self.midi.clear_midi()
    }
    pub fn reset(&mut self) {
        self.clear_midi();
        self.buses[0].reset();
        self.buses[1].reset();
        self.buses[2].reset();
        self.align_b_in.reset();
        self.align_sub_in.reset();
        self.align_a_out.reset();
        self.align_b_out.reset();
        self.align_c_out.reset();
        self.sub_bus.reset();
    }

    /// Synchronously provisions all active FX engines for the given buses (call off-RT).
    pub fn prepare_for_buses(&mut self, buses: &[&FxBusParams; NUM_FX_BUSES]) {
        self.drain_swap_commands(None);
        self.swap_queue.drain_garbage();
        let sr = self.sample_rate;
        for b in 0..NUM_FX_BUSES {
            self.buses[b].prepare_for_bus(buses[b], sr);
        }
        let _ = self.swap_queue.take_provision_masks();
    }

    /// Synchronously provisions all active FX engines for `rack` (call off-RT).
    pub fn prepare_for_params(&mut self, rack: &FxRackParams) {
        self.prepare_for_buses(&[&rack.buses[0], &rack.buses[1], &rack.buses[2]]);
    }

    #[inline]
    fn drain_swap_commands(&mut self, telemetry: Option<&ModUiTelemetry>) {
        if !self.swap_queue.is_rt_drain_allowed() {
            return;
        }
        while self.swap_queue.can_retire() {
            let Some(cmd) = self.swap_queue.try_pop_cmd() else {
                break;
            };
            let b = cmd.bus as usize;
            let s = cmd.slot as usize;
            let k = cmd.stack_idx as usize;
            if b < NUM_FX_BUSES && s < NUM_FX_SLOTS && k < MAX_FX_STACK {
                let prev_ty = self.buses[b].stages[s][k].fx_type();
                let new_ty = cmd.engine.fx_type();
                if prev_ty == new_ty && new_ty != FxType::Off {
                    // Preserve active stage state (envelopes, delay lines) when growing `STK`.
                    self.swap_queue.retire_engine(cmd.engine);
                } else {
                    let old = std::mem::replace(&mut self.buses[b].stages[s][k], cmd.engine);
                    self.swap_queue.retire_engine(old);
                    if k == 0
                        && prev_ty != new_ty
                        && let Some(tel) = telemetry
                    {
                        tel.fx_scope(b, s).clear();
                        if prev_ty == FxType::MultibandComp {
                            tel.mbc_telemetry(b, s).clear();
                        }
                        if prev_ty == FxType::Comp {
                            tel.comp_telemetry(b, s).clear();
                        }
                        if prev_ty == FxType::ParametricEq {
                            tel.eq_telemetry(b, s).clear();
                        }
                        if prev_ty == FxType::Color {
                            tel.color_telemetry(b, s).clear();
                        }
                    }
                }
            } else {
                self.swap_queue.retire_engine(cmd.engine);
            }
        }
    }

    #[inline]
    pub fn format_distortion_submode(p0: f32) -> &'static str {
        DistortionMode::from_index(crate::waveshaper::legacy_distortion_submode_index(p0)).name()
    }

    #[inline]
    pub fn format_delay_sync(p0: f32) -> &'static str {
        DELAY_SYNC_LABELS[DelayStereo::sync_index(p0)]
    }

    #[inline]
    pub fn filter_params_from_fx(
        mode: FilterMode,
        slope: FxFilterSlope,
        p: [f32; 4],
        freq2_norm: f32,
    ) -> FilterParams {
        FxFilterStereo::filter_params(mode, slope, p, freq2_norm)
    }

    /// Zero-copy stereo sample processing accepting borrowed bus parameter slices directly.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_buses_refs_sample(
        &mut self,
        bus_a_in: (f32, f32),
        bus_b_in: (f32, f32),
        sub_in: (f32, f32),
        buses: &[&FxBusParams; NUM_FX_BUSES],
        sub: &SubBusParams,
        topology: FxBusTopology,
        order: &FxRackOrder,
        mod_offsets: &[f32; NUM_MOD_DESTS],
        tempo_bpm: f32,
        keytrack_hz: f32,
        telemetry: Option<&ModUiTelemetry>,
    ) -> (f32, f32) {
        self.drain_swap_commands(telemetry);
        self.conv_bank.poll_rt(&mut self.rt_impulses);

        let (sub_l, sub_r) =
            self.sub_bus
                .process_sample(sub_in.0, sub_in.1, sub, mod_offsets, telemetry);

        let (al, ar) = self.buses[0].process_sample(
            bus_a_in.0,
            bus_a_in.1,
            buses[0],
            order,
            mod_offsets,
            tempo_bpm,
            keytrack_hz,
            &self.swap_queue,
            &self.rt_impulses[0..NUM_FX_SLOTS],
            telemetry,
            self.midi.masks(),
        );

        let mut master_l = 0.0_f32;
        let mut master_r = 0.0_f32;
        let delays = RackLatency::for_order(*buses, topology, order, self.sample_rate);
        let (mut b_in_l, mut b_in_r) = self.align_b_in.process(bus_b_in, delays.b_in);
        let (mut c_in_l, mut c_in_r) = self.align_sub_in.process((sub_l, sub_r), delays.sub_in);
        let (al, ar) = self.align_a_out.process((al, ar), delays.a_out);

        match topology.bus_a_target() {
            0 => {
                master_l += al;
                master_r += ar;
            }
            1 => {
                b_in_l += al;
                b_in_r += ar;
            }
            _ => {
                c_in_l += al;
                c_in_r += ar;
            }
        }

        let (bl, br) = self.buses[1].process_sample(
            b_in_l,
            b_in_r,
            buses[1],
            order,
            mod_offsets,
            tempo_bpm,
            keytrack_hz,
            &self.swap_queue,
            &self.rt_impulses[NUM_FX_SLOTS..(NUM_FX_SLOTS * 2)],
            telemetry,
            self.midi.masks(),
        );
        let (bl, br) = self.align_b_out.process((bl, br), delays.b_out);
        match topology.bus_b_target() {
            0 => {
                master_l += bl;
                master_r += br;
            }
            _ => {
                c_in_l += bl;
                c_in_r += br;
            }
        }

        let (cl, cr) = self.buses[2].process_sample(
            c_in_l,
            c_in_r,
            buses[2],
            order,
            mod_offsets,
            tempo_bpm,
            keytrack_hz,
            &self.swap_queue,
            &self.rt_impulses[(NUM_FX_SLOTS * 2)..(NUM_FX_SLOTS * 3)],
            telemetry,
            self.midi.masks(),
        );

        let (cl, cr) = self.align_c_out.process((cl, cr), delays.c_out);
        (flush_denormal(master_l + cl), flush_denormal(master_r + cr))
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_buses_sample(
        &mut self,
        bus_a_in: (f32, f32),
        bus_b_in: (f32, f32),
        sub_in: (f32, f32),
        rack: &FxRackParams,
        mod_offsets: &[f32; NUM_MOD_DESTS],
        tempo_bpm: f32,
        telemetry: Option<&ModUiTelemetry>,
    ) -> (f32, f32) {
        self.process_buses_refs_sample(
            bus_a_in,
            bus_b_in,
            sub_in,
            &[&rack.buses[0], &rack.buses[1], &rack.buses[2]],
            &rack.sub,
            rack.topology,
            &rack.order,
            mod_offsets,
            tempo_bpm,
            FREQ_SHIFT_KEYTRACK_REF_HZ,
            telemetry,
        )
    }
}

#[test]
fn fx_rack_parallel_bus_and_sub_alignment_prevents_comb_filtering() {
    use FxBusTopology::*;
    let mut rack = FxRackParams::default();
    rack.sub.enabled = false;
    rack.sub.level = 1.0;
    let slot = &mut rack.buses[0].slots[0];
    slot.enabled = true;
    slot.fx_type = FxType::Ott;
    slot.params = [0.0, 0.5, 0.5, 0.5];
    let mut state = FxRackState::new(48_000.0);
    state.prepare_for_params(&rack);
    for topology in [Parallel, Serial, SerialAll, ABToC, AToC, BToC] {
        rack.topology = topology;
        // The crossover has its own phase response. Compare the entire sum
        // with the zero-lookahead render shifted by exactly 240 samples.
        let mut reference = [0.0; 512];
        for delay in [0, 240] {
            state.reset();
            rack.buses[0].slots[0].extra_params[1] = delay as f32 / 240.0;
            for i in 0..reference.len() + delay {
                let x = if i == 0 { (0.25, -0.25) } else { (0.0, 0.0) };
                let (l, r) =
                    state.process_buses_sample(x, x, x, &rack, &[0.0; NUM_MOD_DESTS], 120.0, None);
                if delay == 0 {
                    reference[i] = l;
                } else {
                    let expected = if i < delay { 0.0 } else { reference[i - delay] };
                    assert_eq!((l, r), (expected, -expected), "{topology:?} sample {i}");
                }
            }
        }
        assert!(reference[0] > 0.5);
    }
}

#[test]
fn limiter_lookahead_ignores_matrix_offsets_but_tracks_automation() {
    let mut rack = FxRackParams::default();
    assert!(rack.order.insert_at(0, 0, 0));
    let slot = &mut rack.buses[0].slots[0];
    slot.enabled = true;
    slot.fx_type = FxType::Limiter;
    slot.stack = 1;
    slot.params = [0.0, 1.0, 0.0, 0.0];
    let mut state = FxRackState::new(48_000.0);
    state.prepare_for_params(&rack);
    let mut offsets = [0.0; NUM_MOD_DESTS];
    let look = ModDestination::fx_bus_slot_param(0, 0, 2).index();
    let mut render = |rack: &FxRackParams, amount: f32| {
        state.reset();
        offsets[look] = amount;
        std::array::from_fn::<_, 256, _>(|i| {
            let x = if i == 0 { 0.25 } else { 0.0 };
            state
                .process_buses_sample((x, x), (0.0, 0.0), (0.0, 0.0), rack, &offsets, 120.0, None)
                .0
        })
    };
    let direct = render(&rack, 0.0);
    assert!(direct.iter().any(|v| v.abs() > 0.01));
    assert_eq!(render(&rack, 1.0), direct);
    rack.buses[0].slots[0].params[2] = 1.0;
    let delayed = render(&rack, -1.0);
    let latency = rack.total_latency_samples(48_000.0) as usize;
    assert_eq!(latency, 144);
    assert!(delayed[..latency].iter().all(|&v| v == 0.0));
    assert_eq!(&delayed[latency..], &direct[..256 - latency]);
}

#[test]
fn multiband_stacked_latency_and_meters_follow_active_bands() {
    let mut rack = FxRackParams::default();
    assert!(rack.order.insert_at(0, 0, 0));
    let ty = FxType::MultibandComp;
    rack.buses[0].slots[0] = FxSlotParams {
        fx_type: ty,
        enabled: true,
        stack: 2,
        params: FxSlotParams::default_params_for_type(ty),
        eq_params: FxSlotParams::default_eq_params_for_type(ty),
        extra_params: FxSlotParams::default_extra_params_for_type(ty),
        ..Default::default()
    };
    let mut state = FxRackState::new(48000.);
    let mut bank = crate::FxCurveBank::default();
    let mut bands = [crate::MbBandSettings::default(); 5];
    bands[0].values[8] = 0.5;
    bands[1].values[8] = 1.;
    bands[1].mode = crate::CurveDynamicsMode::Shape;
    bands[3].values[8] = 1.;
    bands[4].values[8] = 0.25;
    bands[4].curve = crate::TransferCurvePreset::Brickwall.to_curve(Default::default());
    bank.set_bands(0, 0, bands);
    state.load_curve_bank(&bank, rack.buses.each_mut());
    assert_eq!(state.latency_samples(&rack), 720);
    rack.buses[0].slots[0].mbc_band_count = crate::MbBandCount::Four;
    state.load_curve_bank(&bank, rack.buses.each_mut());
    assert_eq!(state.latency_samples(&rack), 1200);
    rack.buses[0].slots[0].stack = 1;
    state.prepare_for_params(&rack);
    let tel = ModUiTelemetry::default();
    for i in 0..8192 {
        let x = (i as f32 * 0.1).sin();
        state.process_buses_sample(
            (x, x),
            (0., 0.),
            (0., 0.),
            &rack,
            &[0.; NUM_MOD_DESTS],
            120.,
            Some(&tel),
        );
    }
    let meters = tel.mbc_telemetry(0, 0);
    assert!(meters.bands[4].levels_db()[3] > 1.);
    assert!(
        meters
            .spectrum
            .post_bins
            .iter()
            .any(|bin| f32::from_bits(bin.load(std::sync::atomic::Ordering::Relaxed)) > -90.)
    );
}

#[test]
fn comp_lookahead_and_curve_follow_slot_state() {
    let mut rack = FxRackParams::default();
    assert!(rack.order.insert_at(0, 0, 0));
    let ty = FxType::Comp;
    rack.buses[0].slots[0] = FxSlotParams {
        enabled: true,
        fx_type: ty,
        stack: 1,
        params: FxSlotParams::default_params_for_type(ty),
        eq_params: FxSlotParams::default_eq_params_for_type(ty),
        extra_params: [0.5, 0., 1., 0.],
        ..Default::default()
    };
    let mut bank = crate::FxCurveBank::default();
    bank.set(
        0,
        0,
        crate::TransferCurvePreset::Brickwall.to_curve(Default::default()),
    );
    let mut state = FxRackState::new(48000.);
    state.prepare_for_params(&rack);
    state.load_curve_bank(&bank, rack.buses.each_mut());
    let mut offsets = [0.; NUM_MOD_DESTS];
    offsets[ModDestination::fx_bus_slot_param(0, 0, 8).index()] = 0.5;
    let tel = ModUiTelemetry::default();
    assert_eq!(rack.total_latency_samples(48000.), 240);
    for i in 0..4800 {
        let (l, _) = state.process_buses_sample(
            (1., 1.),
            (0., 0.),
            (0., 0.),
            &rack,
            &offsets,
            120.,
            Some(&tel),
        );
        if i < 240 {
            assert_eq!(l, 0.);
        } else if i == 240 {
            assert!(l > 0.);
        }
    }
    assert!(tel.comp_telemetry(0, 0).levels_db()[3] > 10.);
    rack.buses[0].slots[0].comp_mode = crate::CurveDynamicsMode::Shape;
    assert_eq!(rack.total_latency_samples(48000.), 0);
}

#[cfg(test)]
fn color_rack() -> FxRackParams {
    let mut rack = FxRackParams::default();
    rack.topology = FxBusTopology::Parallel;
    let ty = FxType::Color;
    rack.buses[0].slots[0] = FxSlotParams {
        fx_type: ty,
        enabled: true,
        stack: 1,
        params: FxSlotParams::default_params_for_type(ty),
        eq_params: FxSlotParams::default_eq_params_for_type(ty),
        extra_params: FxSlotParams::default_extra_params_for_type(ty),
        ..Default::default()
    };
    rack
}

#[test]
fn fx_rack_color_pdc_and_parallel_bus_alignment() {
    use crate::ColorResolution::*;
    let mut rack = color_rack();
    let mut state = FxRackState::new(48000.);
    let slot = &mut rack.buses[0].slots[0];
    slot.params[3] = 0.;
    slot.stack = 4;
    state.prepare_for_params(&rack);
    for (res, n) in [
        (Standard, 1024),
        (High, 2048),
        (Chord, 4096),
        (ChordHq, 4096),
    ] {
        rack.buses[0].slots[0].color_resolution = res;
        for stack in 1..=4 {
            rack.buses[0].slots[0].stack = stack;
            assert_eq!(rack.total_latency_samples(48000.), n * stack as u32);
        }
    }
    rack.buses[0].slots[0].enabled = false;
    assert_eq!(rack.total_latency_samples(48000.), 0);
    rack.buses[0].slots[0].enabled = true;
    for i in 0..=16384 {
        let x = if i == 0 { (0.25, -0.25) } else { (0., 0.) };
        let y = state.process_buses_sample(x, x, (0., 0.), &rack, &[0.; NUM_MOD_DESTS], 120., None);
        if i < 16384 {
            assert_eq!(y, (0., 0.));
        } else {
            assert!(
                (y.0 - 0.5).abs() < 0.001 && (y.1 + 0.5).abs() < 0.001,
                "{y:?}"
            );
        }
    }
}

#[test]
fn fx_rack_color_slot_remaps_and_follows_synth_midi_live_and_latch() {
    use crate::ColorMidiMode::*;
    use std::sync::atomic::Ordering::Relaxed;
    let mut rack = color_rack();
    let mut state = FxRackState::new(48000.);
    let tel = ModUiTelemetry::default();
    let meters = tel.color_telemetry(0, 0);
    let mut offsets = [0.; NUM_MOD_DESTS];
    let dest = |i| ModDestination::fx_bus_slot_param(0, 0, i).index();
    let slot = &mut rack.buses[0].slots[0];
    slot.color_midi_mode = Live;
    slot.params = [0., 0., 0., 0.];
    state.prepare_for_params(&rack);
    let tick = |s: &mut FxRackState, r: &FxRackParams, x, mods: &[f32; NUM_MOD_DESTS]| {
        s.process_buses_sample((x, x), (0., 0.), (0., 0.), r, mods, 120., Some(&tel))
            .0
    };
    state.note_on(69);
    tick(&mut state, &rack, 0., &offsets);
    assert_eq!(meters.effective_active_mask.load(Relaxed), 1 << 9);
    state.note_off(69);
    tick(&mut state, &rack, 0., &offsets);
    assert!(!meters.midi_active.load(Relaxed));
    rack.buses[0].slots[0].color_midi_mode = Latch;
    for i in [0, 1, 3] {
        offsets[dest(i)] = 1.;
    }
    let mut render = |gain| {
        offsets[dest(12)] = gain;
        let mut tone = [0_f32; 2];
        for i in 0..24000 {
            let phase = std::f32::consts::TAU * i as f32 / 48000.;
            let y = tick(&mut state, &rack, (phase * 466.16).sin(), &offsets);
            if i >= 12000 {
                tone[0] += y * (phase * 440.).sin();
                tone[1] += y * (phase * 440.).cos();
            }
        }
        tone[0].hypot(tone[1]) / 6000.
    };
    let remapped = render(0.);
    assert!(remapped > 0.4, "{remapped}");
    assert!((render(-0.25) / remapped - 0.251).abs() < 0.04);
    assert_eq!(meters.effective_active_mask.load(Relaxed), 1 << 9);
    state.clear_midi();
    tick(&mut state, &rack, 0., &offsets);
    assert_eq!(meters.effective_active_mask.load(Relaxed), 0);
    state.swap_queue().provision_slot(0, 0, FxType::Off, 1);
    rack.buses[0].slots[0].fx_type = FxType::Off;
    tick(&mut state, &rack, 0., &offsets);
    assert_eq!(meters.peak_out.load(Relaxed), 0);
}

#[test]
fn parametric_eq_modulates_all_controls_and_aligns_linear_phase() {
    let mut rack = FxRackParams::default();
    let ty = FxType::ParametricEq;
    rack.buses[0].slots[0] = FxSlotParams {
        fx_type: ty,
        enabled: true,
        params: FxSlotParams::default_params_for_type(ty),
        ..Default::default()
    };
    let mut bank = crate::FxEqBank::default();
    let mut c = crate::EqSlotConfig::default();
    c.bands[15] = crate::EqBandParams {
        used: true,
        gain_db: 12.,
        ..Default::default()
    };
    bank.set(0, 0, c);
    let mut state = FxRackState::new(48000.);
    state.load_eq_bank(&bank, rack.buses.each_mut());
    state.prepare_for_params(&rack);
    let meters = ModUiTelemetry::new();
    assert_eq!(rack.total_latency_samples(48000.), 0);
    let mut render = |i, amount| {
        state.reset();
        let mut offsets = [0.; NUM_MOD_DESTS];
        offsets[ModDestination::fx_bus_slot_param(0, 0, i).index()] = amount;
        std::array::from_fn::<_, 512, _>(|t| {
            let x = if t == 0 { 0.25 } else { 0. };
            let (l, r) = state.process_buses_sample(
                (x, x),
                (0., 0.),
                (0., 0.),
                &rack,
                &offsets,
                120.,
                Some(&meters),
            );
            assert!(l.is_finite() && r.is_finite());
            l
        })
    };
    let base = render(0, 0.);
    for (i, n) in [
        (0, -0.25),
        (1, 0.2),
        (2, -1.),
        (48, 0.2),
        (49, -0.2),
        (50, 0.35),
    ] {
        let out = render(i, n);
        assert!(
            out.iter().zip(base).any(|(x, y)| (x - y).abs() > 0.001),
            "control {i}"
        );
    }
    c.phase_mode = crate::EqPhaseMode::LinearPhase;
    bank.set(0, 0, c);
    state.load_eq_bank(&bank, rack.buses.each_mut());
    assert_eq!(state.latency_samples(&rack), 2048);
    rack.buses[0].slots[0].stack = 2;
    assert_eq!(rack.total_latency_samples(48000.), 4096);
    rack.buses[0].slots[0].enabled = false;
    assert_eq!(rack.total_latency_samples(48000.), 0);
}

#[test]
fn eq_telemetry_tracks_stack_and_bypass() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut rack = FxRackParams::default();
    let mut state = FxRackState::new(48000.);
    let meters = ModUiTelemetry::new();
    let mut bank = crate::FxEqBank::default();
    bank.set(
        0,
        0,
        crate::EqSlotConfig {
            phase_mode: crate::EqPhaseMode::LinearPhase,
            ..Default::default()
        },
    );
    rack.buses[0].slots[0].fx_type = FxType::ParametricEq;
    state.load_eq_bank(&bank, rack.buses.each_mut());
    for (stack, enabled, expected) in [
        (1, true, 2048),
        (2, true, 4096),
        (4, true, 8192),
        (4, false, 0),
        (3, true, 6144),
    ] {
        rack.buses[0].slots[0].stack = stack;
        rack.buses[0].slots[0].enabled = enabled;
        state.prepare_for_params(&rack);
        state.process_buses_sample(
            (0., 0.),
            (0., 0.),
            (0., 0.),
            &rack,
            &[0.; NUM_MOD_DESTS],
            120.,
            Some(&meters),
        );
        assert_eq!(state.latency_samples(&rack), expected);
        assert_eq!(
            meters.eq_telemetry(0, 0).reported_latency.load(Relaxed),
            expected
        );
    }
}
