//! Shared FX Unit views, parameter labels, and value formatters consumed by both `JISHYN`
//! and standalone single-FX plugins (`crates/plugins/*`).

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::{FxType, MB_BAND_LEVEL_DEFAULT_NORM};
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::bold_label;
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;

pub mod chorus;
pub mod color;
pub mod color_scales;
pub mod comp;
pub mod convolution;
pub mod filter;
pub mod formatters;
pub mod freq_shifter;
pub use color::{ColorUnitParams, build_color_fx_unit_body, build_color_workstation_body};
pub use params::{
    ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam, PitchClassStateParam,
};
pub mod talk_wah;
pub use talk_wah::{TalkWahUnitParams, build_talk_wah_fx_unit_body};
pub mod limiter;
pub mod multiband_comp;
pub mod multiband_dist;
pub mod ott;
pub mod params;
pub mod phaser;
pub mod reverb;
pub mod simple_units;
pub mod standalone_shell;
pub mod tube_res;

pub use chorus::{ChorusUnitParams, build_chorus_fx_unit_body};
pub use convolution::{ConvolutionIrHost, ConvolutionUnitParams, build_convolution_fx_unit_body};

pub use filter::{FilterUnitParams, build_filter_fx_unit_body};
pub use formatters::{
    assert_all_params_text_roundtrip, format_distortion_drive_value, format_drive_db,
    format_filter_drive_value, format_fx_filter_drive_value, format_fx_slot_param_value, format_hz,
    format_insert_drive_value, format_osc_warp_value, fx_slot_float_param, fx_slot_param_s2v,
    fx_slot_param_v2s, parse_fx_slot_param_value,
};
pub use freq_shifter::{FreqShifterUnitParams, build_freq_shifter_fx_unit_body};
pub use limiter::{LimiterUnitParams, build_limiter_fx_unit_body};
pub use multiband_dist::{
    MultibandDistUnitParams, MultibandTabHost, build_multiband_dist_fx_unit_body,
};
pub use ott::{OttUnitParams, build_ott_fx_unit_body};
pub use params::{
    DIOPSER_STAGE_ITEMS, DISTORTION_MODE_CATEGORIES, DiopserStagesParam, DistortionModeParam,
    FX_FILTER_MODE_CATEGORIES, FX_FILTER_MODE_ITEMS, FX_FILTER_SLOPE_ITEMS, FilterModeParam,
    FxFilterSlopeParam, MB_DIST_MODE_ITEMS, PHASER_POLE_ITEMS, PhaserPolesParam,
};
pub use phaser::{PhaserUnitParams, build_phaser_fx_unit_body};
pub use reverb::{ReverbTabHost, ReverbUnitParams, build_reverb_fx_unit_body};
pub use simple_units::{
    ClipperUnitParams, DiopserUnitParams, DistortionUnitParams, EightKnobUnitParams,
    FourKnobUnitParams, FxSubTabHost, build_clipper_fx_unit_body, build_diopser_fx_unit_body,
    build_distortion_fx_unit_body, build_four_knob_fx_unit_body, build_tabbed_fx_unit_body,
};
pub use standalone_shell::{
    ExpandedStandaloneHeaderSpec, StandaloneFxConfig, StandaloneFxHeaderSpec, StandaloneFxUiData,
    StandaloneShellEvent, build_expanded_standalone_shell, build_standalone_fx_shell,
    create_standalone_fx_editor, expanded_standalone_default_state, standalone_default_state,
};
pub use tube_res::{TubeResonatorUnitParams, build_tube_res_fx_unit_body};

