//! Parameter and topology types for the 3-bus 30-slot Master FX Rack.

use crate::filter::{FilterMode, FilterSlope};
use crate::oscillator::EngineMode;
use crate::waveshaper::DistortionMode;

use super::convolution::{
    CONV_DECAY_DEFAULT_NORM, CONV_HIGH_CUT_DEFAULT_NORM, CONV_IR_GAIN_DEFAULT_NORM,
    CONV_LOW_CUT_DEFAULT_NORM, CONV_MIX_DEFAULT_NORM, CONV_PREDELAY_DEFAULT_NORM,
    CONV_SIZE_DEFAULT_NORM, CONV_WIDTH_DEFAULT_NORM,
};
use super::engine_pool::FxRackOrder;
use super::multiband_dist::{
    MB_BAND_LEVEL_DEFAULT_NORM, MB_XOVER_HIGH_DEFAULT_NORM, MB_XOVER_LOW_DEFAULT_NORM,
    MbDistBandParams,
};
use super::utility::UTILITY_WIDTH_DEFAULT_NORM;
use super::{NUM_FX_BUSES, NUM_FX_SLOTS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FxType {
    Off = 0,
    Ott = 1,
    Distortion = 2,
    Chorus = 3,
    Delay = 4,
    Reverb = 5,
    JSatClipper = 6,
    Filter = 7,
    Phaser = 8,
    Diopser = 9,
    TubeResonator = 10,
    Utility = 11,
    Limiter = 12,
    MultibandDist = 13,
    Flanger = 14,
    FreqShifter = 15,
    Convolution = 16,
    TalkWah = 17,
    Color = 18,
    ParametricEq = 19,
    Comp = 20,
    MultibandComp = 21,
}

impl FxType {
    pub const ALL: [Self; 22] = [
        Self::Off,
        Self::Ott,
        Self::Distortion,
        Self::Chorus,
        Self::Delay,
        Self::Reverb,
        Self::JSatClipper,
        Self::Filter,
        Self::Phaser,
        Self::Diopser,
        Self::TubeResonator,
        Self::Utility,
        Self::Limiter,
        Self::MultibandDist,
        Self::Flanger,
        Self::FreqShifter,
        Self::Convolution,
        Self::TalkWah,
        Self::Color,
        Self::ParametricEq,
        Self::Comp,
        Self::MultibandComp,
    ];

    #[inline]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Ott,
            2 => Self::Distortion,
            3 => Self::Chorus,
            4 => Self::Delay,
            5 => Self::Reverb,
            6 => Self::JSatClipper,
            7 => Self::Filter,
            8 => Self::Phaser,
            9 => Self::Diopser,
            10 => Self::TubeResonator,
            11 => Self::Utility,
            12 => Self::Limiter,
            13 => Self::MultibandDist,
            14 => Self::Flanger,
            15 => Self::FreqShifter,
            16 => Self::Convolution,
            17 => Self::TalkWah,
            18 => Self::Color,
            19 => Self::ParametricEq,
            20 => Self::Comp,
            21 => Self::MultibandComp,
            _ => Self::Off,
        }
    }

    /// LOOK controls the delay reported to the host. Its value must stay
    /// independent of the audio-rate modulation matrix.
    pub const fn is_lookahead_param(self, slot_param: usize) -> bool {
        matches!(
            (self, slot_param),
            (Self::Limiter, 2) | (Self::Ott, 9) | (Self::Comp, 8)
        )
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Empty",
            Self::Ott => "OTT",
            Self::Distortion => "Distortion",
            Self::Chorus => "Chorus",
            Self::Delay => "Delay",
            Self::Reverb => "Reverb",
            Self::JSatClipper => "Clipper",
            Self::Filter => "Filter",
            Self::Phaser => "Phaser",
            Self::Diopser => "Dispersion",
            Self::TubeResonator => "Tube Res.",
            Self::Utility => "Utility",
            Self::Limiter => "Limiter",
            Self::MultibandDist => "MB Dist",
            Self::Flanger => "Flanger",
            Self::FreqShifter => "Freq Shift",
            Self::Convolution => "Convolution",
            Self::TalkWah => "Talk-Wah",
            Self::Color => "Color",
            Self::ParametricEq => "Parametric EQ",
            Self::Comp => "Comp",
            Self::MultibandComp => "MB Comp",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Ott => "OTT",
            Self::Distortion => "DIST",
            Self::Chorus => "CHORUS",
            Self::Delay => "DELAY",
            Self::Reverb => "REVERB",
            Self::JSatClipper => "J-SAT",
            Self::Filter => "FILTER",
            Self::Phaser => "PHASER",
            Self::Diopser => "DISP",
            Self::TubeResonator => "TUBE",
            Self::Utility => "UTIL",
            Self::Limiter => "LIM",
            Self::MultibandDist => "MBDST",
            Self::Flanger => "FLANG",
            Self::FreqShifter => "FSHFT",
            Self::Convolution => "CONV",
            Self::TalkWah => "TALK",
            Self::Color => "COLOR",
            Self::ParametricEq => "EQ",
            Self::Comp => "COMP",
            Self::MultibandComp => "MBCMP",
        }
    }

    #[inline]
    pub const fn subtab_label(self) -> Option<&'static str> {
        match self {
            Self::Chorus => Some("TONE"),
            Self::Delay | Self::Reverb | Self::Convolution => Some("EQ"),
            Self::Flanger | Self::Phaser => Some("MOD"),
            Self::TubeResonator => Some("LFO"),
            Self::Limiter => Some("ADV"),
            _ => None,
        }
    }

    #[inline]
    pub const fn has_eq_subtab(self) -> bool {
        self.subtab_label().is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FxFilterSlope {
    #[default]
    Db12 = 0,
    Db24 = 1,
    Db48 = 2,
}

impl FxFilterSlope {
    #[inline]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Db24,
            2 => Self::Db48,
            _ => Self::Db12,
        }
    }

    #[inline]
    pub const fn to_filter_slope(self) -> FilterSlope {
        match self {
            Self::Db12 => FilterSlope::Db12,
            Self::Db24 => FilterSlope::Db24,
            Self::Db48 => FilterSlope::Db48,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Db12 => "12 dB",
            Self::Db24 => "24 dB",
            Self::Db48 => "48 dB",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FxSlotParams {
    pub fx_type: FxType,
    pub enabled: bool,
    pub stack: u8,
    pub params: [f32; 4],
    pub eq_params: [f32; 4],
    /// Extended per-slot normalized parameters (`p9..p12`, e.g. `Reverb` `TANK` tab).
    pub extra_params: [f32; 4],
    pub color_out_gain: f32,
    pub color_suppress_mask: u16,
    pub color_active_mask: u16,
    pub color_formant_snap: bool,
    pub color_gate_mute: bool,
    pub mbc_band_count: crate::MbBandCount,
    /// Per-stage samples computed from the same curve bank snapshot used for rendering.
    pub mbc_latency: u32,
    pub comp_mode: crate::CurveDynamicsMode,
    pub comp_polarity: crate::CurvePolarityMode,
    pub comp_dc_block: bool,
    pub comp_sc_filter: crate::DetectorFilterMode,
    pub eq_phase: crate::EqPhaseMode,
    pub color_midi_mode: crate::ColorMidiMode,
    pub color_resolution: crate::ColorResolution,
    pub color_mode: crate::ColorMode,
    /// Infinite-hold freeze toggle for `FxType::Reverb` (default `false`).
    pub reverb_freeze: bool,
    pub filter_mode: FilterMode,
    pub filter_slope: FxFilterSlope,
    /// `0..=4` index into `DIOPSER_STAGE_COUNTS` (`[8, 16, 32, 64, 128]`).
    pub diopser_stages: u8,
    /// `0..=5` index into `PHASER_POLE_COUNTS` (`[2, 4, 6, 8, 12, 16]`, default `2` -> `6` poles).
    pub phaser_poles: u8,
    pub phaser_invert: bool,
    /// Enable the pre-resonator softening bandpass filter in `TUBE RES.` (default `true`).
    pub tube_res_filter_enabled: bool,
    /// Enable 32-sample stepped ("Dirty") Pitch LFO in `TUBE RES.` (default `true`).
    pub tube_res_dirty_lfo: bool,
    /// Invert left channel phase in `UTILITY` (default `false`).
    pub utility_inv_l: bool,
    /// Invert right channel phase in `UTILITY` (default `false`).
    pub utility_inv_r: bool,
    /// Enable 4x True Peak detection in `LIMITER` (default `false`).
    pub limiter_true_peak: bool,
    /// Enable pre-processing ~2.5 Hz DC blocker in `LIMITER` (default `true`).
    pub limiter_dc_block: bool,
    /// Enable secondary 1x non-oversampled PCM peak-catching clipper stage (default `true`).
    pub clipper_pcm: bool,
    /// Enable pre-processing ~2.5 Hz DC blocker in `CLIPPER` (default `true`).
    pub clipper_dc_block: bool,
    /// Master Distortion waveshaping algorithm (default `DistortionMode::ClassicA`).
    pub distortion_mode: DistortionMode,
    /// Enable BPM tempo sync for `Chorus` Rate (default `false`).
    pub chorus_sync: bool,
    /// Enable C3-normalized MIDI keytracking in `Freq Shift` (default `false`).
    pub freq_shift_keytrack: bool,
    /// Active bands (`[Low, Mid, High]`) routed through `Freq Shift` (default `[true, true, true]`).
    pub freq_shift_bands: [bool; 3],
    pub talk_wah_bright: bool,
    /// Reverse loaded IR time-domain samples in `Convolution` (default `false`).
    pub conv_reverse: bool,
    /// Enable RMS auto-gain normalization in `Convolution` (default `true`).
    pub conv_normalize: bool,
    /// Per-band parameters (`[Low, Mid, High]`) for `FxType::MultibandDist`.
    pub mb_bands: [MbDistBandParams; 3],
}

impl Default for FxSlotParams {
    fn default() -> Self {
        Self {
            fx_type: FxType::Off,
            enabled: false,
            stack: 1,
            params: [0.5, 0.5, 0.5, 0.5],
            eq_params: [0.0, 1.0, 0.5, 0.5],
            extra_params: [0.0; 4],
            color_out_gain: 1.,
            color_suppress_mask: 0,
            color_active_mask: 1453,
            color_formant_snap: false,
            color_gate_mute: true,
            mbc_band_count: crate::MbBandCount::Three,
            mbc_latency: 0,
            comp_mode: crate::CurveDynamicsMode::Comp,
            comp_polarity: crate::CurvePolarityMode::Sym,
            comp_dc_block: true,
            comp_sc_filter: crate::DetectorFilterMode::Off,
            eq_phase: crate::EqPhaseMode::ZeroLatency,
            color_midi_mode: crate::ColorMidiMode::Off,
            color_resolution: crate::ColorResolution::High,
            color_mode: crate::ColorMode::Remap,
            reverb_freeze: false,
            filter_mode: FilterMode::Lp,
            filter_slope: FxFilterSlope::Db12,
            diopser_stages: 2,
            phaser_poles: 2,
            phaser_invert: false,
            tube_res_filter_enabled: true,
            tube_res_dirty_lfo: true,
            utility_inv_l: false,
            utility_inv_r: false,
            limiter_true_peak: false,
            limiter_dc_block: true,
            clipper_pcm: true,
            clipper_dc_block: true,
            distortion_mode: DistortionMode::ClassicA,
            chorus_sync: false,
            talk_wah_bright: false,
            freq_shift_keytrack: false,
            freq_shift_bands: [true, true, true],
            conv_reverse: false,
            conv_normalize: true,
            mb_bands: [MbDistBandParams {
                mode: DistortionMode::ClassicA,
                enabled: true,
                solo: false,
                drive: 0.30,
                bias: 0.50,
                level: MB_BAND_LEVEL_DEFAULT_NORM,
                mix: 1.00,
            }; 3],
        }
    }
}

impl FxSlotParams {
    /// Default normalized `[P1, P2, P3, P4]` knob positions when switching to `fx_type`.
    pub const fn default_params_for_type(fx_type: FxType) -> [f32; 4] {
        match fx_type {
            FxType::ParametricEq => [0.75, 0.5, 1., 0.],
            FxType::MultibandComp => [0.430677, 0.473197, 0.542481, 1.],
            FxType::Comp => [0.5, 0.588_592, 0.5, 1.],
            FxType::Color => [1., 0.3, 0., 1.],
            FxType::Off => [0.5, 0.5, 0.5, 1.0],
            // OTT: Depth 100%, Time 1.00x (0.50), In Gain 0 dB (0.50), Out Gain 0 dB (0.50)
            FxType::Ott => [1.00, 0.50, 0.50, 0.50],
            // Distortion: Bias Neutral (0.50), Drive 30%, Tone Neutral (0.50), Mix 100%
            FxType::Distortion => [0.50, 0.30, 0.50, 1.00],
            // Chorus: Rate ~1.23 Hz (0.35), Depth 45%, Delay 1 ~5.3 ms (0.75), Mix 100%
            FxType::Chorus => [0.35, 0.45, 0.75, 1.00],
            // Delay: Time=1/8D (0.43), Feedback 38%, Mod 15%, Mix 100%
            FxType::Delay => [0.43, 0.38, 0.15, 1.00],
            // Reverb: Decay ~2.15 s (0.48), Size 55%, Damp 45%, Mix 100%
            FxType::Reverb => [0.48, 0.55, 0.45, 1.00],
            // Clipper: Drive 0.0 dB (0.0), Ceil 0.0 dB (1.0), Knee 0%, Mix 100%
            FxType::JSatClipper => [0.00, 1.00, 0.00, 1.00],
            // Filter: Cutoff ~2.5 kHz (0.65), Res 25%, Drive/Scream 0%, Mix 100%
            FxType::Filter => [0.65, 0.25, 0.00, 1.00],
            // Phaser: Rate ~0.63 Hz (0.25), Depth 65%, Freq ~447 Hz (0.50), Mix 100%
            FxType::Phaser => [0.25, 0.65, 0.50, 1.00],
            // Diopser: Freq ~405 Hz (0.45), Res 50%, Spread 35%, Mix 100%
            FxType::Diopser => [0.45, 0.50, 0.35, 1.00],
            // Tube Res.: Tune C1 (12/72), Flt Freq 67 Hz (0.2676), Flt Width 2.0 oct (1.5/8.5), Mix 100%
            FxType::TubeResonator => [12.0 / 72.0, 0.267_604, 1.5 / 8.5, 1.00],
            // Utility: Width 100% (0.40), Pan C (0.50), Gain 0.0 dB (0.50), Mix 100%
            FxType::Utility => [UTILITY_WIDTH_DEFAULT_NORM, 0.50, 0.50, 1.00],
            // Limiter: Gain 0.0 dB (0.0), Ceil 0.0 dB (1.00), Lookahead 0.3 ms (0.10), Mix 100%
            FxType::Limiter => [0.00, 1.00, 0.10, 1.00],
            // MultibandDist: Low Xov 200 Hz (0.50), High Xov ~2.5 kHz, Out Gain 0 dB (0.50), Mix 100%
            FxType::MultibandDist => [
                MB_XOVER_LOW_DEFAULT_NORM,
                MB_XOVER_HIGH_DEFAULT_NORM,
                0.50,
                1.00,
            ],
            // Flanger: Rate ~0.20 Hz (0.35), Depth 65%, Manual Delay ~0.95 ms (0.45), Mix 100%
            FxType::Flanger => [0.35, 0.65, 0.45, 1.00],
            // Freq Shift: Coarse 0 Hz (0.50), Fine 0 Hz (0.50), Mix 100%, Low Xov 200 Hz (0.50)
            FxType::FreqShifter => [0.50, 0.50, 1.00, MB_XOVER_LOW_DEFAULT_NORM],
            FxType::TalkWah => [0.66, 0.5, 1., 0.5],
            // Convolution: Size 100% (0.50), Decay 100% (1.00), Pre-Dly 0 ms (0.00), Mix 50% (0.50)
            FxType::Convolution => [
                CONV_SIZE_DEFAULT_NORM,
                CONV_DECAY_DEFAULT_NORM,
                CONV_PREDELAY_DEFAULT_NORM,
                CONV_MIX_DEFAULT_NORM,
            ],
        }
    }

    /// Default normalized secondary `[P5, P6, P7, P8]` (`EQ` / `MOD` / `LFO` / `ADV`) knob positions for `fx_type`.
    pub const fn default_eq_params_for_type(fx_type: FxType) -> [f32; 4] {
        match fx_type {
            FxType::MultibandComp => [0.5; 4],
            FxType::Comp => [0.5, 0., 0.5, 0.5],
            FxType::Color => [0., 0., 0., 0.5],
            // OTT BANDS: Upwd 100% (0.50), Dnwd 100% (0.50), Low 0 dB (0.50), Mid 0 dB (0.50)
            FxType::Ott => [0.50, 0.50, 0.50, 0.50],
            // Chorus TONE: Delay 2 ~8.1 ms (0.83), Feedback 0% (0.0), Low Cut 20 Hz (0.0), High Cut 20 kHz (1.0)
            FxType::Chorus => [0.83, 0.0, 0.0, 1.0],
            // Delay EQ: Low Cut 20 Hz (0.0), High Cut ~8.5 kHz (0.77), Ping-Pong 0% (0.0), Width 100% (0.5)
            FxType::Delay => [0.0, 0.77, 0.0, 0.50],
            // Reverb EQ: Low Cut ~60 Hz (0.24), High Cut 20 kHz (1.0), Pre-Dly 0 ms (0.0), Width 100% (0.5)
            FxType::Reverb => [0.24, 1.0, 0.0, 0.50],
            // Flanger MOD: Feedbk +50% (0.75), Stereo Phase 90° (0.50), Low Cut 20 Hz (0.0), Tone ~11.5 kHz (0.85)
            FxType::Flanger => [0.75, 0.50, 0.0, 0.85],
            // Phaser MOD: Feedbk +47.5% (0.75), Stereo Phase 90° (0.50), Low Cut 20 Hz (0.0), High Cut 20 kHz (1.0)
            FxType::Phaser => [0.75, 0.50, 0.0, 1.00],
            // Tube Res. LFO: LFO Amt 50%, LFO Spd 1.00 Hz (0.42625), Feedbk/Decay 50 ms (0.29922), Mix shared on P4
            FxType::TubeResonator => [0.50, 0.426_25, 0.299_22, 1.00],
            // Limiter ADV: Release ~80 ms (0.53), Knee 0% (0.0), Link 100% (1.0), Punch 0% (0.0)
            FxType::Limiter => [0.53, 0.00, 1.00, 0.00],
            // Filter: Freq 2 ~4.1 kHz (0.72) for multi-filter modes
            FxType::Filter => [0.72, 1.0, 0.50, 0.50],
            // Freq Shift: High Xov ~2.5 kHz on P5
            FxType::FreqShifter => [MB_XOVER_HIGH_DEFAULT_NORM, 0.0, 0.0, 0.0],
            FxType::TalkWah => [0.5, 0., 0., 0.],
            // Convolution EQ: Low Cut ~60 Hz (0.24), High Cut 20 kHz (1.0), Width 100% (0.50), IR Gain 0 dB (0.50)
            FxType::Convolution => [
                CONV_LOW_CUT_DEFAULT_NORM,
                CONV_HIGH_CUT_DEFAULT_NORM,
                CONV_WIDTH_DEFAULT_NORM,
                CONV_IR_GAIN_DEFAULT_NORM,
            ],
            _ => [0.0, 1.0, 0.50, 0.50],
        }
    }

    /// Default normalized extended `[P9, P10, P11, P12]` parameters for `fx_type` (e.g. `Reverb` `TANK`).
    pub const fn default_extra_params_for_type(fx_type: FxType) -> [f32; 4] {
        match fx_type {
            FxType::MultibandComp => [0.5, 0.5, 0.5, 1.],
            FxType::Comp => [0., 0.259_384, 1., 0.],
            FxType::Color => [0.5, 0.5, 0., 0.],
            // OTT BANDS: High 0 dB (0.50)
            FxType::Ott => [0.50, 0.0, 0.0, 0.0],
            // Reverb TANK: Diffuse 65%, Mod 25%, Lo Damp 15%, Hi Damp ~7.1 kHz (0.72)
            FxType::Reverb => [0.65, 0.25, 0.15, 0.72],
            _ => [0.0; 4],
        }
    }

    pub fn comp_params(
        &self,
        p: [f32; 4],
        eq: [f32; 4],
        extra: [f32; 4],
    ) -> crate::CurveBandParams {
        crate::CurveBandParams {
            enabled: self.enabled,
            mode: self.comp_mode,
            polarity: self.comp_polarity,
            dc_block: self.comp_dc_block,
            sc_filter: self.comp_sc_filter,
            in_gain_db: crate::curve_gain_db(p[0]),
            attack_ms: crate::curve_attack_ms(p[1]),
            release_ms: crate::curve_release_ms(p[2]),
            mix: p[3],
            out_gain_db: crate::curve_gain_db(eq[0]),
            rms_blend: eq[1],
            width_pct: crate::curve_width_pct(eq[2]),
            sc_gain_db: crate::curve_gain_db(eq[3]),
            lookahead_ms: crate::curve_lookahead_ms(extra[0]),
            sc_freq_hz: crate::curve_sc_freq_hz(extra[1]),
            stereo_link: extra[2],
            ..Default::default()
        }
    }

    /// Default live plugin Init Patch FX chain: all 8 FX slots start `ON` (`enabled = true`)
    /// with `FxType::Off` (`STACK = 1`) and `P4 = 1.0` (`100%` Mix).
    pub const fn init_patch_slot(_slot_idx: usize) -> Self {
        Self {
            fx_type: FxType::Off,
            enabled: true,
            stack: 1,
            params: Self::default_params_for_type(FxType::Off),
            eq_params: [0.0, 1.0, 0.50, 0.50],
            extra_params: [0.0; 4],
            color_out_gain: 1.,
            color_suppress_mask: 0,
            color_active_mask: 1453,
            color_formant_snap: false,
            color_gate_mute: true,
            mbc_band_count: crate::MbBandCount::Three,
            mbc_latency: 0,
            comp_mode: crate::CurveDynamicsMode::Comp,
            comp_polarity: crate::CurvePolarityMode::Sym,
            comp_dc_block: true,
            comp_sc_filter: crate::DetectorFilterMode::Off,
            eq_phase: crate::EqPhaseMode::ZeroLatency,
            color_midi_mode: crate::ColorMidiMode::Off,
            color_resolution: crate::ColorResolution::High,
            color_mode: crate::ColorMode::Remap,
            reverb_freeze: false,
            filter_mode: FilterMode::Lp,
            filter_slope: FxFilterSlope::Db12,
            diopser_stages: 2,
            phaser_poles: 2,
            phaser_invert: false,
            tube_res_filter_enabled: true,
            tube_res_dirty_lfo: true,
            utility_inv_l: false,
            utility_inv_r: false,
            limiter_true_peak: false,
            limiter_dc_block: true,
            clipper_pcm: true,
            clipper_dc_block: true,
            distortion_mode: DistortionMode::ClassicA,
            chorus_sync: false,
            talk_wah_bright: false,
            freq_shift_keytrack: false,
            freq_shift_bands: [true, true, true],
            conv_reverse: false,
            conv_normalize: true,
            mb_bands: [MbDistBandParams {
                mode: DistortionMode::ClassicA,
                enabled: true,
                solo: false,
                drive: 0.30,
                bias: 0.50,
                level: MB_BAND_LEVEL_DEFAULT_NORM,
                mix: 1.00,
            }; 3],
        }
    }
}

/// Parameters for one parallel 30-slot serial FX Bus (`Bus A`, `Bus B`, or `Bus C`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FxBusParams {
    pub slots: [FxSlotParams; NUM_FX_SLOTS],
    pub enabled: bool,
    pub muted: bool,
    pub level: f32,
    pub pan: f32,
}

impl Default for FxBusParams {
    fn default() -> Self {
        Self {
            slots: [FxSlotParams::default(); NUM_FX_SLOTS],
            enabled: true,
            muted: false,
            level: 1.0,
            pan: 0.0,
        }
    }
}

/// Dedicated Sub / Direct Bus bypassing `Bus A` and `Bus B` straight into Master.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubBusParams {
    pub enabled: bool,
    pub lp_cutoff_hz: f32,
    pub clip_drive_db: f32,
    pub level: f32,
}

