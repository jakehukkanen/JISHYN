//! `jishyn-dsp`: Zero-allocation 16-voice polyphonic wavetable synthesizer DSP engine.

pub mod adaa;
pub mod engine;
pub mod envelope;
pub mod filter;
pub use fx::talk_wah::*;
pub mod fx;
pub mod insert;
pub mod mod_matrix;
pub mod modseq;
pub mod noise;
pub mod oscillator;
pub mod oversample;
pub mod serde_lenient;
pub mod voice;
pub mod wavetable;
pub mod waveshaper;

pub use waveshaper::{
    distortion_drive_db, distortion_drive_gain, DistortionMode, DISTORTION_DRIVE_MAX_DB,
};

pub use engine::{DcBlocker, SynthEngine, MAX_TAIL_VOICES, MAX_VOICES};
pub use envelope::{
    evaluate_adsr_preview, sample_adsr_preview_points, AdsrParams, AdsrStage, AmpAdsr,
    ADSR_PREVIEW_POINTS,
};
pub use filter::{
    evaluate_filter_response_db, fast_tanh, FilterMode, FilterParams, FilterSlope, FilterState,
    FilterSvfCore, StereoZdfSvf, COMB_BUF_LEN,
};
pub use fx::{
    chorus_delay_ms, chorus_delay_ms_to_norm, chorus_rate_hz, chorus_sync_index, conv_decay_pct,
    conv_decay_pct_to_norm, conv_ir_gain_db, conv_ir_gain_db_to_norm, conv_predelay_ms,
    conv_predelay_ms_to_norm, conv_size_ratio, conv_size_ratio_to_norm, conv_width_pct,
    diopser_freq_hz,
    diopser_stage_count, evaluate_diopser_ripple, evaluate_flanger_scope_response,
    evaluate_tube_res_scope_response, filter_response_db_from_slot, flanger_delay_ms,
    flanger_feedback, flanger_phase_deg, flanger_rate_hz, format_freq_shift_hz,
    format_tube_res_tune, format_utility_pan, freq_shift_coarse_hz, freq_shift_coarse_norm,
    freq_shift_fine_hz, freq_shift_fine_norm, freq_shift_keytrack_scale, fx_high_cut_hz,
    fx_low_cut_hz, limiter_ceil_db, limiter_gain_db, limiter_lookahead_ms,
    limiter_lookahead_samples, limiter_release_ms, mb_band_level_db, mb_band_magnitude_at_hz,
    mb_ordered_xover_hz, mb_out_gain_db, mb_xover_high_hz, mb_xover_high_norm, mb_xover_low_hz,
    mb_xover_low_norm, ott_comp_depth_pct, ott_gain_db, ott_time_scale, ott_time_scale_to_norm,
    parse_freq_shift_hz, phaser_feedback, phaser_freq_hz, phaser_phase_deg, phaser_pole_count,
    phaser_rate_hz, reverb_decay_secs, reverb_decay_secs_to_norm, sub_cutoff_hz_to_norm,
    sub_cutoff_norm_to_hz, tube_res_decay_ms, tube_res_flt_freq_hz, tube_res_flt_width_oct,
    tube_res_lfo_rate_hz, tube_res_tune_hz, tube_res_tune_midi, utility_gain_db_from_norm,
    utility_pan_bipolar, utility_width_from_norm, ActiveFxEngine, ConvolutionBank,
    ConvolutionStereo, ConvolutionUiInfo, FreqShifterStereo, FxBusParams, FxBusTopology,
    FxEngineSwapQueue, FxFilterSlope, FxRackOrder, FxRackParams, FxRackState, FxSlotParams,
    FxSwapCommand, FxType, ImpulseChannels, ImpulsePrepKey, MbDistBandParams, PreparedImpulse,
    RawImpulse, SsbShifterStereo, SubBusParams, CHORUS_SYNC_LABELS, CONV_DECAY_DEFAULT_NORM,
    CONV_HIGH_CUT_DEFAULT_NORM, CONV_IR_GAIN_DEFAULT_NORM, CONV_LOW_CUT_DEFAULT_NORM,
    CONV_MAX_IR_SAMPLES, CONV_MAX_IR_SECS, CONV_MIX_DEFAULT_NORM, CONV_PREDELAY_DEFAULT_NORM,
    CONV_SIZE_DEFAULT_NORM, CONV_WAVEFORM_BINS, CONV_WIDTH_DEFAULT_NORM, DELAY_SYNC_LABELS,
    DIOPSER_STAGE_COUNTS, FREQ_SHIFT_KEYTRACK_REF_HZ, FREQ_SHIFT_MAX_COARSE_HZ,
    FREQ_SHIFT_MAX_FINE_HZ, MAX_FX_STACK, MAX_PHASER_STAGES, MB_BAND_LEVEL_DEFAULT_NORM,
    MB_XOVER_HIGH_DEFAULT_NORM, MB_XOVER_LOW_DEFAULT_NORM, NUM_FX_BUSES, NUM_FX_SLOTS,
    PHASER_POLE_COUNTS, UTILITY_WIDTH_DEFAULT_NORM,
};
pub use insert::{
    evaluate_insert_curve, DirectDest, FilterBusDest, FilterRouting, InsertMode, InsertParams,
    InsertPosition, InsertShaperState, InsertState, RoutingParams, VoiceFeedbackState,
};
pub use mod_matrix::{
    FxScopeAccum, FxScopeRing, ModDestination, ModMatrixSource, ModMatrixState, ModSlot,
    ModUiTelemetry, BASE_MOD_DESTINATIONS, FX_SCOPE_HZ, FX_SCOPE_LEN, NUM_ACTIVE_SOURCES,
    NUM_FX_MOD_DESTS, NUM_MOD_DESTS, NUM_MOD_SLOTS, NUM_VOICE_MOD_DESTS,
};
pub use filter::{cutoff_hz_to_norm, cutoff_norm_to_hz};
pub use modseq::{
    apply_groove_swing_tension, evaluate_modseq_curve, evaluate_modseq_curve_with_swing,
    evaluate_mseg_curve, evaluate_mseg_segment, evaluate_mseg_segment_t, evaluate_step_shape,
    fill_modseq_row_with_tile, modseq_division_label, modseq_free_norm_to_hz, modseq_rate_hz,
    modseq_step_ms_from_norm, modseq_step_ratio_hz, mseg_tension_for_midpoint, resolve_modseq_step,
    LfoPreset, ModSeqMode, ModSeqPaletteTile, ModSeqParams, ModSeqPlayMode, ModSeqRetrig,
    ModSeqRowMode, ModSeqRowStart, ModSeqShapePreset, ModSeqState, ModSeqStep, ModSeqStepBank,
    ModSeqStepShape, ModSeqStepSpan, ModSeqSyncMode, MsegCurve, MsegNode, MAX_MODSEQ_STEPS,
    MAX_MSEG_NODES, MODSEQ_DOTTED_DIVS, MODSEQ_PALETTE_TILES, MODSEQ_ROW_STEPS,
    MODSEQ_STRAIGHT_DIVS, MODSEQ_TRIPLET_DIVS, MSEG_CURVE_MAX_K, MSEG_WALL_EPS, NUM_ENVS,
    NUM_MODSEQS, NUM_MOD_ENVS,
};
pub use noise::{NoiseParams, NoiseState, NoiseType};
pub use oscillator::{
    evaluate_osc_shape, osc_hz_offset_from_norm, osc_hz_offset_to_norm, sample_with_dual_warp,
    warp_phase_bend, EngineMode, OscParams, OscPitchMode, OscillatorState, UnisonRange,
    UnisonStack, WarpMode, MAX_UNISON,
};
pub use voice::{PolyMode, SynthParams, TailVoice, Voice, VoiceBusOutput, VoiceControlOverrides};
pub use wavetable::{
    FactoryWavetable, Wavetable, WavetableBank, FRAME_LEN, MAX_FRAMES, NUM_FACTORY_WAVETABLES,
    NUM_MIP_LEVELS,
};
