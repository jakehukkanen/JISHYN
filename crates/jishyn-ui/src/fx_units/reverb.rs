//! Shared `200 px` variable-height FX Unit view for `Reverb` (`80 px` scope +
//! `18 px` `MAIN | TANK | EQ` tab bar + `20 px` `FREEZE` context strip + equidistant `2×2` knob grid).

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::{FxType, reverb_decay_secs};
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::bold_label;
use crate::scopes::{FxSlotScopeSnapshot, FxSlotVisualizer};
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;

use super::formatters::format_reverb_decay_secs;
use super::simple_units::build_2x2_knob_grid_tab;

/// Parameter projection trait for the shared `Reverb` FX Unit view.
/// Implemented by both standalone `j-reverb` and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait ReverbUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn freeze<'a>(&self, p: &'a Params) -> &'a BoolParam;
    /// `idx` in `0..4` = `MAIN` (`DECAY`, `SIZE`, `DAMP`, `MIX`),
    /// `4..8` = `EQ` (`LOW CUT`, `HIGH CUT`, `PRE-DLY`, `WIDTH`),
    /// `8..12` = `TANK` (`DIFFUSE`, `MOD`, `LO DAMP`, `HI DAMP`).
    fn param<'a>(&self, p: &'a Params, idx: usize) -> &'a FloatParam;
}

/// Host abstraction for the active `Reverb` editing tab (`0 = MAIN`, `1 = TANK`, `2 = EQ`).
pub trait ReverbTabHost: Send + Sync + 'static {
    fn reverb_tab(&self) -> u8;
    fn set_reverb_tab(&self, tab: u8);
}

/// Shared `Reverb` FX Unit body (`80 px` scope + `18 px` `MAIN | TANK | EQ` tab bar +
/// `20 px` `FREEZE` strip + constant-height `2×2` knob grid).
#[allow(clippy::too_many_arguments)]
pub fn build_reverb_fx_unit_body<L, R, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    ui_rev_lens: R,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    tab_host: Arc<dyn ReverbTabHost>,
    mod_targets: Option<([ModDestination; 12], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    R: Lens<Target = u64> + Clone,
    Params: Send + Sync + 'static,
    U: ReverbUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    let scope_h = tokens::fx_unit_scope_height(FxType::Reverb);
    let main_defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::Reverb);
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::Reverb);
    let tank_defs = jishyn_dsp::FxSlotParams::default_extra_params_for_type(FxType::Reverb);

    let rev_tabs = ui_rev_lens.clone();
    let rev_grid = ui_rev_lens;
    let host_tabs = tab_host.clone();
    let host_grid = tab_host;

    let lens_freeze = params_lens.clone();
    let p_freeze = params.clone();

    VStack::new(cx, move |cx| {
        // 1. 80 px scope visualizer (zero on-scope controls)
        FxSlotVisualizer::new(cx, scope_provider)
            .hoverable(false)
            .width(Stretch(1.0))
            .height(Pixels(scope_h));

        // 2. 18 px MAIN | TANK | EQ tab bar
        HStack::new(cx, move |cx| {
            const TAB_LABELS: [&str; 3] = ["MAIN", "TANK", "EQ"];
            for (idx, label) in TAB_LABELS.iter().enumerate() {
                let tab_idx = idx as u8;
                let h_click = host_tabs.clone();
                let h_cls = host_tabs.clone();
                Button::new(
                    cx,
                    move |cx| {
                        h_click.set_reverb_tab(tab_idx);
                        cx.emit(UiKitEvent::ModUiChanged);
                    },
                    move |cx| bold_label(cx, *label, "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    rev_tabs
                        .clone()
                        .map(move |_| h_cls.reverb_tab().min(2) == tab_idx),
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::PILL_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::PILL_H));

        // 3. 20 px constant-height FREEZE context strip
        HStack::new(cx, move |cx| {
            let p_btn = p_freeze.clone();
            let gui_btn = gui_context.clone();
            Button::new(
                cx,
                move |cx| {
                    let setter = ParamSetter::new(gui_btn.as_ref());
                    let p = unit_params.freeze(&p_btn);
                    let next = !p.value();
                    setter.begin_set_parameter(p);
                    setter.set_parameter(p, next);
                    setter.end_set_parameter(p);
                    cx.emit(UiKitEvent::ModUiChanged);
                },
                |cx| bold_label(cx, "FREEZE", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                lens_freeze
                    .clone()
                    .map(move |p| unit_params.freeze(p).value()),
            )
            .width(Pixels(56.0))
            .height(Pixels(tokens::CONTROL_H));

            let readout_text = lens_freeze.map(move |p| {
                if unit_params.freeze(p).value() {
                    "FROZEN".to_string()
                } else {
                    format_reverb_decay_secs(reverb_decay_secs(unit_params.param(p, 0).value()))
                }
            });
            HStack::new(cx, move |cx| {
                bold_label(cx, readout_text, "knob-readout-text")
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .child_space(Stretch(1.0));
            })
            .class("knob-readout-box")
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 4. 2×2 knob grid switching between MAIN (0..4), TANK (8..12), and EQ (4..8)
        Binding::new(
            cx,
            rev_grid.map(move |_| host_grid.reverb_tab().min(2)),
            move |cx, tab_lens| {
                let tab = tab_lens.get(cx);
                let (is_eq, mb_tab, defs, base_idx) = match tab {
                    1 => (false, 1_u8, tank_defs, 8_usize),
                    2 => (true, 0_u8, eq_defs, 4_usize),
                    _ => (false, 0_u8, main_defs, 0_usize),
                };
                let tab_mod = mod_targets.as_ref().map(|(dests, host, tag)| {
                    (
                        [
                            dests[base_idx],
                            dests[base_idx + 1],
                            dests[base_idx + 2],
                            dests[base_idx + 3],
                        ],
                        host.clone(),
                        *tag,
                    )
                });
                build_2x2_knob_grid_tab(
                    cx,
                    FxType::Reverb,
                    is_eq,
                    mb_tab,
                    [false; 4],
                    defs,
                    knob_sz,
                    params_lens.clone(),
                    params.clone(),
                    move |p| unit_params.enabled(p),
                    move |p, idx| unit_params.param(p, base_idx + idx),
                    tab_mod,
                );
            },
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