impl Default for SubBusParams {
    fn default() -> Self {
        Self {
            enabled: false,
            lp_cutoff_hz: 2_000.0,
            clip_drive_db: 0.0,
            level: 1.0,
        }
    }
}

/// Maps normalized `0.0..=1.0` Sub Bus LP Cutoff to `20.0..=2_000.0 Hz`.
#[inline]
pub fn sub_cutoff_norm_to_hz(norm: f32) -> f32 {
    20.0 * 100.0_f32.powf(norm.clamp(0.0, 1.0))
}

/// Maps `20.0..=2_000.0 Hz` Sub Bus LP Cutoff back to normalized `0.0..=1.0`.
#[inline]
pub fn sub_cutoff_hz_to_norm(hz: f32) -> f32 {
    (hz.clamp(20.0, 2_000.0) / 20.0).log(100.0).clamp(0.0, 1.0)
}

/// How `Bus A`, `Bus B`, and `Bus C` connect inside the Master FX Rack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FxBusTopology {
    /// Parallel: `Bus A`, `Bus B`, and `Bus C` process independently and sum into Master (`A | B | C`).
    Parallel = 0,
    /// Serial: `Bus A` output feeds directly into `Bus B`, while `Bus C` stays parallel (`A -> B | C`).
    Serial = 1,
    /// Cascade all 3 buses (`A -> B -> C -> Master`).
    #[default]
    SerialAll = 2,
    /// Bus A and Bus B both feed Bus C (`(A | B) -> C`).
    ABToC = 3,
    /// Bus A feeds Bus C while Bus B goes to Master (`A -> C | B`).
    AToC = 4,
    /// Bus B feeds Bus C while Bus A goes to Master (`A | B -> C`).
    BToC = 5,
}