#[inline]
pub fn fx_slot_param_label(
    fx_ty: FxType,
    is_eq: bool,
    is_scream: bool,
    mb_tab: u8,
    param_idx: usize,
) -> &'static str {
    if fx_ty == FxType::MultibandComp {
        return [
            "XOV 1", "XOV 2", "XOV 3", "MIX", "OUT GAIN", "B1 OUT", "B2 OUT", "B3 OUT", "B4 OUT",
            "MSTR IN", "MSTR OUT", "MSTR MIX",
        ]
        .get(param_idx)
        .copied()
        .unwrap_or("--");
    }
    if fx_ty == FxType::Comp {
        return [
            "IN", "ATK", "REL", "MIX", "OUT", "RMS", "WIDTH", "SC GAIN", "LOOK", "SC FREQ", "LINK",
        ]
        .get(param_idx)
        .copied()
        .unwrap_or("--");
    }
    if fx_ty == FxType::ParametricEq {
        return [
            "SCALE", "GAIN", "MIX", "B1 FREQ", "B1 GAIN", "B1 Q", "B2 FREQ", "B2 GAIN", "B2 Q",
            "B3 FREQ", "B3 GAIN", "B3 Q", "B4 FREQ", "B4 GAIN", "B4 Q", "B5 FREQ", "B5 GAIN",
            "B5 Q", "B6 FREQ", "B6 GAIN", "B6 Q", "B7 FREQ", "B7 GAIN", "B7 Q", "B8 FREQ",
            "B8 GAIN", "B8 Q", "B9 FREQ", "B9 GAIN", "B9 Q", "B10 FREQ", "B10 GAIN", "B10 Q",
            "B11 FREQ", "B11 GAIN", "B11 Q", "B12 FREQ", "B12 GAIN", "B12 Q", "B13 FREQ",
            "B13 GAIN", "B13 Q", "B14 FREQ", "B14 GAIN", "B14 Q", "B15 FREQ", "B15 GAIN", "B15 Q",
            "B16 FREQ", "B16 GAIN", "B16 Q",
        ]
        .get(param_idx)
        .copied()
        .unwrap_or("--");
    }
    if fx_ty == FxType::Color {
        return [
            "PULL", "SNAP", "THRESH", "MIX", "FOCUS", "GLIDE", "BLOOM", "TILT", "FRMNT", "SHIFT",
            "LO", "HI", "OUT",
        ]
        .get(param_idx)
        .copied()
        .unwrap_or("");
    }
    if fx_ty == FxType::MultibandDist {
        return if mb_tab == 0 || mb_tab == 4 {
            match param_idx {
                0 => "LOW XOV",
                1 => "HIGH XOV",
                2 => "OUT GN",
                _ => "MIX",
            }
        } else {
            match param_idx {
                0 => "DRIVE",
                1 => "BIAS",
                2 => "LEVEL",
                _ => "MIX",
            }
        };
    }
    if is_eq {
        return match fx_ty {
            FxType::Ott => match param_idx {
                0 => "UPWD",
                1 => "DNWD",
                2 => "LOW",
                _ => "MID",
            },
            FxType::Chorus => match param_idx {
                0 => "DELAY 2",
                1 => "FEEDBK",
                2 => "LOW CUT",
                _ => "HIGH CUT",
            },
            FxType::Delay => match param_idx {
                0 => "LOW CUT",
                1 => "HIGH CUT",
                2 => "PING-PNG",
                _ => "WIDTH",
            },
            FxType::Reverb => match param_idx {
                0 => "LOW CUT",
                1 => "HIGH CUT",
                2 => "PRE-DLY",
                _ => "WIDTH",
            },
            FxType::TubeResonator => match param_idx {
                0 => "LFO AMT",
                1 => "LFO SPD",
                2 => "FEEDBK",
                _ => "DAMP",
            },
            FxType::Limiter => match param_idx {
                0 => "RELEASE",
                1 => "KNEE",
                2 => "LINK",
                _ => "PUNCH",
            },
            FxType::Flanger => match param_idx {
                0 => "FEEDBK",
                1 => "PHASE",
                2 => "LOW CUT",
                _ => "TONE",
            },
            FxType::Phaser => match param_idx {
                0 => "FEEDBK",
                1 => "PHASE",
                2 => "LOW CUT",
                _ => "HIGH CUT",
            },
            FxType::Filter => match param_idx {
                0 => "FREQ 2",
                _ => "--",
            },
            FxType::TalkWah => match param_idx {
                0 => "PEAK",
                1 => "DRIVE",
                _ => "--",
            },
            FxType::FreqShifter => match param_idx {
                0 => "HIGH XOV",
                _ => "--",
            },
            FxType::Convolution => match param_idx {
                0 => "LOW CUT",
                1 => "HIGH CUT",
                2 => "WIDTH",
                _ => "IR GAIN",
            },
            _ => "--",
        };
    }

    match fx_ty {
        FxType::Off => "--",
        FxType::Ott => {
            if mb_tab == 1 {
                match param_idx {
                    0 => "HIGH",
                    1 => "LOOK",
                    _ => "--",
                }
            } else {
                match param_idx {
                    0 => "DEPTH",
                    1 => "TIME",
                    2 => "IN GAIN",
                    _ => "OUT GN",
                }
            }
        }
        FxType::Distortion => match param_idx {
            0 => "BIAS",
            1 => "DRIVE",
            2 => "TONE",
            _ => "MIX",
        },
        FxType::Chorus => match param_idx {
            0 => "RATE",
            1 => "DEPTH",
            2 => "DELAY 1",
            _ => "MIX",
        },
        FxType::Delay => match param_idx {
            0 => "TIME",
            1 => "FEEDBK",
            2 => "MOD",
            _ => "MIX",
        },
        FxType::Reverb => {
            if mb_tab == 1 {
                match param_idx {
                    0 => "DIFFUSE",
                    1 => "MOD",
                    2 => "LO DAMP",
                    _ => "HI DAMP",
                }
            } else {
                match param_idx {
                    0 => "DECAY",
                    1 => "SIZE",
                    2 => "DAMP",
                    _ => "MIX",
                }
            }
        }
        FxType::JSatClipper => match param_idx {
            0 => "DRIVE",
            1 => "CEIL",
            2 => "KNEE",
            _ => "MIX",
        },
        FxType::Filter => match param_idx {
            0 => "CUTOFF",
            1 => "RES",
            2 => {
                if is_scream {
                    "SCREAM"
                } else {
                    "DRIVE"
                }
            }
            _ => "MIX",
        },
        FxType::Phaser => match param_idx {
            0 => "RATE",
            1 => "DEPTH",
            2 => "FREQ",
            _ => "MIX",
        },
        FxType::Diopser => match param_idx {
            0 => "FREQ",
            1 => "RES",
            2 => "SPREAD",
            _ => "MIX",
        },
        FxType::TubeResonator => match param_idx {
            0 => "TUNE",
            1 => "FLT FREQ",
            2 => "FLT WDTH",
            _ => "MIX",
        },
        FxType::Utility => match param_idx {
            0 => "WIDTH",
            1 => "PAN",
            2 => "GAIN",
            _ => "MIX",
        },
        FxType::Limiter => match param_idx {
            0 => "GAIN",
            1 => "CEIL",
            2 => "LOOKAHD",
            _ => "MIX",
        },
        FxType::Flanger => match param_idx {
            0 => "RATE",
            1 => "DEPTH",
            2 => "DELAY",
            _ => "MIX",
        },
        FxType::TalkWah => match param_idx {
            0 => "MOUTH",
            1 => "SIZE",
            2 => "MIX",
            3 => "SHIFT",
            _ => "--",
        },
        FxType::FreqShifter => match param_idx {
            0 => "COARSE",
            1 => "FINE",
            2 => "MIX",
            _ => "LOW XOV",
        },
        FxType::Convolution => match param_idx {
            0 => "SIZE",
            1 => "DECAY",
            2 => "PRE-DLY",
            _ => "MIX",
        },
        FxType::MultibandComp
        | FxType::Comp
        | FxType::ParametricEq
        | FxType::Color
        | FxType::MultibandDist => "--",
    }
}

