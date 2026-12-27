//! Shared `nih_plug::Enum` parameter types, DSP conversions, and dropdown item tables
//! consumed by both `JISHYN` and standalone FX plugins (`crates/plugins/*`).

use crate::controls::EnumDropdownCategory;
use jishyn_dsp::{
    ColorMidiMode, ColorMode, ColorResolution, DistortionMode, FilterMode, FxFilterSlope,
    PitchClassState,
};
use nih_plug::prelude::Enum;
use serde::{Deserialize, Serialize};

macro_rules! curve_enum {
    ($param:ident, $dsp:ident, $($variant:ident => $label:tt),+) => {
        #[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $param {
            $(#[name = $label] $variant),+
        }

        impl From<$param> for jishyn_dsp::$dsp {
            fn from(value: $param) -> Self {
                match value {
                    $($param::$variant => Self::$variant),+
                }
            }
        }
    };
}

curve_enum!(CurveDynamicsModeParam, CurveDynamicsMode, Comp => "COMP", Shape => "SHAPE");
curve_enum!(CurvePolarityModeParam, CurvePolarityMode, Sym => "SYM", Asym => "ASYM");
curve_enum!(DetectorFilterModeParam, DetectorFilterMode, Off => "OFF", Hp => "HP", Bp => "BP", Lp => "LP");
curve_enum!(CurveFloorDbParam, CurveFloorDb, Db60 => "-60 dB", Db72 => "-72 dB", Db96 => "-96 dB");
curve_enum!(MbBandCountParam, MbBandCount, Three => "3-BAND", Four => "4-BAND");

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistortionModeParam {
    #[name = "Tube"]
    Tube,
    #[name = "Mech"]
    Mech,
    #[name = "Sine"]
    Sine,
    #[name = "Crush"]
    Crush,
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
    #[name = "Linear Fold"]
    LinearFold,
    #[name = "Sine Fold"]
    SineFold,
    #[name = "Hard Clip"]
    HardClip,
    #[name = "Half Rect"]
    HalfRectify,
    #[name = "Full Rect"]
    FullRectify,
}

impl DistortionModeParam {
    /// Returns a 3-4 character abbreviation for compact multi-band summary readouts.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ClassicA => "ClsA",
            Self::ClassicB => "ClsB",
            Self::ClassicC => "ClsC",
            Self::HardClip => "Hard",
            Self::Tube => "Tube",
            Self::DiodeA => "DioA",
            Self::DiodeB => "DioB",
            Self::Mech => "Mech",
            Self::Sine => "Sine",
            Self::LinearFold => "LinF",
            Self::SineFold => "SinF",
            Self::Crush => "Crsh",
            Self::HalfRectify => "HRec",
            Self::FullRectify => "FRec",
        }
    }
}

impl From<DistortionModeParam> for DistortionMode {
    fn from(v: DistortionModeParam) -> Self {
        match v {
            DistortionModeParam::Tube => Self::Tube,
            DistortionModeParam::Mech => Self::Mech,
            DistortionModeParam::Sine => Self::Sine,
            DistortionModeParam::Crush => Self::Crush,
            DistortionModeParam::ClassicA => Self::ClassicA,
            DistortionModeParam::ClassicB => Self::ClassicB,
            DistortionModeParam::ClassicC => Self::ClassicC,
            DistortionModeParam::DiodeA => Self::DiodeA,
            DistortionModeParam::DiodeB => Self::DiodeB,
            DistortionModeParam::LinearFold => Self::LinearFold,
            DistortionModeParam::SineFold => Self::SineFold,
            DistortionModeParam::HardClip => Self::HardClip,
            DistortionModeParam::HalfRectify => Self::HalfRectify,
            DistortionModeParam::FullRectify => Self::FullRectify,
        }
    }
}

pub const MB_DIST_MODE_ITEMS: &[(&str, DistortionModeParam)] = &[
    ("Classic A", DistortionModeParam::ClassicA),
    ("Classic B", DistortionModeParam::ClassicB),
    ("Classic C", DistortionModeParam::ClassicC),
    ("Hard Clip", DistortionModeParam::HardClip),
    ("Tube", DistortionModeParam::Tube),
    ("Diode A", DistortionModeParam::DiodeA),
    ("Diode B", DistortionModeParam::DiodeB),
    ("Mech", DistortionModeParam::Mech),
    ("Sine", DistortionModeParam::Sine),
    ("Linear Fold", DistortionModeParam::LinearFold),
    ("Sine Fold", DistortionModeParam::SineFold),
    ("Crush", DistortionModeParam::Crush),
    ("Half Rect", DistortionModeParam::HalfRectify),
    ("Full Rect", DistortionModeParam::FullRectify),
];