impl FxBusTopology {
    /// Output target of Bus A: `0 = Master`, `1 = Bus B`, `2 = Bus C`.
    #[inline]
    pub const fn bus_a_target(self) -> u8 {
        match self {
            Self::Parallel | Self::BToC => 0,
            Self::Serial | Self::SerialAll => 1,
            Self::ABToC | Self::AToC => 2,
        }
    }

    /// Output target of Bus B: `0 = Master`, `2 = Bus C`.
    #[inline]
    pub const fn bus_b_target(self) -> u8 {
        match self {
            Self::Parallel | Self::Serial | Self::AToC => 0,
            Self::SerialAll | Self::ABToC | Self::BToC => 2,
        }
    }

    #[inline]
    pub const fn from_lane_targets(a_target: u8, b_target: u8) -> Self {
        match (a_target, b_target) {
            (0, 0) => Self::Parallel,
            (1, 0) => Self::Serial,
            (1, 2) => Self::SerialAll,
            (2, 2) => Self::ABToC,
            (2, 0) => Self::AToC,
            _ => Self::BToC,
        }
    }
}

/// Full FX Rack (`Bus A` + `Bus B` + `Bus C` + `Sub Bus` + `FxBusTopology` + `FxRackOrder` + `EngineMode`).
#[derive(Debug, Clone, Copy)]
pub struct FxRackParams {
    pub buses: [FxBusParams; NUM_FX_BUSES],
    pub sub: SubBusParams,
    pub topology: FxBusTopology,
    pub order: FxRackOrder,
    pub engine_mode: EngineMode,
}

