//! Shared `200 px` variable-height FX Unit view for `OTT` (`64 px` live 3-band gain-delta scope +
//! `18 px` `MAIN | BANDS` tab bar + constant-height 2-row knob area: `2×2` on `MAIN`, 3×2 on `BANDS`).

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, FloatParam};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::bold_label;
use crate::scopes::{FxSlotScopeSnapshot, FxSlotVisualizer};
use crate::shell::ModUiHost;
use crate::tokens;
use crate::widgets::{KnobDimExt, RotaryKnob, ValueFormatter};

use super::simple_units::{FxSubTabHost, build_2x2_knob_grid};
use super::{format_fx_slot_param_value, fx_slot_param_label};

/// Parameter projection trait for the shared `OTT` FX Unit view.
/// Implemented by both standalone `j-ott` and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait OttUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    /// `idx` in `0..4` = `MAIN` (`DEPTH`, `TIME`, `IN GAIN`, `OUT GN`),
    /// `4..8` = `BANDS` (`UPWD`, `DNWD`, `LOW`, `MID`),
    /// `8` = HIGH (extra[0]), `9` = LOOK (extra[1], unmodulated).
    fn param<'a>(&self, p: &'a Params, idx: usize) -> &'a FloatParam;
}

/// Shared `OTT` FX Unit body (`64 px` 3-band scope + `18 px` `MAIN | BANDS` tab bar
/// + constant-height `MAIN` `2×2` / `BANDS` `3×2` knob grid).
#[allow(clippy::too_many_arguments)]
pub fn build_ott_fx_unit_body<L, R, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    ui_rev_lens: R,
    params: Arc<Params>,
    unit_params: U,
    tab_host: Arc<dyn FxSubTabHost>,
    mod_targets: Option<([ModDestination; 9], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    R: Lens<Target = u64> + Clone,
    Params: Send + Sync + 'static,
    U: OttUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    let main_defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::Ott);
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::Ott);
    let extra_defs = jishyn_dsp::FxSlotParams::default_extra_params_for_type(FxType::Ott);
    let scope_h = tokens::fx_unit_scope_height(FxType::Ott);

    let rev_tabs = ui_rev_lens.clone();
    let rev_grid = ui_rev_lens;
    let host_tabs = tab_host.clone();
    let host_grid = tab_host;

    VStack::new(cx, move |cx| {
        // 1. Live 64 px 3-band gain-delta scope
        FxSlotVisualizer::new(cx, scope_provider)
            .width(Stretch(1.0))
            .height(Pixels(scope_h));

        // 2. 18 px MAIN | BANDS tab bar
        super::simple_units::build_fx_tabs(cx, rev_tabs, host_tabs, "BANDS");

        // 3. Constant-height knob grid switching between MAIN (0..4) and BANDS (4..10)
        Binding::new(
            cx,
            rev_grid.map(move |_| host_grid.is_subtab()),
            move |cx, is_bands_lens| {
                if !is_bands_lens.get(cx) {
                    let tab_mod = mod_targets.as_ref().map(|(dests, host, tag)| {
                        ([dests[0], dests[1], dests[2], dests[3]], host.clone(), *tag)
                    });
                    build_2x2_knob_grid(
                        cx,
                        FxType::Ott,
                        false,
                        [false, false, true, true],
                        main_defs,
                        knob_sz,
                        params_lens.clone(),
                        params.clone(),
                        move |p: &Params| unit_params.enabled(p),
                        move |p: &Params, idx: usize| unit_params.param(p, idx),
                        tab_mod,
                    );
                } else {
                    let lens_tab = params_lens.clone();
                    let p_tab = params.clone();
                    let mod_tab = mod_targets.clone();

                    VStack::new(cx, move |cx| {
                        // UPWD, DNWD, LOOK above LOW, MID, HIGH.
                        for (indices, bipolar) in [([4, 5, 9], false), ([6, 7, 8], true)] {
                            let lens_row = lens_tab.clone();
                            let p_row = p_tab.clone();
                            let mod_row = mod_tab.clone();
                            HStack::new(cx, move |cx| {
                                for p_idx in indices {
                                    let is_eq = p_idx < 8;
                                    let mb_tab = u8::from(!is_eq);
                                    let fmt_idx = p_idx % 4;
                                    let title = fx_slot_param_label(
                                        FxType::Ott,
                                        is_eq,
                                        false,
                                        mb_tab,
                                        fmt_idx,
                                    );
                                    let formatter: ValueFormatter =
                                        Arc::new(move |norm: f32, _| {
                                            format_fx_slot_param_value(
                                                FxType::Ott,
                                                is_eq,
                                                mb_tab,
                                                fmt_idx,
                                                norm,
                                            )
                                        });
                                    let lens_k = lens_row.clone();
                                    let p_dim = p_row.clone();
                                    let mod_cell =
                                        mod_row.as_ref().and_then(|(dests, host, tag)| {
                                            dests.get(p_idx).map(|&dest| (dest, host.clone(), *tag))
                                        });
                                    let def_val = if p_idx < 8 {
                                        eq_defs[p_idx - 4]
                                    } else {
                                        extra_defs[fmt_idx]
                                    };

                                    VStack::new(cx, move |cx| {
                                        bold_label(cx, title, "knob-title")
                                            .width(Stretch(1.0))
                                            .height(Pixels(tokens::KNOB_TITLE_H))
                                            .child_space(Stretch(1.0));

                                        RotaryKnob::new_with_opt_mod_formatter(
                                            cx,
                                            lens_k,
                                            move |p: &Arc<Params>| {
                                                unit_params.param(p.as_ref(), p_idx)
                                            },
                                            bipolar,
                                            mod_cell,
                                            Some(formatter),
                                        )
                                        .default_norm(Some(def_val))
                                        .enabled_by(p_dim, move |p| unit_params.enabled(p).value())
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
                            })
                            .col_between(Pixels(0.0))
                            .width(Stretch(1.0))
                            .height(Auto);
                        }
                    })
                    .class("fx-unit-2x2")
                    .row_between(Pixels(tokens::SPACE_MD))
                    .top(Pixels(tokens::FX_UNIT_2X2_TOP_PAD))
                    .bottom(Pixels(tokens::FX_UNIT_2X2_BOTTOM_PAD))
                    .width(Stretch(1.0))
                    .height(Auto);
                }
            },
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