pub const DISTORTION_MODE_CATEGORIES: &[EnumDropdownCategory<DistortionModeParam>] = &[
    EnumDropdownCategory {
        name: "CLASSIC",
        items: &[
            ("Classic A", DistortionModeParam::ClassicA),
            ("Classic B", DistortionModeParam::ClassicB),
            ("Classic C", DistortionModeParam::ClassicC),
        ],
    },
    EnumDropdownCategory {
        name: "CLIP",
        items: &[("Hard Clip", DistortionModeParam::HardClip)],
    },
    EnumDropdownCategory {
        name: "ANALOG",
        items: &[
            ("Tube", DistortionModeParam::Tube),
            ("Diode A", DistortionModeParam::DiodeA),
            ("Diode B", DistortionModeParam::DiodeB),
            ("Mech", DistortionModeParam::Mech),
        ],
    },
    EnumDropdownCategory {
        name: "FOLD",
        items: &[
            ("Sine", DistortionModeParam::Sine),
            ("Linear Fold", DistortionModeParam::LinearFold),
            ("Sine Fold", DistortionModeParam::SineFold),
        ],
    },
    EnumDropdownCategory {
        name: "DIGITAL",
        items: &[
            ("Crush", DistortionModeParam::Crush),
            ("Half Rect", DistortionModeParam::HalfRectify),
            ("Full Rect", DistortionModeParam::FullRectify),
        ],
    },
];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiopserStagesParam {
    #[name = "8"]
    S8,
    #[name = "16"]
    S16,
    #[name = "32"]
    S32,
    #[name = "64"]
    S64,
    #[name = "128"]
    S128,
}

impl DiopserStagesParam {
    #[inline]
    pub const fn to_index(self) -> u8 {
        match self {
            Self::S8 => 0,
            Self::S16 => 1,
            Self::S32 => 2,
            Self::S64 => 3,
            Self::S128 => 4,
        }
    }
}

pub const DIOPSER_STAGE_ITEMS: &[(&str, DiopserStagesParam)] = &[
    ("8", DiopserStagesParam::S8),
    ("16", DiopserStagesParam::S16),
    ("32", DiopserStagesParam::S32),
    ("64", DiopserStagesParam::S64),
    ("128", DiopserStagesParam::S128),
];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaserPolesParam {
    #[name = "2"]
    P2,
    #[name = "4"]
    P4,
    #[name = "6"]
    P6,
    #[name = "8"]
    P8,
    #[name = "12"]
    P12,
    #[name = "16"]
    P16,
}

impl PhaserPolesParam {
    #[inline]
    pub const fn to_index(self) -> u8 {
        match self {
            Self::P2 => 0,
            Self::P4 => 1,
            Self::P6 => 2,
            Self::P8 => 3,
            Self::P12 => 4,
            Self::P16 => 5,
        }
    }
}

pub const PHASER_POLE_ITEMS: &[(&str, PhaserPolesParam)] = &[
    ("2", PhaserPolesParam::P2),
    ("4", PhaserPolesParam::P4),
    ("6", PhaserPolesParam::P6),
    ("8", PhaserPolesParam::P8),
    ("12", PhaserPolesParam::P12),
    ("16", PhaserPolesParam::P16),
];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterModeParam {
    #[name = "LP"]
    Lp,
    #[name = "BP"]
    Bp,
    #[name = "HP"]
    Hp,
    #[name = "Scream"]
    Scream,
    #[name = "Daft"]
    Daft,
    #[name = "Comb"]
    Comb,
    #[name = "HP + Peak"]
    HpPeak,
    #[name = "HP + Notch"]
    HpNotch,
    #[name = "LP + Notch"]
    LpNotch,
    #[name = "LP + Peak"]
    LpPeak,
    #[name = "Notch"]
    Notch,
    #[name = "Peak"]
    Peak,
    #[name = "Bandreject"]
    Bandreject,
    #[name = "Peak + Peak"]
    PeakPeak,
    #[name = "Notch + Notch"]
    NotchNotch,
    #[name = "Talk-Wah"]
    TalkWah,
    #[name = "Phaser +"]
    PhaserPos,
    #[name = "Phaser -"]
    PhaserNeg,
    #[name = "Peak + Notch"]
    PeakNotch,
}