impl Default for FxRackParams {
    fn default() -> Self {
        Self {
            buses: [FxBusParams::default(); NUM_FX_BUSES],
            sub: SubBusParams::default(),
            topology: FxBusTopology::default(),
            order: FxRackOrder::default(),
            engine_mode: EngineMode::Vintage2007,
        }
    }
}

impl FxSlotParams {
    pub fn latency_samples(&self, sample_rate: f32) -> u32 {
        if !self.enabled {
            return 0;
        }
        let stage = match self.fx_type {
            FxType::ParametricEq => self.eq_phase.latency_samples(),
            FxType::MultibandComp => self.mbc_latency,
            FxType::Comp if self.comp_mode == crate::CurveDynamicsMode::Comp => {
                crate::CurveBandParams {
                    lookahead_ms: crate::curve_lookahead_ms(self.extra_params[0]),
                    ..Default::default()
                }
                .latency_samples(sample_rate)
            }
            FxType::Color => self.color_resolution.latency_samples(),
            FxType::Ott => super::ott_lookahead_samples(sample_rate, self.extra_params[1]),
            FxType::Limiter => super::limiter_lookahead_samples(sample_rate, self.params[2]),
            _ => return 0,
        };
        stage * self.stack.clamp(1, super::MAX_FX_STACK as u8) as u32
    }
}

