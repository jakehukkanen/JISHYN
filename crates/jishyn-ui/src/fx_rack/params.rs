//! Parallel Dual-Bus FX, Sub Bus, and FX slot parameters.

use crate::fx_units::params::{
    CurveDynamicsModeParam, CurvePolarityModeParam, DetectorFilterModeParam,
};
use crate::fx_units::{ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam};
use std::sync::Arc;

pub use crate::fx_units::params::MbBandCountParam;
pub use crate::fx_units::{
    DiopserStagesParam, DistortionModeParam, FilterModeParam, FxFilterSlopeParam, PhaserPolesParam,
};
use jishyn_dsp::{
    FxBusTopology, MB_BAND_LEVEL_DEFAULT_NORM, MbDistBandParams, NUM_FX_SLOTS, SubBusParams,
};
use nih_plug::prelude::*;

pub fn bipolar_percentage_param(name: &str, default_val: f32) -> FloatParam {
    FloatParam::new(
        name,
        default_val,
        FloatRange::Linear {
            min: -1.0,
            max: 1.0,
        },
    )
    .with_unit(" %")
    .with_value_to_string(formatters::v2s_f32_percentage(0))
    .with_string_to_value(formatters::s2v_f32_percentage())
}

pub fn fx_level_param(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Linear { min: 0.0, max: 2.0 })
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

pub fn conv_slot_key(bus_idx: usize, slot_idx: usize) -> String {
    format!("{bus_idx}_{slot_idx}")
}

#[derive(Params)]
pub struct FxBusPluginParams {
    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "mute"]
    pub muted: BoolParam,

    #[id = "lvl"]
    pub level: FloatParam,

    #[id = "pan"]
    pub pan: FloatParam,

    #[nested(array, group = "Slots")]
    pub slots: [Box<FxSlotPluginParams>; NUM_FX_SLOTS],
}

impl FxBusPluginParams {
    pub fn new_bus_b() -> Self {
        Self {
            enabled: BoolParam::new("Bus B Enabled", true),
            muted: BoolParam::new("Bus B Mute", false),
            level: fx_level_param("Bus B Level"),
            pan: bipolar_percentage_param("Bus B Pan", 0.0),
            slots: std::array::from_fn(|i| Box::new(FxSlotPluginParams::new_slot(i))),
        }
    }

    pub fn new_bus_c() -> Self {
        Self {
            enabled: BoolParam::new("Bus C Enabled", true),
            muted: BoolParam::new("Bus C Mute", false),
            level: fx_level_param("Bus C Level"),
            pan: bipolar_percentage_param("Bus C Pan", 0.0),
            slots: std::array::from_fn(|i| Box::new(FxSlotPluginParams::new_slot(i))),
        }
    }
}

#[derive(Params)]
pub struct SubBusPluginParams {
    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "cutoff"]
    pub cutoff: FloatParam,

    #[id = "drive"]
    pub drive: FloatParam,

    #[id = "lvl"]
    pub level: FloatParam,
}

impl Default for SubBusPluginParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Sub Bus", false),
            cutoff: FloatParam::new(
                "Sub LP Cutoff",
                2_000.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 2_000.0,
                    factor: FloatRange::skew_factor(-1.8),
                },
            )
            .with_value_to_string(Arc::new(|hz| {
                if jishyn_dsp::sub_cutoff_hz_to_norm(hz) >= 0.995 {
                    "Off".to_string()
                } else if hz >= 1000.0 {
                    format!("{:.2} kHz", hz / 1000.0)
                } else {
                    format!("{:.0} Hz", hz)
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                let t = s.trim();
                if t.eq_ignore_ascii_case("off") || t.eq_ignore_ascii_case("lp off") {
                    Some(2_000.0)
                } else {
                    formatters::s2v_f32_hz_then_khz()(t)
                }
            })),
            drive: FloatParam::new(
                "Sub Drive",
                0.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 24.0,
                },
            )
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),
            level: fx_level_param("Sub Level"),
        }
    }
}

