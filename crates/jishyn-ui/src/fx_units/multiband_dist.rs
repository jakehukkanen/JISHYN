//! Shared `MB Dist` (3-band LR4 Multiband Distortion) FX Unit view and parameter contract,
//! consumed identically by both `JISHYN`'s 3-lane FX rack and the standalone `j-mbdist` plugin.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::{mb_ordered_xover_hz, FxType};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::{
    bold_label, build_multi_sectioned_enum_dropdown, build_sectioned_enum_dropdown,
};
use crate::scopes::{
    FxSlotScopeSnapshot, FxSlotVisualizer, MultibandXoverDragOverlay, MultibandXoverHost,
};
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;
use crate::widgets::{KnobDimExt, RotaryKnob, ValueFormatter};

use super::params::{DistortionModeParam, DISTORTION_MODE_CATEGORIES, MB_DIST_MODE_ITEMS};
use super::{
    format_distortion_drive_value, format_fx_slot_param_value, format_hz, fx_slot_param_label,
    mb_band_default_norm,
};

/// Parameter projection trait for the shared `MB Dist` FX Unit view.
/// Implemented as a tiny `Copy` marker/coordinate struct by both standalone `j-mbdist`
/// and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait MultibandDistUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn low_xover<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn high_xover<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn out_gain<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn mix<'a>(&self, p: &'a Params) -> &'a FloatParam;
    fn band_enabled<'a>(&self, p: &'a Params, band: usize) -> &'a BoolParam;
    fn band_solo<'a>(&self, p: &'a Params, band: usize) -> &'a BoolParam;
    fn band_mode<'a>(&self, p: &'a Params, band: usize) -> &'a EnumParam<DistortionModeParam>;
    fn band_drive<'a>(&self, p: &'a Params, band: usize) -> &'a FloatParam;
    fn band_bias<'a>(&self, p: &'a Params, band: usize) -> &'a FloatParam;
    fn band_level<'a>(&self, p: &'a Params, band: usize) -> &'a FloatParam;
    fn band_mix<'a>(&self, p: &'a Params, band: usize) -> &'a FloatParam;
}

/// Host abstraction for the active `MB Dist` editing tab (`0 = MAIN`, `1 = LOW`, `2 = MID`, `3 = HI`, `4 = XOV`).
pub trait MultibandTabHost: Send + Sync + 'static {
    fn mb_tab(&self) -> u8;
    fn set_mb_tab(&self, tab: u8);
}

struct UnitMbXoverHost<Params, U> {
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    tab_host: Arc<dyn MultibandTabHost>,
}