/// Parameter projection trait for the shared `Utility` FX Unit view.
/// Implemented as a tiny `Copy` marker/coordinate struct by both standalone `j-utility`
/// and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait UtilityUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn width<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn pan<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn gain<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn mix<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn inv_l<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn inv_r<'a>(&self, p: &'a Params) -> &'a BoolParam;
}

pub(crate) fn build_fx_toggle_btn<L, Params, FPick>(
    cx: &mut Context,
    params_lens: L,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    label: &'static str,
    pick: FPick,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    FPick: Fn(&Arc<Params>) -> &BoolParam + Copy + Send + Sync + 'static,
{
    Button::new(
        cx,
        move |cx| {
            let setter = ParamSetter::new(gui_context.as_ref());
            let p = pick(&params);
            let next = !p.value();
            setter.begin_set_parameter(p);
            setter.set_parameter(p, next);
            setter.end_set_parameter(p);
            cx.emit(UiKitEvent::ModUiChanged);
        },
        move |cx| bold_label(cx, label, "fx-subtab-lbl").hoverable(false),
    )
    .class("fx-mb-side-btn")
    .toggle_class(
        "fx-subtab-active",
        params_lens.map(move |p| pick(p).value()),
    )
    .width(Stretch(1.0))
    .height(Pixels(tokens::CONTROL_H));
}

/// Shared `Utility` FX Unit body (`20 px` `Ø L`/`Ø R` toggle strip + `2×2` knob footer),
/// used identically by both `JISHYN`'s 3-lane FX rack and the standalone `j-utility` plugin.
#[allow(clippy::too_many_arguments)]
pub fn build_utility_fx_unit_body<L, Params, U>(
    cx: &mut Context,
    params_lens: L,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    mod_targets: Option<([ModDestination; 4], Arc<dyn ModUiHost>, u8)>,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    U: UtilityUnitParams<Params>,
{
    let defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::Utility);

    let lens_strip = params_lens.clone();
    let p_strip = params.clone();
    let g_strip = gui_context;

    VStack::new(cx, move |cx| {
        // 20 px Ø L / Ø R phase-invert toggle strip (replaces removed Utility scope)
        HStack::new(cx, move |cx| {
            for (label, is_right) in [("Ø L", false), ("Ø R", true)] {
                let p_btn = p_strip.clone();
                let g_btn = g_strip.clone();
                Button::new(
                    cx,
                    move |cx| {
                        let setter = ParamSetter::new(g_btn.as_ref());
                        let p = if is_right {
                            unit_params.inv_r(&p_btn)
                        } else {
                            unit_params.inv_l(&p_btn)
                        };
                        let next = !p.value();
                        setter.begin_set_parameter(p);
                        setter.set_parameter(p, next);
                        setter.end_set_parameter(p);
                        cx.emit(UiKitEvent::ModUiChanged);
                    },
                    move |cx| bold_label(cx, label, "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    lens_strip.clone().map(move |p| {
                        if is_right {
                            unit_params.inv_r(p).value()
                        } else {
                            unit_params.inv_l(p).value()
                        }
                    }),
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::CONTROL_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 2×2 knob grid: WIDTH, PAN, GAIN, MIX
        simple_units::build_2x2_knob_grid(
            cx,
            FxType::Utility,
            false,
            [false, true, true, false],
            defs,
            knob_sz,
            params_lens,
            params,
            move |p| unit_params.enabled(p),
            move |p, idx| match idx {
                0 => unit_params.width(p),
                1 => unit_params.pan(p),
                2 => unit_params.gain(p),
                _ => unit_params.mix(p),
            },
            mod_targets,
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}

#[inline]
pub fn mb_band_default_norm(param_idx: usize) -> f32 {
    match param_idx {
        0 => 0.30,
        1 => 0.50,
        2 => MB_BAND_LEVEL_DEFAULT_NORM,
        _ => 1.00,
    }
}

pub mod parametric_eq;
pub use parametric_eq::*;
pub use params::{
    EQ_PHASEMODE_ITEMS, EQ_PLACEMENT_ITEMS, EQ_RANGE_ITEMS, EQ_SHAPE_ITEMS, EQ_SLOPE_ITEMS,
    EQ_TILT_ITEMS, EqPhaseModeParam, EqPlacementParam, EqRangeParam, EqShapeParam, EqSlopeParam,
    EqTiltParam,
};