impl From<FilterModeParam> for FilterMode {
    fn from(val: FilterModeParam) -> Self {
        match val {
            FilterModeParam::Lp => FilterMode::Lp,
            FilterModeParam::Bp => FilterMode::Bp,
            FilterModeParam::Hp => FilterMode::Hp,
            FilterModeParam::Scream => FilterMode::Scream,
            FilterModeParam::Daft => FilterMode::Daft,
            FilterModeParam::Comb => FilterMode::Comb,
            FilterModeParam::HpPeak => FilterMode::HpPeak,
            FilterModeParam::HpNotch => FilterMode::HpNotch,
            FilterModeParam::LpNotch => FilterMode::LpNotch,
            FilterModeParam::LpPeak => FilterMode::LpPeak,
            FilterModeParam::Notch => FilterMode::Notch,
            FilterModeParam::Peak => FilterMode::Peak,
            FilterModeParam::Bandreject => FilterMode::Bandreject,
            FilterModeParam::PeakPeak => FilterMode::PeakPeak,
            FilterModeParam::NotchNotch => FilterMode::NotchNotch,
            FilterModeParam::TalkWah => FilterMode::TalkWah,
            FilterModeParam::PhaserPos => FilterMode::PhaserPos,
            FilterModeParam::PhaserNeg => FilterMode::PhaserNeg,
            FilterModeParam::PeakNotch => FilterMode::PeakNotch,
        }
    }
}

pub const FX_FILTER_MODE_ITEMS: &[(&str, FilterModeParam)] = &[
    ("LP", FilterModeParam::Lp),
    ("BP", FilterModeParam::Bp),
    ("HP", FilterModeParam::Hp),
    ("Notch", FilterModeParam::Notch),
    ("Bandreject", FilterModeParam::Bandreject),
    ("Peak", FilterModeParam::Peak),
    ("Scream", FilterModeParam::Scream),
    ("Daft", FilterModeParam::Daft),
    ("Comb", FilterModeParam::Comb),
    ("Talk-Wah", FilterModeParam::TalkWah),
    ("Phaser +", FilterModeParam::PhaserPos),
    ("Phaser -", FilterModeParam::PhaserNeg),
    ("LP + Peak", FilterModeParam::LpPeak),
    ("LP + Notch", FilterModeParam::LpNotch),
    ("HP + Peak", FilterModeParam::HpPeak),
    ("HP + Notch", FilterModeParam::HpNotch),
    ("Peak + Peak", FilterModeParam::PeakPeak),
    ("Notch + Notch", FilterModeParam::NotchNotch),
    ("Peak + Notch", FilterModeParam::PeakNotch),
];

pub const FX_FILTER_MODE_CATEGORIES: &[EnumDropdownCategory<FilterModeParam>] = &[
    EnumDropdownCategory {
        name: "NORMAL",
        items: &[
            ("LP", FilterModeParam::Lp),
            ("BP", FilterModeParam::Bp),
            ("HP", FilterModeParam::Hp),
            ("Notch", FilterModeParam::Notch),
            ("Bandreject", FilterModeParam::Bandreject),
            ("Peak", FilterModeParam::Peak),
        ],
    },
    EnumDropdownCategory {
        name: "SPECIAL",
        items: &[
            ("Scream", FilterModeParam::Scream),
            ("Daft", FilterModeParam::Daft),
            ("Comb", FilterModeParam::Comb),
            ("Talk-Wah", FilterModeParam::TalkWah),
            ("Phaser +", FilterModeParam::PhaserPos),
            ("Phaser -", FilterModeParam::PhaserNeg),
        ],
    },
    EnumDropdownCategory {
        name: "MULTI",
        items: &[
            ("LP + Peak", FilterModeParam::LpPeak),
            ("LP + Notch", FilterModeParam::LpNotch),
            ("HP + Peak", FilterModeParam::HpPeak),
            ("HP + Notch", FilterModeParam::HpNotch),
            ("Peak + Peak", FilterModeParam::PeakPeak),
            ("Notch + Notch", FilterModeParam::NotchNotch),
            ("Peak + Notch", FilterModeParam::PeakNotch),
        ],
    },
];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxFilterSlopeParam {
    #[name = "12 dB"]
    Db12,
    #[name = "24 dB"]
    Db24,
    #[name = "48 dB"]
    Db48,
}