impl FxBusParams {
    pub fn latency_samples(&self, sample_rate: f32) -> u32 {
        if !self.enabled {
            return 0;
        }
        self.slots
            .iter()
            .map(|slot| slot.latency_samples(sample_rate))
            .sum()
    }
}

/// Arrival times at each summing point, shared by audio routing and host PDC.
pub(super) struct RackLatency {
    pub b_in: u32,
    pub sub_in: u32,
    pub a_out: u32,
    pub b_out: u32,
    pub c_out: u32,
    pub total: u32,
}

impl RackLatency {
    pub fn for_order(
        buses: [&FxBusParams; 3],
        topology: FxBusTopology,
        order: &FxRackOrder,
        sample_rate: f32,
    ) -> Self {
        // Follow the same slot selection as FxBusState, including legacy racks.
        let latencies = std::array::from_fn(|idx| {
            let bus = buses[idx];
            if !order.explicit {
                return bus.latency_samples(sample_rate);
            }
            if !bus.enabled {
                return 0;
            }
            order
                .active_slots(idx)
                .iter()
                .filter_map(|&slot| bus.slots.get(slot as usize))
                .map(|slot| slot.latency_samples(sample_rate))
                .sum()
        });
        Self::from_buses(latencies, topology)
    }

    fn from_buses([a, b, c]: [u32; 3], topology: FxBusTopology) -> Self {
        let to_b = topology.bus_a_target() == 1;
        let a_to_c = topology.bus_a_target() == 2;
        let b_to_c = topology.bus_b_target() == 2;
        let b_in = if to_b { a } else { 0 };
        let b_end = b_in + b;
        let sub_in = (if a_to_c { a } else { 0 }).max(if b_to_c { b_end } else { 0 });
        let c_end = sub_in + c;
        // A downstream bus always finishes at least as late as its inputs.
        let total = a.max(b_end).max(c_end);
        Self {
            b_in,
            sub_in,
            a_out: match topology.bus_a_target() {
                1 => 0,
                2 => sub_in - a,
                _ => total - a,
            },
            b_out: (if b_to_c { sub_in } else { total }) - b_end,
            c_out: total - c_end,
            total,
        }
    }
}

