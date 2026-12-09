//! Shared `200 px` variable-height FX Unit view for `Freq Shift` (`80 px` 3-band LR4 scope
//! with draggable crossover handles + `20 px` `[L] [M] [H] [KT]` strip + `3-over-2` knob grid:
//! Row 1 = `COARSE`, `FINE`, `MIX`; Row 2 = `LOW XOV`, `HIGH XOV`).

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::bold_label;
use crate::scopes::{
    FxSlotScopeSnapshot, FxSlotVisualizer, MultibandXoverDragOverlay, MultibandXoverHost,
};
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;
use crate::widgets::{KnobDimExt, LedToggleSwitch, RotaryKnob, ValueFormatter};

use super::{format_fx_slot_param_value, fx_slot_param_label};

/// Parameter projection trait for the shared `Freq Shift` FX Unit view.
/// Implemented as a tiny `Copy` marker/coordinate struct by both standalone `j-freqshift`
/// and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait FreqShifterUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn coarse<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn fine<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn mix<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn low_xover<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn high_xover<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn keytrack<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn band_enabled<'a>(&self, p: &'a Params, band: usize) -> &'a BoolParam;
}

struct UnitFreqShiftXoverHost<Params, U> {
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
}

impl<Params, U> MultibandXoverHost for UnitFreqShiftXoverHost<Params, U>
where
    Params: Send + Sync + 'static,
    U: FreqShifterUnitParams<Params>,
{
    fn xover_norms(&self) -> (f32, f32) {
        (
            self.unit_params.low_xover(&self.params).value(),
            self.unit_params.high_xover(&self.params).value(),
        )
    }

    fn begin_xover(&self, handle: usize) {
        let param = if handle == 0 {
            self.unit_params.low_xover(&self.params)
        } else {
            self.unit_params.high_xover(&self.params)
        };
        ParamSetter::new(self.gui_context.as_ref()).begin_set_parameter(param);
    }

    fn set_xover(&self, handle: usize, norm: f32) {
        let param = if handle == 0 {
            self.unit_params.low_xover(&self.params)
        } else {
            self.unit_params.high_xover(&self.params)
        };
        ParamSetter::new(self.gui_context.as_ref()).set_parameter(param, norm);
    }

    fn end_xover(&self, handle: usize) {
        let param = if handle == 0 {
            self.unit_params.low_xover(&self.params)
        } else {
            self.unit_params.high_xover(&self.params)
        };
        ParamSetter::new(self.gui_context.as_ref()).end_set_parameter(param);
    }

    fn select_band_tab(&self, _tab: u8) {}
}