impl From<FxFilterSlopeParam> for FxFilterSlope {
    fn from(v: FxFilterSlopeParam) -> Self {
        match v {
            FxFilterSlopeParam::Db12 => Self::Db12,
            FxFilterSlopeParam::Db24 => Self::Db24,
            FxFilterSlopeParam::Db48 => Self::Db48,
        }
    }
}

impl From<FxFilterSlope> for FxFilterSlopeParam {
    fn from(v: FxFilterSlope) -> Self {
        match v {
            FxFilterSlope::Db12 => Self::Db12,
            FxFilterSlope::Db24 => Self::Db24,
            FxFilterSlope::Db48 => Self::Db48,
        }
    }
}

pub const FX_FILTER_SLOPE_ITEMS: &[(&str, FxFilterSlopeParam)] = &[
    ("12 dB", FxFilterSlopeParam::Db12),
    ("24 dB", FxFilterSlopeParam::Db24),
    ("48 dB", FxFilterSlopeParam::Db48),
];

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorResParam {
    #[name = "1024"]
    #[serde(rename = "1024", alias = "512")]
    Standard,
    #[name = "2048"]
    #[serde(rename = "2048")]
    High,
    #[name = "4096"]
    #[serde(rename = "4096")]
    Chord,
    #[name = "4096 HQ"]
    #[serde(rename = "4096 HQ")]
    ChordHq,
}
impl From<ColorResParam> for ColorResolution {
    fn from(v: ColorResParam) -> Self {
        match v {
            ColorResParam::ChordHq => Self::ChordHq,
            ColorResParam::Standard => Self::Standard,
            ColorResParam::High => Self::High,
            ColorResParam::Chord => Self::Chord,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorModeParam {
    Remap,
    Color,
    Resonate,
}
impl From<ColorModeParam> for ColorMode {
    fn from(v: ColorModeParam) -> Self {
        match v {
            ColorModeParam::Remap => Self::Remap,
            ColorModeParam::Color => Self::Color,
            ColorModeParam::Resonate => Self::Resonate,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMidiModeParam {
    Off,
    Live,
    Latch,
}
impl From<ColorMidiModeParam> for ColorMidiMode {
    fn from(v: ColorMidiModeParam) -> Self {
        match v {
            ColorMidiModeParam::Off => Self::Off,
            ColorMidiModeParam::Live => Self::Live,
            ColorMidiModeParam::Latch => Self::Latch,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PitchClassStateParam {
    Remap,
    Active,
    Suppress,
}
impl From<PitchClassStateParam> for PitchClassState {
    fn from(v: PitchClassStateParam) -> Self {
        match v {
            PitchClassStateParam::Remap => Self::Remap,
            PitchClassStateParam::Active => Self::Active,
            PitchClassStateParam::Suppress => Self::Suppress,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorRootKeyParam {
    C,
    #[name = "C#"]
    #[serde(rename = "C#")]
    Cs,
    D,
    #[name = "D#"]
    #[serde(rename = "D#")]
    Ds,
    E,
    F,
    #[name = "F#"]
    #[serde(rename = "F#")]
    Fs,
    G,
    #[name = "G#"]
    #[serde(rename = "G#")]
    Gs,
    A,
    #[name = "A#"]
    #[serde(rename = "A#")]
    As,
    B,
}

pub const COLOR_RES_ITEMS: &[(&str, ColorResParam)] = &[
    ("1024", ColorResParam::Standard),
    ("2048", ColorResParam::High),
    ("4096", ColorResParam::Chord),
    ("4096 HQ", ColorResParam::ChordHq),
];
pub const COLOR_MODE_ITEMS: &[(&str, ColorModeParam)] = &[
    ("Remap", ColorModeParam::Remap),
    ("Color", ColorModeParam::Color),
    ("Resonate", ColorModeParam::Resonate),
];
pub const COLOR_MIDI_ITEMS: &[(&str, ColorMidiModeParam)] = &[
    ("Off", ColorMidiModeParam::Off),
    ("Live", ColorMidiModeParam::Live),
    ("Latch", ColorMidiModeParam::Latch),
];

pub const COLOR_KEY_ITEMS: [(&str, ColorRootKeyParam); 12] = [
    ("C", ColorRootKeyParam::C),
    ("C#", ColorRootKeyParam::Cs),
    ("D", ColorRootKeyParam::D),
    ("D#", ColorRootKeyParam::Ds),
    ("E", ColorRootKeyParam::E),
    ("F", ColorRootKeyParam::F),
    ("F#", ColorRootKeyParam::Fs),
    ("G", ColorRootKeyParam::G),
    ("G#", ColorRootKeyParam::Gs),
    ("A", ColorRootKeyParam::A),
    ("A#", ColorRootKeyParam::As),
    ("B", ColorRootKeyParam::B),
];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqShapeParam {
    #[name = "Bell"]
    Bell,
    #[name = "Low Shelf"]
    LowShelf,
    #[name = "High Shelf"]
    HighShelf,
    #[name = "Low Cut"]
    LowCut,
    #[name = "High Cut"]
    HighCut,
    #[name = "Notch"]
    Notch,
    #[name = "Band Pass"]
    BandPass,
    #[name = "Tilt Shelf"]
    TiltShelf,
    #[name = "All Pass"]
    AllPass,
}
pub const EQ_SHAPE_ITEMS: &[(&str, EqShapeParam)] = &[
    ("Bell", EqShapeParam::Bell),
    ("Low Shelf", EqShapeParam::LowShelf),
    ("High Shelf", EqShapeParam::HighShelf),
    ("Low Cut", EqShapeParam::LowCut),
    ("High Cut", EqShapeParam::HighCut),
    ("Notch", EqShapeParam::Notch),
    ("Band Pass", EqShapeParam::BandPass),
    ("Tilt Shelf", EqShapeParam::TiltShelf),
    ("All Pass", EqShapeParam::AllPass),
];
impl From<EqShapeParam> for jishyn_dsp::EqShape {
    fn from(x: EqShapeParam) -> Self {
        match x {
            EqShapeParam::Bell => Self::Bell,
            EqShapeParam::LowShelf => Self::LowShelf,
            EqShapeParam::HighShelf => Self::HighShelf,
            EqShapeParam::LowCut => Self::LowCut,
            EqShapeParam::HighCut => Self::HighCut,
            EqShapeParam::Notch => Self::Notch,
            EqShapeParam::BandPass => Self::BandPass,
            EqShapeParam::TiltShelf => Self::TiltShelf,
            EqShapeParam::AllPass => Self::AllPass,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqSlopeParam {
    #[name = "6 dB"]
    Db6,
    #[name = "12 dB"]
    Db12,
    #[name = "18 dB"]
    Db18,
    #[name = "24 dB"]
    Db24,
    #[name = "36 dB"]
    Db36,
    #[name = "48 dB"]
    Db48,
    #[name = "72 dB"]
    Db72,
    #[name = "96 dB"]
    Db96,
}
pub const EQ_SLOPE_ITEMS: &[(&str, EqSlopeParam)] = &[
    ("6 dB", EqSlopeParam::Db6),
    ("12 dB", EqSlopeParam::Db12),
    ("18 dB", EqSlopeParam::Db18),
    ("24 dB", EqSlopeParam::Db24),
    ("36 dB", EqSlopeParam::Db36),
    ("48 dB", EqSlopeParam::Db48),
    ("72 dB", EqSlopeParam::Db72),
    ("96 dB", EqSlopeParam::Db96),
];
impl From<EqSlopeParam> for jishyn_dsp::EqSlope {
    fn from(x: EqSlopeParam) -> Self {
        match x {
            EqSlopeParam::Db6 => Self::Db6,
            EqSlopeParam::Db12 => Self::Db12,
            EqSlopeParam::Db18 => Self::Db18,
            EqSlopeParam::Db24 => Self::Db24,
            EqSlopeParam::Db36 => Self::Db36,
            EqSlopeParam::Db48 => Self::Db48,
            EqSlopeParam::Db72 => Self::Db72,
            EqSlopeParam::Db96 => Self::Db96,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPlacementParam {
    #[name = "ST"]
    Stereo,
    #[name = "L"]
    Left,
    #[name = "R"]
    Right,
    #[name = "M"]
    Mid,
    #[name = "S"]
    Side,
}
pub const EQ_PLACEMENT_ITEMS: &[(&str, EqPlacementParam)] = &[
    ("ST", EqPlacementParam::Stereo),
    ("L", EqPlacementParam::Left),
    ("R", EqPlacementParam::Right),
    ("M", EqPlacementParam::Mid),
    ("S", EqPlacementParam::Side),
];
impl From<EqPlacementParam> for jishyn_dsp::EqPlacement {
    fn from(x: EqPlacementParam) -> Self {
        match x {
            EqPlacementParam::Stereo => Self::Stereo,
            EqPlacementParam::Left => Self::Left,
            EqPlacementParam::Right => Self::Right,
            EqPlacementParam::Mid => Self::Mid,
            EqPlacementParam::Side => Self::Side,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPhaseModeParam {
    #[name = "ZERO LAT"]
    ZeroLatency,
    #[name = "LIN PHASE"]
    LinearPhase,
}
pub const EQ_PHASEMODE_ITEMS: &[(&str, EqPhaseModeParam)] = &[
    ("ZERO LAT", EqPhaseModeParam::ZeroLatency),
    ("LIN PHASE", EqPhaseModeParam::LinearPhase),
];
impl From<EqPhaseModeParam> for jishyn_dsp::EqPhaseMode {
    fn from(x: EqPhaseModeParam) -> Self {
        match x {
            EqPhaseModeParam::ZeroLatency => Self::ZeroLatency,
            EqPhaseModeParam::LinearPhase => Self::LinearPhase,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqRangeParam {
    #[name = "±6 dB"]
    R6,
    #[name = "±12 dB"]
    R12,
    #[name = "±18 dB"]
    R18,
    #[name = "±30 dB"]
    R30,
    #[name = "±45 dB"]
    Db45,
    #[name = "±60 dB"]
    Db60,
}
pub const EQ_RANGE_ITEMS: &[(&str, EqRangeParam)] = &[
    ("±6 dB", EqRangeParam::R6),
    ("±12 dB", EqRangeParam::R12),
    ("±18 dB", EqRangeParam::R18),
    ("±30 dB", EqRangeParam::R30),
    ("±45 dB", EqRangeParam::Db45),
    ("±60 dB", EqRangeParam::Db60),
];
impl EqRangeParam {
    pub fn db(self) -> f32 {
        [6., 12., 18., 30., 45., 60.][self as usize]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqTiltParam {
    #[name = "0 dB/oct"]
    Flat,
    #[name = "3 dB/oct"]
    Three,
    #[name = "4.5 dB/oct"]
    FourHalf,
}
pub const EQ_TILT_ITEMS: &[(&str, EqTiltParam)] = &[
    ("0 dB/oct", EqTiltParam::Flat),
    ("3 dB/oct", EqTiltParam::Three),
    ("4.5 dB/oct", EqTiltParam::FourHalf),
];
impl EqTiltParam {
    pub fn db(self) -> f32 {
        [0., 3., 4.5][self as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_categories_match_items<E: Enum + Copy + PartialEq + std::fmt::Debug>(
        trigger_items: &[(&str, E)],
        categories: &[EnumDropdownCategory<E>],
        expected_len: usize,
    ) {
        let mut flat: Vec<(&str, E)> = Vec::new();
        let mut seen: Vec<E> = Vec::new();
        for cat in categories {
            assert!(!cat.items.is_empty(), "Empty category: {}", cat.name);
            for &(lbl, val) in cat.items {
                assert!(
                    !seen.contains(&val),
                    "Duplicate variant {val:?} in category {}",
                    cat.name
                );
                seen.push(val);
                flat.push((lbl, val));
            }
        }
        assert_eq!(seen.len(), expected_len, "Missing variants in categories");
        assert_eq!(
            flat, trigger_items,
            "Category flattened order must match trigger_items 1:1"
        );
    }

    #[test]
    fn distortion_categories_complete_and_ordered() {
        assert_categories_match_items(MB_DIST_MODE_ITEMS, DISTORTION_MODE_CATEGORIES, 14);
    }

    #[test]
    fn filter_categories_complete_and_ordered() {
        assert_categories_match_items(FX_FILTER_MODE_ITEMS, FX_FILTER_MODE_CATEGORIES, 19);
        for &(_, mode) in FX_FILTER_MODE_ITEMS {
            assert_eq!(FilterMode::from(mode) as usize, mode.to_index());
        }
        assert_eq!(
            FX_FILTER_MODE_CATEGORIES
                .iter()
                .map(|cat| cat.name)
                .collect::<Vec<_>>(),
            ["NORMAL", "SPECIAL", "MULTI"]
        );
    }

    #[test]
    fn distortion_short_labels_are_compact() {
        for &(_, mode) in MB_DIST_MODE_ITEMS {
            let short = mode.short_label();
            assert!(
                !short.is_empty() && short.len() <= 4,
                "short_label({mode:?}) = {short:?} must be 1..=4 chars"
            );
        }
    }
}