pub fn fx_rack_latency_samples(
    buses: [&FxBusParams; 3],
    topology: FxBusTopology,
    sample_rate: f32,
) -> u32 {
    RackLatency::from_buses(buses.map(|bus| bus.latency_samples(sample_rate)), topology).total
}

impl FxRackOrder {
    pub fn latency_samples(
        &self,
        buses: [&FxBusParams; 3],
        topology: FxBusTopology,
        sample_rate: f32,
    ) -> u32 {
        RackLatency::for_order(buses, topology, self, sample_rate).total
    }
}

impl FxRackParams {
    pub fn total_latency_samples(&self, sample_rate: f32) -> u32 {
        self.order
            .latency_samples(self.buses.each_ref(), self.topology, sample_rate)
    }
}

/// Report a changed latency once it has settled for 250 ms of audio.
#[derive(Default)]
pub struct PdcDebouncer {
    reported: u32,
    pending: u32,
    stable_samples: u32,
    debounce_samples: u32,
}

impl PdcDebouncer {
    pub fn reset_reported(&mut self, sample_rate: f32, initial_latency: u32) {
        self.reported = initial_latency;
        self.pending = initial_latency;
        self.stable_samples = 0;
        self.debounce_samples = (sample_rate * 0.25).round() as u32;
    }

