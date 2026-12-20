//! Oscillator, wavetable, noise, filter, insert, and routing parameters.

use std::sync::Arc;

use jishyn_dsp::{
    DirectDest, FactoryWavetable, FilterBusDest, FilterParams, FilterRouting, FilterSlope,
    InsertMode, InsertParams, InsertPosition, NoiseParams, NoiseType, OscParams, OscPitchMode,
    RoutingParams, UnisonRange, UnisonStack, WarpMode,
};
pub use jishyn_ui::fx_units::FilterModeParam;
use nih_plug::prelude::*;

use super::{bipolar_percentage_param, percentage_param};

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitchModeParam {
    #[name = "Semitones"]
    Semitones,
    #[name = "Ratio"]
    Ratio,
}

impl From<PitchModeParam> for OscPitchMode {
    fn from(val: PitchModeParam) -> Self {
        match val {
            PitchModeParam::Semitones => OscPitchMode::Semitones,
            PitchModeParam::Ratio => OscPitchMode::Ratio,
        }
    }
}

impl From<OscPitchMode> for PitchModeParam {
    fn from(val: OscPitchMode) -> Self {
        match val {
            OscPitchMode::Semitones => PitchModeParam::Semitones,
            OscPitchMode::Ratio => PitchModeParam::Ratio,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnisonStackParam {
    #[name = "Linear"]
    Linear,
    #[name = "Exp"]
    Exp,
    #[name = "Center"]
    Center,
    #[name = "Super"]
    Super,
    #[name = "Octave"]
    Octave,
    #[name = "Sub Oct"]
    SubOct,
    #[name = "Power"]
    Power,
    #[name = "Major"]
    Major,
    #[name = "Minor"]
    Minor,
    #[name = "Maj7"]
    Maj7,
    #[name = "Min7"]
    Min7,
    #[name = "Harmonic"]
    Harmonic,
    #[name = "Odd Harm"]
    OddHarm,
}

impl From<UnisonStackParam> for UnisonStack {
    fn from(val: UnisonStackParam) -> Self {
        match val {
            UnisonStackParam::Linear => UnisonStack::Linear,
            UnisonStackParam::Exp => UnisonStack::Exp,
            UnisonStackParam::Center => UnisonStack::Center,
            UnisonStackParam::Super => UnisonStack::Super,
            UnisonStackParam::Octave => UnisonStack::Octave,
            UnisonStackParam::SubOct => UnisonStack::SubOct,
            UnisonStackParam::Power => UnisonStack::Power,
            UnisonStackParam::Major => UnisonStack::Major,
            UnisonStackParam::Minor => UnisonStack::Minor,
            UnisonStackParam::Maj7 => UnisonStack::Maj7,
            UnisonStackParam::Min7 => UnisonStack::Min7,
            UnisonStackParam::Harmonic => UnisonStack::Harmonic,
            UnisonStackParam::OddHarm => UnisonStack::OddHarm,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnisonRangeParam {
    #[name = "1 st"]
    Fine,
    #[name = "24 st"]
    Wide,
}

impl From<UnisonRangeParam> for UnisonRange {
    fn from(val: UnisonRangeParam) -> Self {
        match val {
            UnisonRangeParam::Fine => UnisonRange::Fine,
            UnisonRangeParam::Wide => UnisonRange::Wide,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavetableChoice {
    #[name = "Basic Shapes"]
    BasicShapes,
    #[name = "Basic Shapes Interp"]
    BasicShapesInterp,
    #[name = "Digital Formant"]
    DigitalFormant,
    #[name = "Harmonic Sync"]
    HarmonicSync,
    #[name = "Aggressive PWM"]
    AggressivePwm,
    #[name = "Custom .WAV"]
    Custom,
}

impl WavetableChoice {
    #[inline]
    pub fn factory_preset(self) -> Option<FactoryWavetable> {
        match self {
            Self::BasicShapes => Some(FactoryWavetable::BasicShapes),
            Self::BasicShapesInterp => Some(FactoryWavetable::BasicShapesInterp),
            Self::DigitalFormant => Some(FactoryWavetable::DigitalFormant),
            Self::HarmonicSync => Some(FactoryWavetable::HarmonicSync),
            Self::AggressivePwm => Some(FactoryWavetable::AggressivePwm),
            Self::Custom => None,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpModeParam {
    #[name = "Off"]
    None,
    #[name = "B-"]
    BendMinus,
    #[name = "B+"]
    BendPlus,
    #[name = "SP"]
    Spectrum,
    #[name = "FM 1"]
    Fm1,
    #[name = "FM 2"]
    Fm2,
    #[name = "FM 3"]
    Fm3,
    #[name = "FM 4"]
    Fm4,
    #[name = "RM 1"]
    Rm1,
    #[name = "RM 2"]
    Rm2,
    #[name = "RM 3"]
    Rm3,
    #[name = "RM 4"]
    Rm4,
    #[name = "Soft Clip"]
    SoftClip,
    #[name = "Hard Clip"]
    HardClip,
    #[name = "Tube"]
    Tube,
    #[name = "Diode"]
    Diode,
    #[name = "Linear Fold"]
    LinearFold,
    #[name = "Sine Fold"]
    SineFold,
    #[name = "Bitcrush"]
    Bitcrush,
    #[name = "FM Noise"]
    FmNoise,
    #[name = "RM Noise"]
    RmNoise,
}

impl From<WarpModeParam> for WarpMode {
    fn from(val: WarpModeParam) -> Self {
        match val {
            WarpModeParam::None => WarpMode::None,
            WarpModeParam::BendMinus => WarpMode::BendMinus,
            WarpModeParam::BendPlus => WarpMode::BendPlus,
            WarpModeParam::Spectrum => WarpMode::Spectrum,
            WarpModeParam::Fm1 => WarpMode::Fm1,
            WarpModeParam::Fm2 => WarpMode::Fm2,
            WarpModeParam::Fm3 => WarpMode::Fm3,
            WarpModeParam::Fm4 => WarpMode::Fm4,
            WarpModeParam::Rm1 => WarpMode::Rm1,
            WarpModeParam::Rm2 => WarpMode::Rm2,
            WarpModeParam::Rm3 => WarpMode::Rm3,
            WarpModeParam::Rm4 => WarpMode::Rm4,
            WarpModeParam::SoftClip => WarpMode::SoftClip,
            WarpModeParam::HardClip => WarpMode::HardClip,
            WarpModeParam::Tube => WarpMode::Tube,
            WarpModeParam::Diode => WarpMode::Diode,
            WarpModeParam::LinearFold => WarpMode::LinearFold,
            WarpModeParam::SineFold => WarpMode::SineFold,
            WarpModeParam::FmNoise => WarpMode::FmNoise,
            WarpModeParam::RmNoise => WarpMode::RmNoise,
            WarpModeParam::Bitcrush => WarpMode::Bitcrush,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseTypeParam {
    #[name = "White"]
    White,
    #[name = "Pink"]
    Pink,
    #[name = "Brown"]
    Brown,
}

impl From<NoiseTypeParam> for NoiseType {
    fn from(val: NoiseTypeParam) -> Self {
        match val {
            NoiseTypeParam::White => NoiseType::White,
            NoiseTypeParam::Pink => NoiseType::Pink,
            NoiseTypeParam::Brown => NoiseType::Brown,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterSlopeParam {
    #[name = "6 dB"]
    Db6,
    #[name = "12 dB"]
    Db12,
    #[name = "24 dB"]
    Db24,
    #[name = "36 dB"]
    Db36,
    #[name = "48 dB"]
    Db48,
}

impl From<FilterSlopeParam> for FilterSlope {
    fn from(val: FilterSlopeParam) -> Self {
        match val {
            FilterSlopeParam::Db6 => FilterSlope::Db6,
            FilterSlopeParam::Db12 => FilterSlope::Db12,
            FilterSlopeParam::Db24 => FilterSlope::Db24,
            FilterSlopeParam::Db36 => FilterSlope::Db36,
            FilterSlopeParam::Db48 => FilterSlope::Db48,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterRoutingParam {
    #[name = "Serial (F1->F2)"]
    Serial,
    #[name = "Parallel (F1+F2)"]
    Parallel,
}

impl From<FilterRoutingParam> for FilterRouting {
    fn from(val: FilterRoutingParam) -> Self {
        match val {
            FilterRoutingParam::Serial => FilterRouting::Serial,
            FilterRoutingParam::Parallel => FilterRouting::Parallel,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertModeParam {
    #[name = "Off"]
    Off,
    #[name = "Tube"]
    Tube,
    #[name = "Mech"]
    Mech,
    #[name = "T -> M"]
    TubeToMech,
    #[name = "M -> T"]
    MechToTube,
    #[name = "Sine"]
    SineShaper,
    #[name = "Parabolic"]
    Parabolic,
    #[name = "Soft Clip"]
    SoftClip,
    #[name = "Crush"]
    Bitcrush,
    #[name = "Classic A"]
    ClassicA,
    #[name = "Classic B"]
    ClassicB,
    #[name = "Classic C"]
    ClassicC,
    #[name = "Diode A"]
    DiodeA,
    #[name = "Diode B"]
    DiodeB,
    #[name = "Lin Fold"]
    LinearFold,
    #[name = "Sin Fold"]
    SineFold,
    #[name = "Hard Clip"]
    HardClip,
    #[name = "Half Rect"]
    HalfRectify,
    #[name = "Full Rect"]
    FullRectify,
    #[name = "Freq Shift"]
    FreqShifter,
}

impl From<InsertModeParam> for InsertMode {
    fn from(val: InsertModeParam) -> Self {
        match val {
            InsertModeParam::Off => InsertMode::Off,
            InsertModeParam::Tube => InsertMode::Tube,
            InsertModeParam::Mech => InsertMode::Mech,
            InsertModeParam::TubeToMech => InsertMode::TubeToMech,
            InsertModeParam::MechToTube => InsertMode::MechToTube,
            InsertModeParam::SineShaper => InsertMode::SineShaper,
            InsertModeParam::Parabolic => InsertMode::Parabolic,
            InsertModeParam::SoftClip => InsertMode::SoftClip,
            InsertModeParam::Bitcrush => InsertMode::Bitcrush,
            InsertModeParam::ClassicA => InsertMode::ClassicA,
            InsertModeParam::ClassicB => InsertMode::ClassicB,
            InsertModeParam::ClassicC => InsertMode::ClassicC,
            InsertModeParam::DiodeA => InsertMode::DiodeA,
            InsertModeParam::DiodeB => InsertMode::DiodeB,
            InsertModeParam::LinearFold => InsertMode::LinearFold,
            InsertModeParam::SineFold => InsertMode::SineFold,
            InsertModeParam::HardClip => InsertMode::HardClip,
            InsertModeParam::HalfRectify => InsertMode::HalfRectify,
            InsertModeParam::FullRectify => InsertMode::FullRectify,
            InsertModeParam::FreqShifter => InsertMode::FreqShifter,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPosParam {
    #[name = "| F1"]
    PreFilter,
    #[name = "F1 | F2"]
    BetweenFilters,
    #[name = "| F2"]
    PostFilter,
}

impl From<InsertPosParam> for InsertPosition {
    fn from(val: InsertPosParam) -> Self {
        match val {
            InsertPosParam::PreFilter => InsertPosition::PreFilter,
            InsertPosParam::BetweenFilters => InsertPosition::BetweenFilters,
            InsertPosParam::PostFilter => InsertPosition::PostFilter,
        }
    }
}

#[derive(Params)]
pub struct NoisePluginParams {
    #[id = "noise_enabled"]
    pub enabled: BoolParam,

    #[id = "noise_type"]
    pub noise_type: EnumParam<NoiseTypeParam>,

    #[id = "noise_color"]
    pub color: FloatParam,

    #[id = "noise_stereo"]
    pub stereo: FloatParam,

    #[id = "noise_pan"]
    pub pan: FloatParam,
    #[id = "noise_kt"]
    pub keytrack: BoolParam,
    #[id = "noise_level"]
    pub level: FloatParam,
}

impl Default for NoisePluginParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Noise Enabled", false),
            noise_type: EnumParam::new("Noise Type", NoiseTypeParam::White),
            color: bipolar_percentage_param("Noise Color", 0.0),
            pan: bipolar_percentage_param("Noise Pan", 0.0),
            keytrack: BoolParam::new("Noise Keytrack", false),
            stereo: percentage_param("Noise Stereo", 0.0),
            level: percentage_param("Noise Level", 0.5),
        }
    }
}

impl NoisePluginParams {
    pub fn to_dsp(&self) -> NoiseParams {
        NoiseParams {
            enabled: self.enabled.value(),
            noise_type: self.noise_type.value().into(),
            pan: self.pan.value(),
            keytrack: self.keytrack.value(),
            color: self.color.value(),
            stereo: self.stereo.value(),
            level: self.level.value(),
        }
    }
}

#[derive(Params)]
pub struct FilterPluginParams {
    #[id = "flt_enabled"]
    pub enabled: BoolParam,

    #[id = "flt_mode"]
    pub mode: EnumParam<FilterModeParam>,

    #[id = "flt_slope"]
    pub slope: EnumParam<FilterSlopeParam>,

    #[id = "flt_cutoff"]
    pub cutoff: FloatParam,

    #[id = "flt_res"]
    pub resonance: FloatParam,

    #[id = "flt_drive"]
    pub drive: FloatParam,

    #[id = "flt_keytrack"]
    pub keytrack: FloatParam,

    #[id = "flt_aux"]
    pub aux: FloatParam,
    #[id = "flt_mix"]
    pub mix: FloatParam,
}

impl FilterPluginParams {
    pub(crate) fn new(idx: usize) -> Self {
        let default_cutoff = if idx == 0 { 20_000.0 } else { 2_000.0 };
        Self {
            enabled: BoolParam::new("Filter Enabled", false),
            mode: EnumParam::new("Filter Mode", FilterModeParam::Lp),
            slope: EnumParam::new("Filter Slope", FilterSlopeParam::Db12),
            cutoff: FloatParam::new(
                "Cutoff",
                default_cutoff,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20_000.0,
                    factor: FloatRange::skew_factor(-2.2),
                },
            )
            .with_value_to_string(formatters::v2s_f32_hz_then_khz(0))
            .with_string_to_value(formatters::s2v_f32_hz_then_khz()),
            resonance: percentage_param("Resonance", 0.0),
            drive: percentage_param("Drive", 0.0),
            keytrack: percentage_param("Keytrack", 0.0),
            aux: percentage_param("Aux", 0.5),
            mix: percentage_param("Mix", 1.),
        }
    }

    pub fn to_dsp(&self) -> FilterParams {
        FilterParams {
            enabled: self.enabled.value(),
            mode: self.mode.value().into(),
            slope: self.slope.value().into(),
            cutoff_hz: self.cutoff.value(),
            resonance: self.resonance.value(),
            drive: self.drive.value(),
            keytrack: self.keytrack.value(),
            aux: self.aux.value(),
            mix: self.mix.value(),
        }
    }
}

#[derive(Params)]
pub struct InsertSlotPluginParams {
    #[id = "ins_enabled"]
    pub enabled: BoolParam,

    #[id = "ins_mode"]
    pub mode: EnumParam<InsertModeParam>,

    #[id = "ins_pos"]
    pub position: EnumParam<InsertPosParam>,

    #[id = "ins_drive"]
    pub drive: FloatParam,

    #[id = "ins_mix"]
    pub mix: FloatParam,
}

impl InsertSlotPluginParams {
    pub(crate) fn new(idx: usize) -> Self {
        let default_pos = if idx == 0 {
            InsertPosParam::BetweenFilters
        } else {
            InsertPosParam::PostFilter
        };
        Self {
            enabled: BoolParam::new("Insert Enabled", false),
            mode: EnumParam::new("Insert Mode", InsertModeParam::ClassicA),
            position: EnumParam::new("Insert Position", default_pos),
            drive: percentage_param("Insert Drive", 0.25),
            mix: percentage_param("Insert Mix", 1.0),
        }
    }

    pub fn to_dsp(&self) -> InsertParams {
        InsertParams {
            enabled: self.enabled.value(),
            mode: self.mode.value().into(),
            position: self.position.value().into(),
            drive: self.drive.value(),
            mix: self.mix.value(),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectRouteParam {
    #[name = "Off"]
    Off,
    #[name = "Bus A"]
    BusA,
    #[name = "Bus B"]
    BusB,
    #[name = "Bus C"]
    Sub,
    #[name = "Direct Out"]
    DirectOut,
}

impl From<DirectRouteParam> for DirectDest {
    fn from(v: DirectRouteParam) -> Self {
        match v {
            DirectRouteParam::Off => Self::Off,
            DirectRouteParam::BusA => Self::BusA,
            DirectRouteParam::BusB => Self::BusB,
            DirectRouteParam::Sub => Self::Sub,
            DirectRouteParam::DirectOut => Self::DirectOut,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterBusParam {
    #[name = "Bus A"]
    BusA,
    #[name = "Bus B"]
    BusB,
    #[name = "A+B"]
    Both,
    #[name = "Bus C"]
    Sub,
    #[name = "A+C"]
    AC,
    #[name = "B+C"]
    BC,
    #[name = "A+B+C"]
    All,
}

impl From<FilterBusParam> for FilterBusDest {
    fn from(v: FilterBusParam) -> Self {
        match v {
            FilterBusParam::BusA => Self::BusA,
            FilterBusParam::BusB => Self::BusB,
            FilterBusParam::Both => Self::Both,
            FilterBusParam::Sub => Self::Sub,
            FilterBusParam::AC => Self::AC,
            FilterBusParam::BC => Self::BC,
            FilterBusParam::All => Self::All,
        }
    }
}

#[derive(Params)]
pub struct RoutingPluginParams {
    #[id = "osc1_flt_bal"]
    pub osc1_flt_bal: FloatParam,

    #[id = "osc2_flt_bal"]
    pub osc2_flt_bal: FloatParam,

    #[id = "osc3_flt_bal"]
    pub osc3_flt_bal: FloatParam,

    #[id = "osc4_flt_bal"]
    pub osc4_flt_bal: FloatParam,

    #[id = "noise_flt_bal"]
    pub noise_flt_bal: FloatParam,

    #[id = "osc1_direct"]
    pub osc1_direct: EnumParam<DirectRouteParam>,

    #[id = "osc2_direct"]
    pub osc2_direct: EnumParam<DirectRouteParam>,

    #[id = "osc3_direct"]
    pub osc3_direct: EnumParam<DirectRouteParam>,

    #[id = "osc4_direct"]
    pub osc4_direct: EnumParam<DirectRouteParam>,

    #[id = "noise_direct"]
    pub noise_direct: EnumParam<DirectRouteParam>,

    #[id = "f1_out_bus"]
    pub f1_out_bus: EnumParam<FilterBusParam>,

    #[id = "f2_out_bus"]
    pub f2_out_bus: EnumParam<FilterBusParam>,

    #[id = "flt_routing"]
    pub filter_routing: EnumParam<FilterRoutingParam>,

    #[id = "flt_mix"]
    pub filter_mix: FloatParam,

    #[nested(array, group = "Inserts")]
    pub inserts: [InsertSlotPluginParams; 2],

    #[id = "fb_amt"]
    pub feedback_amount: FloatParam,
}

impl Default for RoutingPluginParams {
    fn default() -> Self {
        Self {
            osc1_flt_bal: bipolar_percentage_param("OSC 1 Send", -1.0),
            osc2_flt_bal: bipolar_percentage_param("OSC 2 Send", -1.0),
            osc3_flt_bal: bipolar_percentage_param("OSC 3 Send", -1.0),
            osc4_flt_bal: bipolar_percentage_param("OSC 4 Send", -1.0),
            noise_flt_bal: bipolar_percentage_param("Noise Send", -1.0),
            osc1_direct: EnumParam::new("OSC 1 Direct", DirectRouteParam::Off),
            osc2_direct: EnumParam::new("OSC 2 Direct", DirectRouteParam::Off),
            osc3_direct: EnumParam::new("OSC 3 Direct", DirectRouteParam::Off),
            osc4_direct: EnumParam::new("OSC 4 Direct", DirectRouteParam::Off),
            noise_direct: EnumParam::new("Noise Direct", DirectRouteParam::Off),
            f1_out_bus: EnumParam::new("Filter 1 Out", FilterBusParam::BusA),
            f2_out_bus: EnumParam::new("Filter 2 Out", FilterBusParam::BusA),
            filter_routing: EnumParam::new("Filter Routing", FilterRoutingParam::Serial),
            filter_mix: bipolar_percentage_param("Filter Mix", 0.0),
            inserts: [
                InsertSlotPluginParams::new(0),
                InsertSlotPluginParams::new(1),
            ],
            feedback_amount: percentage_param("Feedback", 0.0),
        }
    }
}

impl RoutingPluginParams {
    #[inline]
    pub fn osc_filter_send_param(&self, idx: usize) -> &FloatParam {
        match idx {
            0 => &self.osc1_flt_bal,
            1 => &self.osc2_flt_bal,
            2 => &self.osc3_flt_bal,
            _ => &self.osc4_flt_bal,
        }
    }

    #[inline]
    pub fn osc_direct_param(&self, idx: usize) -> &EnumParam<DirectRouteParam> {
        match idx {
            0 => &self.osc1_direct,
            1 => &self.osc2_direct,
            2 => &self.osc3_direct,
            _ => &self.osc4_direct,
        }
    }

    pub fn to_dsp(&self) -> RoutingParams {
        RoutingParams {
            osc_filter_balance: [
                self.osc1_flt_bal.value(),
                self.osc2_flt_bal.value(),
                self.osc3_flt_bal.value(),
                self.osc4_flt_bal.value(),
            ],
            noise_filter_balance: self.noise_flt_bal.value(),
            osc_direct: [
                self.osc1_direct.value().into(),
                self.osc2_direct.value().into(),
                self.osc3_direct.value().into(),
                self.osc4_direct.value().into(),
            ],
            noise_direct: self.noise_direct.value().into(),
            filter_out_bus: [
                self.f1_out_bus.value().into(),
                self.f2_out_bus.value().into(),
            ],
            filter_routing: self.filter_routing.value().into(),
            filter_mix: self.filter_mix.value(),
            inserts: [self.inserts[0].to_dsp(), self.inserts[1].to_dsp()],
            feedback_amount: self.feedback_amount.value(),
        }
    }
}

#[derive(Params)]
pub struct OscPluginParams {
    #[id = "enabled"]
    pub enabled: BoolParam,

    #[id = "wt_select"]
    pub wt_select: EnumParam<WavetableChoice>,

    #[id = "wt_pos"]
    pub wt_pos: FloatParam,

    #[id = "pitch"]
    pub pitch: FloatParam,

    #[id = "coarse"]
    pub coarse: FloatParam,

    #[id = "pitch_mode"]
    pub pitch_mode: EnumParam<PitchModeParam>,

    #[id = "ratio"]
    pub ratio: FloatParam,

    #[id = "hz_offset"]
    pub hz_offset: FloatParam,

    #[id = "phase"]
    pub phase: FloatParam,

    #[id = "retrig"]
    pub retrig: BoolParam,

    #[id = "warp_mode"]
    pub warp1_mode: EnumParam<WarpModeParam>,

    #[id = "warp_amt"]
    pub warp1_amount: FloatParam,

    #[id = "warp2_mode"]
    pub warp2_mode: EnumParam<WarpModeParam>,

    #[id = "mod_depth"]
    pub warp2_amount: FloatParam,

    #[id = "unison"]
    pub unison: IntParam,

    #[id = "detune"]
    pub detune: FloatParam,

    #[id = "spread"]
    pub spread: FloatParam,

    #[id = "uni_stack"]
    pub uni_stack: EnumParam<UnisonStackParam>,

    #[id = "uni_range"]
    pub uni_range: EnumParam<UnisonRangeParam>,

    #[id = "uni_blend"]
    pub uni_blend: FloatParam,

    #[id = "uni_wt_spread"]
    pub uni_wt_spread: FloatParam,

    #[id = "uni_warp_spread"]
    pub uni_warp_spread: FloatParam,

    #[id = "uni_rand"]
    pub uni_rand: BoolParam,

    #[id = "pan"]
    pub pan: FloatParam,

    #[id = "level"]
    pub level: FloatParam,

    #[id = "keytrack"]
    pub keytrack: BoolParam,
}

impl OscPluginParams {
    pub(crate) fn new(osc_idx: usize) -> Self {
        let default_wt = WavetableChoice::BasicShapes;
        let default_level = if osc_idx == 0 { 0.75 } else { 0.5 };

        Self {
            enabled: BoolParam::new("Enabled", osc_idx == 0),
            wt_select: EnumParam::new("Wavetable", default_wt),
            wt_pos: FloatParam::new("WT Pos", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            pitch: FloatParam::new(
                "Pitch",
                0.0,
                FloatRange::Linear {
                    min: -48.0,
                    max: 48.0,
                },
            )
            .with_unit(" st")
            .with_value_to_string(Arc::new(|val| {
                let clean = if val.abs() < 0.0005 { 0.0 } else { val };
                format!("{clean:.2}")
            }))
            .with_string_to_value(Arc::new(|s| {
                s.trim().trim_end_matches("st").trim().parse::<f32>().ok()
            })),
            coarse: FloatParam::new(
                "Coarse",
                0.0,
                FloatRange::Linear {
                    min: -64.0,
                    max: 64.0,
                },
            )
            .with_unit(" st")
            .with_value_to_string(Arc::new(|val| {
                let clean = if val.abs() < 0.005 { 0.0 } else { val };
                if clean == 0.0 {
                    "0".to_string()
                } else if (clean - clean.round()).abs() < 0.005 {
                    format!("{clean:+.0}")
                } else {
                    format!("{clean:+.2}")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                s.trim().trim_end_matches("st").trim().parse::<f32>().ok()
            })),
            pitch_mode: EnumParam::new("Pitch Mode", PitchModeParam::Semitones),
            ratio: FloatParam::new(
                "Ratio",
                1.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 32.0,
                },
            )
            .with_unit(" ×")
            .with_value_to_string(Arc::new(|val| {
                let clean = if val.abs() < 0.00005 {
                    0.0
                } else {
                    val.clamp(0.0, 32.0)
                };
                format!("{clean:.3}")
            }))
            .with_string_to_value(Arc::new(|s| {
                s.trim()
                    .trim_end_matches('×')
                    .trim_end_matches('x')
                    .trim()
                    .parse::<f32>()
                    .ok()
            })),
            hz_offset: FloatParam::new(
                "Hz Offset",
                0.0,
                FloatRange::SymmetricalSkewed {
                    min: -1000.0,
                    max: 1000.0,
                    factor: FloatRange::skew_factor(-2.0),
                    center: 0.0,
                },
            )
            .with_unit(" Hz")
            .with_value_to_string(Arc::new(|val| {
                let clean = if val.abs() < 0.05 { 0.0 } else { val };
                if clean == 0.0 {
                    "0.0".to_string()
                } else if clean.abs() < 10.0 {
                    format!("{clean:+.2}")
                } else if clean.abs() < 100.0 {
                    format!("{clean:+.1}")
                } else {
                    format!("{clean:+.0}")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                s.trim()
                    .trim_end_matches("Hz")
                    .trim_end_matches("hz")
                    .trim()
                    .parse::<f32>()
                    .ok()
            })),
            phase: FloatParam::new(
                "Phase",
                0.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 360.0,
                },
            )
            .with_unit("°")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            retrig: BoolParam::new("Retrig", true),
            warp1_mode: EnumParam::new("Warp 1 Mode", WarpModeParam::None),
            warp1_amount: FloatParam::new("Warp 1", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            warp2_mode: EnumParam::new("Warp 2 Mode", WarpModeParam::None),
            warp2_amount: FloatParam::new("Warp 2", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            unison: IntParam::new("Unison", 1, IntRange::Linear { min: 1, max: 8 }),
            detune: FloatParam::new("Detune", 0.2, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            spread: FloatParam::new("Spread", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            uni_stack: EnumParam::new("Unison Stack", UnisonStackParam::Linear),
            uni_range: EnumParam::new("Unison Range", UnisonRangeParam::Fine),
            uni_blend: percentage_param("Unison Blend", 0.75),
            uni_wt_spread: percentage_param("Unison WT Spread", 0.0),
            uni_warp_spread: percentage_param("Unison Warp Spread", 0.0),
            uni_rand: BoolParam::new("Unison Rand", false),
            pan: FloatParam::new(
                "Pan",
                0.0,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            )
            .with_unit(" %")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),
            level: FloatParam::new(
                "Level",
                default_level,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_unit(" %")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),
            keytrack: BoolParam::new("Keytrack", true),
        }
    }

    pub(crate) fn to_dsp(&self) -> OscParams {
        OscParams {
            enabled: self.enabled.value(),
            wt_pos: self.wt_pos.value(),
            pitch_mode: self.pitch_mode.value().into(),
            pitch_semitones: self.pitch.value(),
            coarse_semitones: self.coarse.value(),
            ratio: self.ratio.value().clamp(0.0, 32.0),
            hz_offset: self.hz_offset.value(),
            phase_offset: (self.phase.value() / 360.0).rem_euclid(1.0).fract(),
            retrig: self.retrig.value(),
            warp1_mode: self.warp1_mode.value().into(),
            warp1_amount: self.warp1_amount.value(),
            warp2_mode: self.warp2_mode.value().into(),
            warp2_amount: self.warp2_amount.value(),
            unison: self.unison.value().clamp(1, 8) as usize,
            detune: self.detune.value(),
            spread: self.spread.value(),
            unison_stack: self.uni_stack.value().into(),
            unison_range: self.uni_range.value().into(),
            unison_blend: self.uni_blend.value(),
            unison_wt_spread: self.uni_wt_spread.value(),
            unison_warp_spread: self.uni_warp_spread.value(),
            unison_rand: self.uni_rand.value(),
            pan: self.pan.value(),
            level: self.level.value(),
            keytrack: self.keytrack.value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_oscillators_default_to_basic_shapes_wt_pos_zero() {
        let params = crate::JishynPluginParams::default();
        for osc in &params.oscs {
            assert_eq!(osc.wt_select.value(), WavetableChoice::BasicShapes);
            assert_eq!(osc.wt_pos.value(), 0.0);
        }
    }

    #[test]
    fn osc_coarse_param_text_roundtrip() {
        let osc = OscPluginParams::new(0);
        for &st in &[-64.0_f32, -12.5, -0.25, 0.0, 0.25, 12.0, 64.0] {
            let norm = osc.coarse.preview_normalized(st);
            let text = osc.coarse.normalized_value_to_string(norm, true);
            let parsed_norm = osc
                .coarse
                .string_to_normalized_value(&text)
                .unwrap_or_else(|| panic!("failed to parse coarse text '{text}' for {st}"));
            let roundtripped = osc.coarse.preview_plain(parsed_norm);
            assert!(
                (roundtripped - st).abs() < 0.01,
                "coarse roundtrip mismatch for {st}: '{text}' -> {roundtripped}"
            );
        }
    }

    #[test]
    fn mod_destination_voice_index_and_serde_roundtrip() {
        use jishyn_dsp::{ModDestination, NUM_VOICE_MOD_DESTS};

        assert_eq!(NUM_VOICE_MOD_DESTS, 112);
        assert_eq!(jishyn_dsp::NUM_MOD_DESTS, 1552);
        assert_eq!(ModDestination::GlobalCoarse.index(), 111);
        assert_eq!(ModDestination::GlobalCoarse.name(), "GLOBAL COARSE");
        assert_eq!(
            serde_json::to_string(&ModDestination::GlobalCoarse).unwrap(),
            r#""GlobalCoarse""#
        );
        assert_eq!(ModDestination::NoisePan.index(), 110);
        for idx in 0..NUM_VOICE_MOD_DESTS {
            let dest = ModDestination::from_index(idx).expect("valid voice dest");
            assert_eq!(dest.index(), idx);
            let json = serde_json::to_string(&dest).expect("serialize");
            let parsed: ModDestination = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(parsed, dest);
        }
    }
}