impl<Params, U> MultibandXoverHost for UnitMbXoverHost<Params, U>
where
    Params: Send + Sync + 'static,
    U: MultibandDistUnitParams<Params>,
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

    fn select_band_tab(&self, tab: u8) {
        self.tab_host.set_mb_tab(tab);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_mb_knob_cell<L, Params, FEnabled, FPick>(
    cx: &mut Context,
    title: &'static str,
    bipolar: bool,
    def_norm: f32,
    formatter: ValueFormatter,
    params_lens: L,
    params: Arc<Params>,
    is_enabled: FEnabled,
    pick_param: FPick,
    mod_cell: Option<(ModDestination, Arc<dyn ModUiHost>, u8)>,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    FEnabled: Fn(&Params) -> bool + Send + Sync + 'static,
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

#[allow(clippy::too_many_arguments)]
fn build_mb_tab_knob_cell<L, Params, U>(
    cx: &mut Context,
    mb_tab: u8,
    p_idx: usize,
    params_lens: L,
    params: Arc<Params>,
    unit_params: U,
    mod_targets: Option<([ModDestination; 16], Arc<dyn ModUiHost>, u8)>,
    global_defs: [f32; 4],
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    U: MultibandDistUnitParams<Params>,
{
    let mb_band = (1..=3).contains(&mb_tab).then(|| (mb_tab - 1) as usize);
    let title = fx_slot_param_label(FxType::MultibandDist, false, false, mb_tab, p_idx);
    let formatter: ValueFormatter = if let Some(band) = mb_band.filter(|_| p_idx == 0) {
        let p_fmt = params.clone();
        Arc::new(move |norm: f32, _off: Option<f32>| {
            let mode = unit_params.band_mode(&p_fmt, band).value().into();
            format_distortion_drive_value(mode, norm)
        })
    } else {
        Arc::new(move |norm: f32, _off: Option<f32>| {
            format_fx_slot_param_value(FxType::MultibandDist, false, mb_tab, p_idx, norm)
        })
    };
    let def_norm = if mb_band.is_some() {
        mb_band_default_norm(p_idx)
    } else {
        global_defs[p_idx]
    };
    let mod_cell = mod_targets.as_ref().map(|(dests, host, tag)| {
        let dest_idx = if mb_tab == 4 {
            p_idx
        } else {
            (mb_tab as usize).min(3) * 4 + p_idx
        };
        (dests[dest_idx], host.clone(), *tag)
    });

    if let Some(band) = mb_band {
        build_mb_knob_cell(
            cx,
            title,
            p_idx == 1,
            def_norm,
            formatter,
            params_lens,
            params,
            move |p| unit_params.enabled(p).value() && unit_params.band_enabled(p, band).value(),
            move |p: &Arc<Params>| match p_idx {
                0 => unit_params.band_drive(p, band),
                1 => unit_params.band_bias(p, band),
                2 => unit_params.band_level(p, band),
                _ => unit_params.band_mix(p, band),
            },
            mod_cell,
            knob_sz,
        );
    } else {
        build_mb_knob_cell(
            cx,
            title,
            p_idx == 2,
            def_norm,
            formatter,
            params_lens,
            params,
            move |p| unit_params.enabled(p).value(),
            move |p: &Arc<Params>| match p_idx {
                0 => unit_params.low_xover(p),
                1 => unit_params.high_xover(p),
                2 => unit_params.out_gain(p),
                _ => unit_params.mix(p),
            },
            mod_cell,
            knob_sz,
        );
    }
}

/// Shared `MB Dist` FX Unit body:
/// - Clean `80 px` 3-band LR4 scope with invisible `MultibandXoverDragOverlay`
/// - `20 px` all-bands distortion algorithm dropdown
/// - `20 px` permanent `[L][S]  [M][S]  [H][S]` band enable/solo strip
/// - `18 px` `[MAIN] [LOW] [MID] [HI] [XOV]` tab selector bar
/// - `20 px` context strip (live crossover Hz readout on `MAIN`/`XOV`, or band mode dropdown on `LOW`/`MID`/`HI`)
/// - Constant `150 px` knob grid (`3-over-2` on `MAIN`, `2×2` on `LOW`/`MID`/`HI`/`XOV`)
#[allow(clippy::too_many_arguments)]
pub fn build_multiband_dist_fx_unit_body<L, R, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    ui_rev_lens: R,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    tab_host: Arc<dyn MultibandTabHost>,
    mod_targets: Option<([ModDestination; 16], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    R: Lens<Target = u64> + Clone,
    Params: Send + Sync + 'static,
    U: MultibandDistUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    const BAND_SHORT_LABELS: [&str; 3] = ["L", "M", "H"];
    const MAIN_DRV_LABELS: [&str; 3] = ["LOW DRV", "MID DRV", "HI DRV"];
    const TAB_LABELS: [&str; 5] = ["MAIN", "LOW", "MID", "HI", "XOV"];

    let scope_h = tokens::fx_unit_scope_height(FxType::MultibandDist);
    let global_defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::MultibandDist);

    let lens_all_mode = params_lens.clone();
    let p_all_step = params.clone();
    let p_all_can_scroll = params.clone();
    let p_all_select = params.clone();
    let g_all_step = gui_context.clone();
    let g_all_select = gui_context.clone();

    let lens_strip = params_lens.clone();
    let p_strip = params.clone();
    let g_strip = gui_context.clone();

    let p_scope = params.clone();
    let g_scope = gui_context.clone();
    let tab_scope = tab_host.clone();

    let rev_tabs = ui_rev_lens.clone();
    let tab_bar_host = tab_host.clone();

    let lens_ctx = params_lens.clone();
    let rev_ctx = ui_rev_lens.clone();
    let p_ctx = params.clone();
    let g_ctx = gui_context;
    let tab_ctx = tab_host.clone();

    let rev_grid = ui_rev_lens;
    let tab_grid = tab_host;

    VStack::new(cx, move |cx| {
        // 1. Clean 80 px 3-band LR4 scope with invisible full-height crossover drag overlay
        ZStack::new(cx, move |cx| {
            FxSlotVisualizer::new(cx, scope_provider)
                .hoverable(false)
                .width(Stretch(1.0))
                .height(Stretch(1.0));

            MultibandXoverDragOverlay::new(
                cx,
                Arc::new(UnitMbXoverHost {
                    params: p_scope,
                    gui_context: g_scope,
                    unit_params,
                    tab_host: tab_scope,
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

        // 2. 20 px all-bands distortion algorithm dropdown
        let all_mode_text = lens_all_mode.map(move |p| {
            let m0 = unit_params.band_mode(p, 0).value();
            let m1 = unit_params.band_mode(p, 1).value();
            let m2 = unit_params.band_mode(p, 2).value();
            if m0 == m1 && m1 == m2 {
                MB_DIST_MODE_ITEMS
                    .iter()
                    .find(|&&(_, v)| v == m0)
                    .map(|&(lbl, _)| lbl.to_string())
                    .unwrap_or_else(|| m0.short_label().to_string())
            } else {
                format!(
                    "{} / {} / {}",
                    m0.short_label(),
                    m1.short_label(),
                    m2.short_label()
                )
            }
        });
        build_multi_sectioned_enum_dropdown(
            cx,
            all_mode_text,
            move || {
                let m0 = unit_params.band_mode(&p_all_can_scroll, 0).value();
                let m1 = unit_params.band_mode(&p_all_can_scroll, 1).value();
                let m2 = unit_params.band_mode(&p_all_can_scroll, 2).value();
                m0 == m1 && m1 == m2
            },
            move |cx, delta| {
                let m0 = unit_params.band_mode(&p_all_step, 0).value();
                let m1 = unit_params.band_mode(&p_all_step, 1).value();
                let m2 = unit_params.band_mode(&p_all_step, 2).value();
                if m0 != m1 || m1 != m2 {
                    return;
                }
                let Some(idx) = MB_DIST_MODE_ITEMS.iter().position(|&(_, v)| v == m0) else {
                    return;
                };
                let next_idx =
                    (idx as isize + delta).clamp(0, (MB_DIST_MODE_ITEMS.len() - 1) as isize)
                        as usize;
                if next_idx == idx {
                    return;
                }
                let next_val = MB_DIST_MODE_ITEMS[next_idx].1;
                let setter = ParamSetter::new(g_all_step.as_ref());
                for band in 0..3 {
                    let param = unit_params.band_mode(&p_all_step, band);
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, next_val);
                    setter.end_set_parameter(param);
                }
                cx.emit(UiKitEvent::ModValChanged);
            },
            move |cx, val| {
                let setter = ParamSetter::new(g_all_select.as_ref());
                for band in 0..3 {
                    let param = unit_params.band_mode(&p_all_select, band);
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, val);
                    setter.end_set_parameter(param);
                }
                cx.emit(UiKitEvent::ModValChanged);
            },
            DISTORTION_MODE_CATEGORIES,
        )
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 3. Permanent 20 px [L][S]  [M][S]  [H][S] band enable/solo strip
        HStack::new(cx, move |cx| {
            for (band, short_lbl) in BAND_SHORT_LABELS.iter().copied().enumerate() {
                let lens_band = lens_strip.clone();
                let p_band = p_strip.clone();
                let g_band = g_strip.clone();

                HStack::new(cx, move |cx| {
                    // [L] / [M] / [H]: band enable/bypass toggle
                    let p_en = p_band.clone();
                    let g_en = g_band.clone();
                    Button::new(
                        cx,
                        move |cx| {
                            let setter = ParamSetter::new(g_en.as_ref());
                            let p = unit_params.band_enabled(&p_en, band);
                            let next = !p.value();
                            setter.begin_set_parameter(p);
                            setter.set_parameter(p, next);
                            setter.end_set_parameter(p);
                            cx.emit(UiKitEvent::ModUiChanged);
                        },
                        move |cx| bold_label(cx, short_lbl, "fx-subtab-lbl").hoverable(false),
                    )
                    .class("fx-mb-side-btn")
                    .toggle_class(
                        "fx-subtab-active",
                        lens_band
                            .clone()
                            .map(move |p| unit_params.band_enabled(p, band).value()),
                    )
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));

                    // [S]: band solo toggle (Shift = multi-solo, click = exclusive solo)
                    let p_s = p_band;
                    let g_s = g_band;
                    Button::new(
                        cx,
                        move |cx| {
                            let setter = ParamSetter::new(g_s.as_ref());
                            let multi_solo = cx.modifiers().contains(Modifiers::SHIFT);
                            if multi_solo {
                                let p = unit_params.band_solo(&p_s, band);
                                let next = !p.value();
                                setter.begin_set_parameter(p);
                                setter.set_parameter(p, next);
                                setter.end_set_parameter(p);
                            } else {
                                let sole_active = unit_params.band_solo(&p_s, band).value()
                                    && (0..3).all(|i| {
                                        i == band || !unit_params.band_solo(&p_s, i).value()
                                    });
                                for i in 0..3 {
                                    let p = unit_params.band_solo(&p_s, i);
                                    let target = !sole_active && i == band;
                                    if p.value() != target {
                                        setter.begin_set_parameter(p);
                                        setter.set_parameter(p, target);
                                        setter.end_set_parameter(p);
                                    }
                                }
                            }
                            cx.emit(UiKitEvent::ModUiChanged);
                        },
                        |cx| bold_label(cx, "S", "fx-subtab-lbl").hoverable(false),
                    )
                    .class("fx-mb-side-btn")
                    .toggle_class(
                        "fx-subtab-active",
                        lens_band.map(move |p| unit_params.band_solo(p, band).value()),
                    )
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
                })
                .col_between(Pixels(tokens::SPACE_XS))
                .width(Stretch(1.0))
                .height(Pixels(tokens::CONTROL_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 4. 18 px 5-tab selector bar: [MAIN] [LOW] [MID] [HI] [XOV]
        HStack::new(cx, move |cx| {
            for (tab_idx, label) in TAB_LABELS.iter().copied().enumerate() {
                let tab_u8 = tab_idx as u8;
                let host_click = tab_bar_host.clone();
                let host_cls = tab_bar_host.clone();
                Button::new(
                    cx,
                    move |cx| {
                        host_click.set_mb_tab(tab_u8);
                        cx.emit(UiKitEvent::ModUiChanged);
                    },
                    move |cx| bold_label(cx, label, "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    rev_tabs
                        .clone()
                        .map(move |_| host_cls.mb_tab() == tab_u8),
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::PILL_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::PILL_H));

        // 5. Constant-height 20 px context strip: live crossover readout on MAIN/XOV, or Mode ▼ on LOW/MID/HI
        Binding::new(
            cx,
            rev_ctx.map(move |_| tab_ctx.mb_tab()),
            move |cx, tab_lens| {
                let mb_tab = tab_lens.get(cx);
                let lens_row = lens_ctx.clone();
                let p_row = p_ctx.clone();
                let g_row = g_ctx.clone();

                if mb_tab == 0 || mb_tab == 4 {
                    let xov_text = lens_row.map(move |p| {
                        let (lo_hz, hi_hz) = mb_ordered_xover_hz(
                            unit_params.low_xover(p).value(),
                            unit_params.high_xover(p).value(),
                        );
                        format!("LOW {}  •  HIGH {}", format_hz(lo_hz), format_hz(hi_hz))
                    });
                    HStack::new(cx, move |cx| {
                        bold_label(cx, xov_text, "knob-readout-text")
                            .width(Stretch(1.0))
                            .height(Stretch(1.0))
                            .child_space(Stretch(1.0));
                    })
                    .class("knob-readout-box")
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
                } else {
                    let band = (mb_tab - 1) as usize;
                    build_sectioned_enum_dropdown(
                        cx,
                        lens_row,
                        p_row,
                        g_row,
                        move |p: &Arc<Params>| unit_params.band_mode(p, band),
                        MB_DIST_MODE_ITEMS,
                        &[],
                        DISTORTION_MODE_CATEGORIES,
                    )
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
                }
            },
        );

        // 6. Constant 150 px knob grid: 3-over-2 on MAIN, 2×2 on LOW/MID/HI/XOV
        Binding::new(
            cx,
            rev_grid.map(move |_| tab_grid.mb_tab()),
            move |cx, tab_lens| {
                let mb_tab = tab_lens.get(cx);
                let lens_g = params_lens.clone();
                let p_g = params.clone();
                let mod_g = mod_targets.clone();

                VStack::new(cx, move |cx| {
                    if mb_tab == 0 {
                        // Row 1: 3× band drives (LOW DRV, MID DRV, HI DRV)
                        let lens_r1 = lens_g.clone();
                        let p_r1 = p_g.clone();
                        let mod_r1 = mod_g.clone();
                        HStack::new(cx, move |cx| {
                            for (band, title) in MAIN_DRV_LABELS.iter().copied().enumerate() {
                                let p_drv_fmt = p_r1.clone();
                                let drv_fmt: ValueFormatter =
                                    Arc::new(move |norm: f32, _off: Option<f32>| {
                                        let mode =
                                            unit_params.band_mode(&p_drv_fmt, band).value().into();
                                        format_distortion_drive_value(mode, norm)
                                    });
                                let mod_cell = mod_r1.as_ref().map(|(dests, host, tag)| {
                                    (dests[(band + 1) * 4], host.clone(), *tag)
                                });
                                build_mb_knob_cell(
                                    cx,
                                    title,
                                    false,
                                    mb_band_default_norm(0),
                                    drv_fmt,
                                    lens_r1.clone(),
                                    p_r1.clone(),
                                    move |p| {
                                        unit_params.enabled(p).value()
                                            && unit_params.band_enabled(p, band).value()
                                    },
                                    move |p: &Arc<Params>| unit_params.band_drive(p, band),
                                    mod_cell,
                                    knob_sz,
                                );
                            }
                        })
                        .col_between(Pixels(0.0))
                        .child_left(Pixels(tokens::SPACE_SM))
                        .child_right(Pixels(tokens::SPACE_SM))
                        .width(Stretch(1.0))
                        .height(Auto);

                        // Row 2: 2× global output controls (OUT GN, MIX)
                        HStack::new(cx, move |cx| {
                            for p_idx in 2..4 {
                                build_mb_tab_knob_cell(
                                    cx,
                                    0,
                                    p_idx,
                                    lens_g.clone(),
                                    p_g.clone(),
                                    unit_params,
                                    mod_g.clone(),
                                    global_defs,
                                    knob_sz,
                                );
                            }
                        })
                        .col_between(Pixels(0.0))
                        .child_left(Pixels(tokens::FX_UNIT_2X2_INSET_X))
                        .child_right(Pixels(tokens::FX_UNIT_2X2_INSET_X))
                        .width(Stretch(1.0))
                        .height(Auto);
                    } else {
                        for row in 0..2 {
                            let lens_r = lens_g.clone();
                            let p_r = p_g.clone();
                            let mod_r = mod_g.clone();
                            HStack::new(cx, move |cx| {
                                for col in 0..2 {
                                    let p_idx = row * 2 + col;
                                    build_mb_tab_knob_cell(
                                        cx,
                                        mb_tab,
                                        p_idx,
                                        lens_r.clone(),
                                        p_r.clone(),
                                        unit_params,
                                        mod_r.clone(),
                                        global_defs,
                                        knob_sz,
                                    );
                                }
                            })
                            .col_between(Pixels(0.0))
                            .child_left(Pixels(tokens::FX_UNIT_2X2_INSET_X))
                            .child_right(Pixels(tokens::FX_UNIT_2X2_INSET_X))
                            .width(Stretch(1.0))
                            .height(Auto);
                        }
                    }
                })
                .class("fx-unit-2x2")
                .row_between(Pixels(tokens::SPACE_MD))
                .top(Pixels(tokens::FX_UNIT_2X2_TOP_PAD))
                .bottom(Pixels(tokens::FX_UNIT_2X2_BOTTOM_PAD))
                .width(Stretch(1.0))
                .height(Auto);
            },
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