    pub fn update_block(&mut self, target: u32, block_samples: u32) -> Option<u32> {
        if target == self.reported {
            self.pending = target;
            self.stable_samples = 0;
        } else if target != self.pending {
            self.pending = target;
            self.stable_samples = block_samples;
        } else {
            self.stable_samples = self.stable_samples.saturating_add(block_samples);
            if self.stable_samples >= self.debounce_samples {
                self.reported = target;
                self.stable_samples = 0;
                return Some(target);
            }
        }
        None
    }
}

#[cfg(test)]
mod latency_tests {
    use super::*;

    #[test]
    fn fx_rack_latency_samples_across_topologies_and_stack() {
        use FxBusTopology::*;
        let mut rack = FxRackParams::default();
        for (bus, stack) in rack.buses.iter_mut().zip([2, 1, 4]) {
            let slot = &mut bus.slots[0];
            slot.enabled = true;
            slot.fx_type = FxType::Ott;
            slot.stack = stack;
            slot.extra_params[1] = 1.0;
        }
        for (topology, stages) in [
            (Parallel, 4),
            (Serial, 4),
            (SerialAll, 7),
            (ABToC, 6),
            (AToC, 6),
            (BToC, 5),
        ] {
            rack.topology = topology;
            assert_eq!(rack.total_latency_samples(48_000.0), stages * 240);
        }
        rack.buses[2].enabled = false;
        rack.buses[0].slots[0].enabled = false;
        let slot = &mut rack.buses[1].slots[1];
        slot.enabled = true;
        slot.fx_type = FxType::Limiter;
        slot.stack = 9;
        slot.params[2] = 1.0;
        assert_eq!(rack.total_latency_samples(48_000.0), 240 + 4 * 144);
    }