#[allow(clippy::too_many_arguments)]
fn build_fs_knob_cell<L, Params, FPick>(
    cx: &mut Context,
    title: &'static str,
    bipolar: bool,
    def_norm: f32,
    formatter: ValueFormatter,
    params_lens: L,
    params: Arc<Params>,
    is_enabled: impl Fn(&Params) -> bool + Send + Sync + 'static,
    pick_param: FPick,
    mod_cell: Option<(ModDestination, Arc<dyn ModUiHost>, u8)>,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    FPick: Fn(&Arc<Params>) -> &FloatParam + Copy + Send + Sync + 'static,
{
    VStack::new(cx, move |cx| {
        bold_label(cx, title, "knob-title")
            .width(Stretch(1.0))
            .height(Pixels(tokens::KNOB_TITLE_H))
            .child_space(Stretch(1.0));

        RotaryKnob::new_with_opt_mod_formatter(
            cx,
            params_lens,
            pick_param,
            bipolar,
            mod_cell,
            Some(formatter),
        )
        .default_norm(Some(def_norm))
        .enabled_by(params, is_enabled)
        .width(Pixels(knob_sz))
        .height(Pixels(knob_sz))
        .left(Stretch(1.0))
        .right(Stretch(1.0));
    })
    .class("knob-cell")
    .width(Stretch(1.0))
    .height(Auto)
    .row_between(Pixels(tokens::SPACE_XS));
}

/// Shared `Freq Shift` FX Unit body:
/// - `80 px` 3-band LR4 scope with invisible `MultibandXoverDragOverlay`
/// - `20 px` `[L] [M] [H] [KT]` active-band & keytrack strip
/// - `3-over-2` knob grid (`COARSE`, `FINE`, `MIX` / `LOW XOV`, `HIGH XOV`)
#[allow(clippy::too_many_arguments)]
pub fn build_freq_shifter_fx_unit_body<L, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    mod_targets: Option<([ModDestination; 5], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    U: FreqShifterUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    const BAND_LABELS: [&str; 3] = ["L", "M", "H"];

    let scope_h = tokens::fx_unit_scope_height(FxType::FreqShifter);
    let defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::FreqShifter);
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::FreqShifter);

    let p_scope = params.clone();
    let g_scope = gui_context.clone();

    let lens_strip = params_lens.clone();
    let p_strip = params.clone();
    let g_strip = gui_context;

    let lens_grid = params_lens;
    let p_grid = params;

    VStack::new(cx, move |cx| {
        // 1. 80 px 3-band LR4 scope with invisible full-height crossover drag overlay
        ZStack::new(cx, move |cx| {
            FxSlotVisualizer::new(cx, scope_provider)
                .hoverable(false)
                .width(Stretch(1.0))
                .height(Stretch(1.0));

            MultibandXoverDragOverlay::new(
                cx,
                Arc::new(UnitFreqShiftXoverHost {
                    params: p_scope,
                    gui_context: g_scope,
                    unit_params,
                }),
            )
            .position_type(PositionType::SelfDirected)
            .top(Pixels(0.0))
            .left(Pixels(0.0))
            .right(Pixels(0.0))
            .bottom(Pixels(0.0));
        })
        .width(Stretch(1.0))
        .height(Pixels(scope_h));

        // 2. 20 px [L] [M] [H] [KT] active-band & keytrack strip
        HStack::new(cx, move |cx| {
            for (band, lbl) in BAND_LABELS.iter().copied().enumerate() {
                let p_b = p_strip.clone();
                let g_b = g_strip.clone();
                Button::new(
                    cx,
                    move |cx| {
                        let setter = ParamSetter::new(g_b.as_ref());
                        let param = unit_params.band_enabled(&p_b, band);
                        let next = !param.value();
                        setter.begin_set_parameter(param);
                        setter.set_parameter(param, next);
                        setter.end_set_parameter(param);
                        cx.emit(UiKitEvent::ModValChanged);
                    },
                    move |cx| bold_label(cx, lbl, "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    lens_strip
                        .clone()
                        .map(move |p| unit_params.band_enabled(p, band).value()),
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::CONTROL_H));
            }

            LedToggleSwitch::new(
                cx,
                lens_strip,
                move |p: &Arc<Params>| unit_params.keytrack(p),
                "KT",
                "KT",
            )
            .width(Pixels(44.0))
            .height(Pixels(tokens::CONTROL_H));
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 3. 3-over-2 knob grid: Row 1 = COARSE, FINE, MIX; Row 2 = LOW XOV, HIGH XOV
        let lens_r1 = lens_grid.clone();
        let p_r1 = p_grid.clone();
        let mod_r1 = mod_targets.clone();
        VStack::new(cx, move |cx| {
            // Row 1: COARSE, FINE, MIX
            HStack::new(cx, move |cx| {
                for p_idx in 0..3 {
                    let title = fx_slot_param_label(FxType::FreqShifter, false, false, 0, p_idx);
                    let formatter: ValueFormatter =
                        Arc::new(move |norm: f32, _off: Option<f32>| {
                            format_fx_slot_param_value(FxType::FreqShifter, false, 0, p_idx, norm)
                        });
                    let mod_cell = mod_r1
                        .as_ref()
                        .map(|(dests, host, tag)| (dests[p_idx], host.clone(), *tag));
                    build_fs_knob_cell(
                        cx,
                        title,
                        p_idx < 2,
                        defs[p_idx],
                        formatter,
                        lens_r1.clone(),
                        p_r1.clone(),
                        move |p| unit_params.enabled(p).value(),
                        move |p: &Arc<Params>| match p_idx {
                            0 => unit_params.coarse(p),
                            1 => unit_params.fine(p),
                            _ => unit_params.mix(p),
                        },
                        mod_cell,
                        knob_sz,
                    );
                }
            })
            .col_between(Pixels(tokens::SPACE_SM))
            .child_left(Pixels(tokens::SPACE_SM))
            .child_right(Pixels(tokens::SPACE_SM))
            .width(Stretch(1.0))
            .height(Pixels(tokens::FX_UNIT_KNOB_ROW_2X2_H));

            // Row 2: LOW XOV, HIGH XOV
            HStack::new(cx, move |cx| {
                // LOW XOV (p4 -> idx 3)
                let lo_title = fx_slot_param_label(FxType::FreqShifter, false, false, 0, 3);
                let lo_fmt: ValueFormatter = Arc::new(|norm: f32, _off: Option<f32>| {
                    format_fx_slot_param_value(FxType::FreqShifter, false, 0, 3, norm)
                });
                let lo_mod = mod_targets
                    .as_ref()
                    .map(|(dests, host, tag)| (dests[3], host.clone(), *tag));
                build_fs_knob_cell(
                    cx,
                    lo_title,
                    false,
                    defs[3],
                    lo_fmt,
                    lens_grid.clone(),
                    p_grid.clone(),
                    move |p| unit_params.enabled(p).value(),
                    move |p: &Arc<Params>| unit_params.low_xover(p),
                    lo_mod,
                    knob_sz,
                );

                // HIGH XOV (p5 / eq[0] -> is_eq=true, idx 0)
                let hi_title = fx_slot_param_label(FxType::FreqShifter, true, false, 0, 0);
                let hi_fmt: ValueFormatter = Arc::new(|norm: f32, _off: Option<f32>| {
                    format_fx_slot_param_value(FxType::FreqShifter, true, 0, 0, norm)
                });
                let hi_mod = mod_targets
                    .as_ref()
                    .map(|(dests, host, tag)| (dests[4], host.clone(), *tag));
                build_fs_knob_cell(
                    cx,
                    hi_title,
                    false,
                    eq_defs[0],
                    hi_fmt,
                    lens_grid,
                    p_grid,
                    move |p| unit_params.enabled(p).value(),
                    move |p: &Arc<Params>| unit_params.high_xover(p),
                    hi_mod,
                    knob_sz,
                );
            })
            .col_between(Pixels(0.0))
            .child_left(Pixels(tokens::FX_UNIT_2X2_INSET_X))
            .child_right(Pixels(tokens::FX_UNIT_2X2_INSET_X))
            .width(Stretch(1.0))
            .height(Pixels(tokens::FX_UNIT_KNOB_ROW_2X2_H));
        })
        .class("fx-unit-2x2")
        .row_between(Pixels(tokens::SPACE_MD))
        .top(Pixels(tokens::FX_UNIT_2X2_TOP_PAD))
        .bottom(Pixels(tokens::FX_UNIT_2X2_BOTTOM_PAD))
        .width(Stretch(1.0))
        .height(Auto);
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