impl SubBusPluginParams {
    pub fn to_dsp(&self) -> SubBusParams {
        SubBusParams {
            enabled: self.enabled.value(),
            lp_cutoff_hz: self.cutoff.value(),
            clip_drive_db: self.drive.value(),
            level: self.level.value(),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxTypeParam {
    #[name = "Empty"]
    Off,
    #[name = "OTT"]
    Ott,
    #[name = "Distortion"]
    Distortion,
    #[name = "Chorus"]
    Chorus,
    #[name = "Delay"]
    Delay,
    #[name = "Reverb"]
    Reverb,
    #[name = "Clipper"]
    JSatClipper,
    #[name = "Filter"]
    Filter,
    #[name = "Phaser"]
    Phaser,
    #[name = "Dispersion"]
    Diopser,
    #[name = "Tube Res."]
    TubeResonator,
    #[name = "Utility"]
    Utility,
    #[name = "Limiter"]
    Limiter,
    #[name = "MB Dist"]
    MultibandDist,
    #[name = "Flanger"]
    Flanger,
    #[name = "Freq Shift"]
    FreqShifter,
    #[name = "Convolution"]
    Convolution,
    #[name = "Talk-Wah"]
    TalkWah,
    #[name = "Color"]
    Color,
    #[name = "Parametric EQ"]
    ParametricEq,
    #[name = "Comp"]
    Comp,
    #[name = "MB Comp"]
    MultibandComp,
}

impl From<jishyn_dsp::FxType> for FxTypeParam {
    fn from(v: jishyn_dsp::FxType) -> Self {
        match v {
            jishyn_dsp::FxType::Off => Self::Off,
            jishyn_dsp::FxType::Ott => Self::Ott,
            jishyn_dsp::FxType::Distortion => Self::Distortion,
            jishyn_dsp::FxType::Chorus => Self::Chorus,
            jishyn_dsp::FxType::Delay => Self::Delay,
            jishyn_dsp::FxType::Reverb => Self::Reverb,
            jishyn_dsp::FxType::JSatClipper => Self::JSatClipper,
            jishyn_dsp::FxType::Filter => Self::Filter,
            jishyn_dsp::FxType::Phaser => Self::Phaser,
            jishyn_dsp::FxType::Diopser => Self::Diopser,
            jishyn_dsp::FxType::TubeResonator => Self::TubeResonator,
            jishyn_dsp::FxType::Utility => Self::Utility,
            jishyn_dsp::FxType::Limiter => Self::Limiter,
            jishyn_dsp::FxType::MultibandDist => Self::MultibandDist,
            jishyn_dsp::FxType::Flanger => Self::Flanger,
            jishyn_dsp::FxType::FreqShifter => Self::FreqShifter,
            jishyn_dsp::FxType::Convolution => Self::Convolution,
            jishyn_dsp::FxType::TalkWah => Self::TalkWah,
            jishyn_dsp::FxType::Comp => Self::Comp,
            jishyn_dsp::FxType::MultibandComp => Self::MultibandComp,
            jishyn_dsp::FxType::Color => Self::Color,
            jishyn_dsp::FxType::ParametricEq => Self::ParametricEq,
        }
    }
}

impl From<FxTypeParam> for jishyn_dsp::FxType {
    fn from(v: FxTypeParam) -> Self {
        match v {
            FxTypeParam::Off => Self::Off,
            FxTypeParam::Ott => Self::Ott,
            FxTypeParam::Distortion => Self::Distortion,
            FxTypeParam::Chorus => Self::Chorus,
            FxTypeParam::Delay => Self::Delay,
            FxTypeParam::Reverb => Self::Reverb,
            FxTypeParam::JSatClipper => Self::JSatClipper,
            FxTypeParam::Filter => Self::Filter,
            FxTypeParam::Phaser => Self::Phaser,
            FxTypeParam::Diopser => Self::Diopser,
            FxTypeParam::TubeResonator => Self::TubeResonator,
            FxTypeParam::Utility => Self::Utility,
            FxTypeParam::Limiter => Self::Limiter,
            FxTypeParam::MultibandDist => Self::MultibandDist,
            FxTypeParam::Flanger => Self::Flanger,
            FxTypeParam::FreqShifter => Self::FreqShifter,
            FxTypeParam::Convolution => Self::Convolution,
            FxTypeParam::TalkWah => Self::TalkWah,
            FxTypeParam::Comp => Self::Comp,
            FxTypeParam::MultibandComp => Self::MultibandComp,
            FxTypeParam::Color => Self::Color,
            FxTypeParam::ParametricEq => Self::ParametricEq,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxBusTopologyParam {
    #[name = "Parallel (A | B | C)"]
    Parallel,
    #[name = "Serial (A -> B | C)"]
    Serial,
    #[name = "Serial All (A -> B -> C)"]
    SerialAll,
    #[name = "A+B -> C"]
    ABToC,
    #[name = "A -> C | B"]
    AToC,
    #[name = "A | B -> C"]
    BToC,
}

impl From<FxBusTopologyParam> for FxBusTopology {
    fn from(v: FxBusTopologyParam) -> Self {
        match v {
            FxBusTopologyParam::Parallel => Self::Parallel,
            FxBusTopologyParam::Serial => Self::Serial,
            FxBusTopologyParam::SerialAll => Self::SerialAll,
            FxBusTopologyParam::ABToC => Self::ABToC,
            FxBusTopologyParam::AToC => Self::AToC,
            FxBusTopologyParam::BToC => Self::BToC,
        }
    }
}

impl From<FxBusTopology> for FxBusTopologyParam {
    fn from(v: FxBusTopology) -> Self {
        match v {
            FxBusTopology::Parallel => Self::Parallel,
            FxBusTopology::Serial => Self::Serial,
            FxBusTopology::SerialAll => Self::SerialAll,
            FxBusTopology::ABToC => Self::ABToC,
            FxBusTopology::AToC => Self::AToC,
            FxBusTopology::BToC => Self::BToC,
        }
    }
}

#[derive(Params)]
pub struct FxMbBandPluginParams {
    #[id = "mb_en"]
    pub enabled: BoolParam,
    #[id = "mb_solo"]
    pub solo: BoolParam,
    #[id = "mb_m"]
    pub mode: EnumParam<DistortionModeParam>,
    #[id = "mb_drv"]
    pub drive: FloatParam,
    #[id = "mb_bias"]
    pub bias: FloatParam,
    #[id = "mb_lvl"]
    pub level: FloatParam,
    #[id = "mb_mix"]
    pub mix: FloatParam,
}

impl FxMbBandPluginParams {
    pub fn new_band(_band_idx: usize) -> Self {
        Self {
            enabled: BoolParam::new("Band Enabled", true),
            solo: BoolParam::new("Band Solo", false),
            mode: EnumParam::new("Band Mode", DistortionModeParam::ClassicA),
            drive: FloatParam::new(
                "Band Drive",
                0.30,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            bias: FloatParam::new("Band Bias", 0.50, FloatRange::Linear { min: 0.0, max: 1.0 }),
            level: FloatParam::new(
                "Band Level",
                MB_BAND_LEVEL_DEFAULT_NORM,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            mix: FloatParam::new("Band Mix", 1.00, FloatRange::Linear { min: 0.0, max: 1.0 }),
        }
    }

    #[inline]
    pub fn param_at(&self, idx: usize) -> &FloatParam {
        match idx {
            0 => &self.drive,
            1 => &self.bias,
            2 => &self.level,
            _ => &self.mix,
        }
    }

    #[inline]
    pub fn to_dsp(&self) -> MbDistBandParams {
        MbDistBandParams {
            mode: self.mode.value().into(),
            enabled: self.enabled.value(),
            solo: self.solo.value(),
            drive: self.drive.value(),
            bias: self.bias.value(),
            level: self.level.value(),
            mix: self.mix.value(),
        }
    }
}

#[derive(Params)]
pub struct FxSlotPluginParams {
    #[id = "fx_en"]
    pub enabled: BoolParam,
    #[id = "fx_type"]
    pub fx_type: EnumParam<FxTypeParam>,
    #[id = "fx_stack"]
    pub stack: IntParam,
    #[id = "fx_p1"]
    pub p1: FloatParam,
    #[id = "fx_p2"]
    pub p2: FloatParam,
    #[id = "fx_p3"]
    pub p3: FloatParam,
    #[id = "fx_p4"]
    pub p4: FloatParam,
    #[id = "fx_p5"]
    pub p5: FloatParam,
    #[id = "fx_p6"]
    pub p6: FloatParam,
    #[id = "fx_p7"]
    pub p7: FloatParam,
    #[id = "fx_p8"]
    pub p8: FloatParam,
    #[id = "fx_p9"]
    pub p9: FloatParam,
    #[id = "fx_p10"]
    pub p10: FloatParam,
    #[id = "fx_p11"]
    pub p11: FloatParam,
    #[id = "fx_p12"]
    pub p12: FloatParam,
    #[id = "fx_p13"]
    pub p13: FloatParam,
    #[id = "mbc_n"]
    pub mbc_n: EnumParam<MbBandCountParam>,
    #[id = "cmp_m"]
    pub comp_mode: EnumParam<CurveDynamicsModeParam>,
    #[id = "cmp_p"]
    pub comp_polarity: EnumParam<CurvePolarityModeParam>,
    #[id = "cmp_dc"]
    pub comp_dc_block: BoolParam,
    #[id = "cmp_scf"]
    pub comp_sc_filter: EnumParam<DetectorFilterModeParam>,
    #[id = "fx_clr_mode"]
    pub color_mode: EnumParam<ColorModeParam>,
    #[id = "fx_clr_res"]
    pub color_res: EnumParam<ColorResParam>,
    #[id = "fx_clr_midi"]
    pub color_midi: EnumParam<ColorMidiModeParam>,
    #[id = "fx_clr_key"]
    pub color_key: EnumParam<ColorRootKeyParam>,
    #[id = "fx_clr_gmute"]
    pub color_gate_mute: BoolParam,
    #[id = "fx_clr_fsnap"]
    pub color_formant_snap: BoolParam,
    #[id = "fx_clr_act"]
    pub color_active_mask: IntParam,
    #[id = "fx_clr_sup"]
    pub color_suppress_mask: IntParam,
    #[id = "fx_rev_frz"]
    pub reverb_freeze: BoolParam,
    #[id = "fx_flt_m"]
    pub filter_mode: EnumParam<FilterModeParam>,
    #[id = "fx_flt_s"]
    pub filter_slope: EnumParam<FxFilterSlopeParam>,
    #[id = "fx_diop_s"]
    pub diopser_stages: EnumParam<DiopserStagesParam>,
    #[id = "fx_ph_poles"]
    pub phaser_poles: EnumParam<PhaserPolesParam>,
    #[id = "fx_ph_inv"]
    pub phaser_invert: BoolParam,
    #[id = "fx_tr_flt"]
    pub tube_res_filter_enabled: BoolParam,
    #[id = "fx_tr_dirty"]
    pub tube_res_dirty_lfo: BoolParam,
    #[id = "fx_util_inv_l"]
    pub utility_inv_l: BoolParam,
    #[id = "fx_util_inv_r"]
    pub utility_inv_r: BoolParam,
    #[id = "fx_lim_tp"]
    pub limiter_true_peak: BoolParam,
    #[id = "fx_lim_dc"]
    pub limiter_dc_block: BoolParam,
    #[id = "fx_clip_pcm"]
    pub clipper_pcm: BoolParam,
    #[id = "fx_clip_dc"]
    pub clipper_dc_block: BoolParam,
    #[id = "fx_dist_m"]
    pub distortion_mode: EnumParam<DistortionModeParam>,
    #[id = "fx_ch_sync"]
    pub chorus_sync: BoolParam,
    #[id = "fx_tw_brt"]
    pub talk_wah_bright: BoolParam,
    #[id = "fx_fs_kt"]
    pub freq_shift_keytrack: BoolParam,
    #[id = "fx_fs_lo"]
    pub freq_shift_low: BoolParam,
    #[id = "fx_fs_mid"]
    pub freq_shift_mid: BoolParam,
    #[id = "fx_fs_hi"]
    pub freq_shift_high: BoolParam,
    #[id = "fx_conv_rev"]
    pub conv_reverse: BoolParam,
    #[id = "fx_conv_norm"]
    pub conv_normalize: BoolParam,
    #[nested(array, group = "MB Bands")]
    pub mb_bands: [Box<FxMbBandPluginParams>; 3],
}

impl FxSlotPluginParams {
    pub fn new_slot(slot_idx: usize) -> Self {
        let init = jishyn_dsp::FxSlotParams::init_patch_slot(slot_idx);
        Self {
            enabled: BoolParam::new("Enabled", init.enabled),
            fx_type: EnumParam::new("Type", FxTypeParam::from(init.fx_type)),
            stack: IntParam::new(
                "Stack",
                init.stack as i32,
                IntRange::Linear {
                    min: 1,
                    max: jishyn_dsp::MAX_FX_STACK as i32,
                },
            ),
            p1: FloatParam::new(
                "Param 1",
                init.params[0],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p2: FloatParam::new(
                "Param 2",
                init.params[1],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p3: FloatParam::new(
                "Param 3",
                init.params[2],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p4: FloatParam::new(
                "Param 4",
                init.params[3],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p5: FloatParam::new(
                "Param 5",
                init.eq_params[0],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p6: FloatParam::new(
                "Param 6",
                init.eq_params[1],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p7: FloatParam::new(
                "Param 7",
                init.eq_params[2],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p8: FloatParam::new(
                "Param 8",
                init.eq_params[3],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p9: FloatParam::new(
                "Param 9",
                init.extra_params[0],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p10: FloatParam::new(
                "Param 10",
                init.extra_params[1],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p11: FloatParam::new(
                "Param 11",
                init.extra_params[2],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p12: FloatParam::new(
                "Param 12",
                init.extra_params[3],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            p13: FloatParam::new("Param 13", 0.5, FloatRange::Linear { min: 0., max: 1. }),
            mbc_n: EnumParam::new("Band Count", MbBandCountParam::Three),
            comp_mode: EnumParam::new("Comp Mode", CurveDynamicsModeParam::Comp),
            comp_polarity: EnumParam::new("Comp Polarity", CurvePolarityModeParam::Sym),
            comp_dc_block: BoolParam::new("Comp DC Block", true),
            comp_sc_filter: EnumParam::new("Comp SC Filter", DetectorFilterModeParam::Off),
            color_mode: EnumParam::new("Color Mode", ColorModeParam::Remap),
            color_res: EnumParam::new("Color Res", ColorResParam::High),
            color_midi: EnumParam::new("Color Midi", ColorMidiModeParam::Off),
            color_key: EnumParam::new("Color Key", ColorRootKeyParam::C),
            color_gate_mute: BoolParam::new("Color Gate Mute", true),
            color_formant_snap: BoolParam::new("Color Formant Snap", false),
            color_active_mask: IntParam::new(
                "Color Active Mask",
                1453,
                IntRange::Linear { min: 0, max: 4095 },
            ),
            color_suppress_mask: IntParam::new(
                "Color Suppress Mask",
                0,
                IntRange::Linear { min: 0, max: 4095 },
            ),
            reverb_freeze: BoolParam::new("Reverb Freeze", init.reverb_freeze),
            filter_mode: EnumParam::new("Filter Mode", FilterModeParam::Lp),
            filter_slope: EnumParam::new("Filter Slope", FxFilterSlopeParam::Db12),
            diopser_stages: EnumParam::new("Dispersion Stages", DiopserStagesParam::S32),
            phaser_invert: BoolParam::new("Phaser Invert", false),
            phaser_poles: EnumParam::new("Phaser Poles", PhaserPolesParam::P6),
            tube_res_filter_enabled: BoolParam::new(
                "Tube Res. Filter",
                init.tube_res_filter_enabled,
            ),
            tube_res_dirty_lfo: BoolParam::new("Tube Res. Dirty LFO", init.tube_res_dirty_lfo),
            utility_inv_l: BoolParam::new("Utility Inv L", init.utility_inv_l),
            utility_inv_r: BoolParam::new("Utility Inv R", init.utility_inv_r),
            limiter_true_peak: BoolParam::new("Limiter True Peak", init.limiter_true_peak),
            limiter_dc_block: BoolParam::new("Limiter DC Block", init.limiter_dc_block),
            clipper_pcm: BoolParam::new("Clipper PCM", init.clipper_pcm),
            clipper_dc_block: BoolParam::new("Clipper DC Block", init.clipper_dc_block),
            distortion_mode: EnumParam::new("Distortion Mode", DistortionModeParam::ClassicA),
            chorus_sync: BoolParam::new("Chorus BPM Sync", init.chorus_sync),
            talk_wah_bright: BoolParam::new("Talk-Wah Bright", init.talk_wah_bright),
            freq_shift_keytrack: BoolParam::new("Freq Shift Keytrack", init.freq_shift_keytrack),
            freq_shift_low: BoolParam::new("Freq Shift Low Band", init.freq_shift_bands[0]),
            freq_shift_mid: BoolParam::new("Freq Shift Mid Band", init.freq_shift_bands[1]),
            freq_shift_high: BoolParam::new("Freq Shift High Band", init.freq_shift_bands[2]),
            conv_reverse: BoolParam::new("Convolution Reverse", init.conv_reverse),
            conv_normalize: BoolParam::new("Convolution Normalize", init.conv_normalize),
            mb_bands: std::array::from_fn(|b| Box::new(FxMbBandPluginParams::new_band(b))),
        }
    }

    pub fn params_array(&self) -> [&FloatParam; 4] {
        [&self.p1, &self.p2, &self.p3, &self.p4]
    }

    pub fn eq_params_array(&self) -> [&FloatParam; 4] {
        [&self.p5, &self.p6, &self.p7, &self.p8]
    }

    pub fn extra_params_array(&self) -> [&FloatParam; 4] {
        [&self.p9, &self.p10, &self.p11, &self.p12]
    }

    pub fn param_at(&self, idx: usize) -> &FloatParam {
        match idx {
            0 => &self.p1,
            1 => &self.p2,
            2 => &self.p3,
            3 => &self.p4,
            4 => &self.p5,
            5 => &self.p6,
            6 => &self.p7,
            7 => &self.p8,
            8 => &self.p9,
            9 => &self.p10,
            10 => &self.p11,
            12 => &self.p13,
            _ => &self.p12,
        }
    }

    pub fn to_dsp(&self) -> jishyn_dsp::FxSlotParams {
        jishyn_dsp::FxSlotParams {
            fx_type: self.fx_type.value().into(),
            enabled: self.enabled.value(),
            stack: self.stack.value().clamp(1, 4) as u8,
            params: [
                self.p1.value(),
                self.p2.value(),
                self.p3.value(),
                self.p4.value(),
            ],
            eq_params: [
                self.p5.value(),
                self.p6.value(),
                self.p7.value(),
                self.p8.value(),
            ],
            extra_params: [
                self.p9.value(),
                self.p10.value(),
                self.p11.value(),
                self.p12.value(),
            ],
            reverb_freeze: self.reverb_freeze.value(),
            filter_mode: self.filter_mode.value().into(),
            filter_slope: self.filter_slope.value().into(),
            diopser_stages: self.diopser_stages.value().to_index(),
            phaser_invert: self.phaser_invert.value(),
            phaser_poles: self.phaser_poles.value().to_index(),
            tube_res_filter_enabled: self.tube_res_filter_enabled.value(),
            tube_res_dirty_lfo: self.tube_res_dirty_lfo.value(),
            utility_inv_l: self.utility_inv_l.value(),
            utility_inv_r: self.utility_inv_r.value(),
            limiter_true_peak: self.limiter_true_peak.value(),
            limiter_dc_block: self.limiter_dc_block.value(),
            clipper_pcm: self.clipper_pcm.value(),
            clipper_dc_block: self.clipper_dc_block.value(),
            distortion_mode: self.distortion_mode.value().into(),
            chorus_sync: self.chorus_sync.value(),
            talk_wah_bright: self.talk_wah_bright.value(),
            eq_phase: jishyn_dsp::EqPhaseMode::ZeroLatency,
            mbc_band_count: self.mbc_n.value().into(),
            mbc_latency: 0,
            comp_mode: self.comp_mode.value().into(),
            comp_polarity: self.comp_polarity.value().into(),
            comp_dc_block: self.comp_dc_block.value(),
            comp_sc_filter: self.comp_sc_filter.value().into(),
            color_mode: self.color_mode.value().into(),
            color_resolution: self.color_res.value().into(),
            color_midi_mode: self.color_midi.value().into(),
            color_gate_mute: self.color_gate_mute.value(),
            color_formant_snap: self.color_formant_snap.value(),
            color_active_mask: self.color_active_mask.value() as u16,
            color_suppress_mask: self.color_suppress_mask.value() as u16,
            color_out_gain: 10_f32.powf((self.p13.value() - 0.5) * 2.4),
            freq_shift_keytrack: self.freq_shift_keytrack.value(),
            freq_shift_bands: [
                self.freq_shift_low.value(),
                self.freq_shift_mid.value(),
                self.freq_shift_high.value(),
            ],
            conv_reverse: self.conv_reverse.value(),
            conv_normalize: self.conv_normalize.value(),
            mb_bands: [
                self.mb_bands[0].to_dsp(),
                self.mb_bands[1].to_dsp(),
                self.mb_bands[2].to_dsp(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_units::assert_all_params_text_roundtrip;
    #[test]
    fn rack_parameter_text_roundtrips() {
        assert_all_params_text_roundtrip(&FxSlotPluginParams::new_slot(0));
        assert_all_params_text_roundtrip(&FxBusPluginParams::new_bus_b());
        assert_all_params_text_roundtrip(&FxBusPluginParams::new_bus_c());
    }

    #[test]
    fn color_slot_maps_defaults_and_masks() {
        let mut p = FxSlotPluginParams::new_slot(0);
        p.fx_type = EnumParam::new("Type", FxTypeParam::Color);
        assert_eq!(p.fx_type.value() as usize, 18);
        let slot = p.to_dsp();
        assert_eq!(slot.color_resolution, jishyn_dsp::ColorResolution::High);
        assert_eq!(slot.color_active_mask, 1453);
        assert_eq!(slot.color_suppress_mask, 0);
        assert_eq!(slot.color_out_gain, 1.);
        assert_eq!(p.param_at(12).value(), 0.5);
        assert!(slot.color_gate_mute && !slot.color_formant_snap);
        let notes = jishyn_dsp::notes_from_masks(3, 2);
        use jishyn_dsp::PitchClassState::*;
        assert_eq!(&notes[..3], &[Active, Suppress, Remap]);
    }
}
