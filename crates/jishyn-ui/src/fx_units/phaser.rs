//! Shared `200 px` variable-height FX Unit view for `Phaser` (`58 px` scope +
//! `18 px` `MAIN | MOD` tab bar + `20 px` `POLES` dropdown strip + equidistant `2×2` knob grid).

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::{bold_label, build_prefixed_enum_dropdown};
use crate::scopes::{FxSlotScopeSnapshot, FxSlotVisualizer};
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;

use super::params::{PHASER_POLE_ITEMS, PhaserPolesParam};
use super::simple_units::{FxSubTabHost, build_2x2_knob_grid};

/// Parameter projection trait for the shared `Phaser` FX Unit view (with `POLES` selector).
pub trait PhaserUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn poles<'a>(&self, p: &'a Params) -> &'a EnumParam<PhaserPolesParam>;
    /// `idx` in `0..4` = `MAIN` tab (`RATE`, `DEPTH`, `FREQ`, `MIX`),
    /// `4..8` = `MOD` tab (`FEEDBK`, `PHASE`, `LOW CUT`, `HIGH CUT`).
    fn param<'a>(&self, p: &'a Params, idx: usize) -> &'a FloatParam;
}

/// Shared `Phaser` FX Unit body (`58 px` scope + `18 px` `MAIN | MOD` tab bar +
/// `20 px` `POLES` dropdown strip + constant-height `2×2` knob grid).
#[allow(clippy::too_many_arguments)]
pub fn build_phaser_fx_unit_body<L, R, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    ui_rev_lens: R,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    tab_host: Arc<dyn FxSubTabHost>,
    mod_targets: Option<([ModDestination; 8], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    R: Lens<Target = u64> + Clone,
    Params: Send + Sync + 'static,
    U: PhaserUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    let scope_h = tokens::fx_unit_scope_height(FxType::Phaser);
    let main_defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::Phaser);
    let sub_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::Phaser);

    let rev_tabs = ui_rev_lens.clone();
    let rev_grid = ui_rev_lens;
    let host_tabs = tab_host.clone();
    let host_grid = tab_host;

    VStack::new(cx, move |cx| {
        // 1. 58 px scope visualizer (zero on-scope controls)
        FxSlotVisualizer::new(cx, scope_provider)
            .hoverable(false)
            .width(Stretch(1.0))
            .height(Pixels(scope_h));

        // 2. 18 px MAIN | MOD tab bar
        HStack::new(cx, move |cx| {
            let h_main_click = host_tabs.clone();
            let h_main_cls = host_tabs.clone();
            Button::new(
                cx,
                move |cx| {
                    h_main_click.set_subtab(false);
                    cx.emit(UiKitEvent::ModUiChanged);
                },
                |cx| bold_label(cx, "MAIN", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                rev_tabs.clone().map(move |_| !h_main_cls.is_subtab()),
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::PILL_H));

            let h_sub_click = host_tabs.clone();
            let h_sub_cls = host_tabs;
            Button::new(
                cx,
                move |cx| {
                    h_sub_click.set_subtab(true);
                    cx.emit(UiKitEvent::ModUiChanged);
                },
                |cx| bold_label(cx, "MOD", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                rev_tabs.map(move |_| h_sub_cls.is_subtab()),
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::PILL_H));
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::PILL_H));

        // 3. 20 px constant-height POLES dropdown strip
        build_prefixed_enum_dropdown(
            cx,
            params_lens.clone(),
            params.clone(),
            gui_context,
            move |p: &Arc<Params>| unit_params.poles(p),
            PHASER_POLE_ITEMS,
            "POLES ",
        )
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 4. 2×2 knob grid switching between MAIN (0..4) and MOD (4..8)
        Binding::new(
            cx,
            rev_grid.map(move |_| host_grid.is_subtab()),
            move |cx, sub_lens| {
                let is_sub = sub_lens.get(cx);
                let base = if is_sub { 4 } else { 0 };
                let defs = if is_sub { sub_defs } else { main_defs };
                let bipolar = if is_sub {
                    [true, false, false, false]
                } else {
                    [false; 4]
                };
                let mod_slice = mod_targets.as_ref().map(|(dests, host, tag)| {
                    (
                        [
                            dests[base],
                            dests[base + 1],
                            dests[base + 2],
                            dests[base + 3],
                        ],
                        host.clone(),
                        *tag,
                    )
                });
                build_2x2_knob_grid(
                    cx,
                    FxType::Phaser,
                    is_sub,
                    bipolar,
                    defs,
                    knob_sz,
                    params_lens.clone(),
                    params.clone(),
                    move |p| unit_params.enabled(p),
                    move |p, idx| unit_params.param(p, base + idx),
                    mod_slice,
                );
            },
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