    #[test]
    fn explicit_order_counts_only_routed_slots() {
        let mut rack = FxRackParams::default();
        rack.topology = FxBusTopology::SerialAll;
        for bus in &mut rack.buses {
            for idx in [0, 29] {
                let slot = &mut bus.slots[idx];
                slot.enabled = true;
                slot.stack = 1;
                slot.fx_type = FxType::Ott;
                slot.extra_params[1] = 1.0;
            }
        }
        assert_eq!(rack.total_latency_samples(48_000.0), 6 * 240);
        assert!(rack.order.insert_at(1, 0, 29));
        assert_eq!(rack.total_latency_samples(48_000.0), 240);
        assert!(rack.order.insert_at(2, 0, 0));
        assert_eq!(rack.total_latency_samples(48_000.0), 480);
        rack.buses[1].enabled = false;
        rack.buses[2].slots[0].enabled = false;
        assert_eq!(rack.total_latency_samples(48_000.0), 0);
    }

    #[test]
    fn pdc_debouncer_settles_and_suppresses_jitter() {
        let mut pdc = PdcDebouncer::default();
        pdc.reset_reported(48_000.0, 100);
        for target in [100, 101, 102, 101, 100, 101] {
            assert_eq!(pdc.update_block(target, 8000), None);
        }
        assert_eq!(pdc.update_block(101, 3999), None);
        assert_eq!(pdc.update_block(101, 1), Some(101));
        assert_eq!(pdc.update_block(101, 12000), None);
        assert_eq!(pdc.update_block(0, 6000), None);
        assert_eq!(pdc.update_block(0, 6000), Some(0));
    }
}
