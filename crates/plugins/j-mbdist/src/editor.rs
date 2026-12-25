//! Expanded standalone J-MBDist workstation.

use crate::JMbDistParams;
use jishyn_dsp::{
    FxSlotParams, FxType, mb_ordered_xover_hz,
    mod_matrix::{FX_SCOPE_LEN, FxScopeRing},
};
use jishyn_ui::{
    controls::{
        bold_label, build_inline_pill_cell, build_multi_sectioned_enum_dropdown,
        build_sectioned_enum_dropdown,
    },
    fx_units::{
        DISTORTION_MODE_CATEGORIES, DistortionModeParam, ExpandedStandaloneHeaderSpec,
        MB_DIST_MODE_ITEMS, MultibandDistUnitParams, StandaloneFxUiData,
        build_expanded_standalone_shell, create_standalone_fx_editor,
        expanded_standalone_default_state, format_distortion_drive_value,
        format_fx_slot_param_value, format_hz, fx_slot_param_label, mb_band_default_norm,
    },
    scopes::{
        FxSlotScopeSnapshot, FxSlotVisualizer, MbBandScopeSnapshot, MultibandXoverDragOverlay,
        MultibandXoverHost,
    },
    shell::UiKitEvent,
    theme::ThemePalette,
    tokens::*,
    widgets::{KnobDimExt, LedToggleSwitch, RotaryKnob, ValueFormatter},
};
use nih_plug::prelude::{BoolParam, Editor, EnumParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::{ViziaState, vizia::prelude::*};
use std::sync::Arc;

type Ui = StandaloneFxUiData<JMbDistParams>;
pub fn mbdist_window_size() -> (u32, u32) {
    (MBDIST_WINDOW_W, MBDIST_WINDOW_H)
}
pub fn default_state() -> Arc<ViziaState> {
    expanded_standalone_default_state(MBDIST_WINDOW_W, MBDIST_WINDOW_H)
}

#[derive(Clone, Copy)]
struct StandaloneMbDistParams;

impl MultibandDistUnitParams<JMbDistParams> for StandaloneMbDistParams {
    fn enabled<'a>(&self, p: &'a JMbDistParams) -> &'a BoolParam {
        &p.enabled
    }
    fn low_xover<'a>(&self, p: &'a JMbDistParams) -> &'a FloatParam {
        &p.low_xover
    }
    fn high_xover<'a>(&self, p: &'a JMbDistParams) -> &'a FloatParam {
        &p.high_xover
    }
    fn out_gain<'a>(&self, p: &'a JMbDistParams) -> &'a FloatParam {
        &p.out_gain
    }
    fn mix<'a>(&self, p: &'a JMbDistParams) -> &'a FloatParam {
        &p.mix
    }
    fn band_enabled<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a BoolParam {
        &p.band(band).enabled
    }
    fn band_solo<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a BoolParam {
        &p.band(band).solo
    }
    fn band_mode<'a>(
        &self,
        p: &'a JMbDistParams,
        band: usize,
    ) -> &'a EnumParam<DistortionModeParam> {
        &p.band(band).mode
    }
    fn band_drive<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a FloatParam {
        &p.band(band).drive
    }
    fn band_bias<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a FloatParam {
        &p.band(band).bias
    }
    fn band_level<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a FloatParam {
        &p.band(band).level
    }
    fn band_mix<'a>(&self, p: &'a JMbDistParams, band: usize) -> &'a FloatParam {
        &p.band(band).mix
    }
}

const UNIT: StandaloneMbDistParams = StandaloneMbDistParams;
#[derive(Clone)]
struct Workstation {
    params: Arc<JMbDistParams>,
    gui: Arc<dyn GuiContext>,
}

impl MultibandXoverHost for Workstation {
    fn xover_norms(&self) -> (f32, f32) {
        (self.xover(0).value(), self.xover(1).value())
    }
    fn begin_xover(&self, handle: usize) {
        ParamSetter::new(self.gui.as_ref()).begin_set_parameter(self.xover(handle));
    }
    fn set_xover(&self, handle: usize, norm: f32) {
        ParamSetter::new(self.gui.as_ref()).set_parameter(self.xover(handle), norm);
    }
    fn end_xover(&self, handle: usize) {
        ParamSetter::new(self.gui.as_ref()).end_set_parameter(self.xover(handle));
    }
    fn select_band_tab(&self, _tab: u8) {}
}

fn modes(p: &JMbDistParams) -> [DistortionModeParam; 3] {
    std::array::from_fn(|i| UNIT.band_mode(p, i).value())
}

impl Workstation {
    fn xover(&self, handle: usize) -> &FloatParam {
        if handle == 0 {
            UNIT.low_xover(&self.params)
        } else {
            UNIT.high_xover(&self.params)
        }
    }

    fn set_modes(&self, cx: &mut EventContext, mode: DistortionModeParam) {
        let setter = ParamSetter::new(self.gui.as_ref());
        for i in 0..3 {
            let p = UNIT.band_mode(&self.params, i);
            setter.begin_set_parameter(p);
            setter.set_parameter(p, mode);
            setter.end_set_parameter(p);
        }
        cx.emit(UiKitEvent::ModValChanged);
    }

    fn all_modes(&self, cx: &mut Context) {
        let text = Ui::params.map(|p| {
            let [a, b, c] = modes(p);
            if a == b && b == c {
                MB_DIST_MODE_ITEMS
                    .iter()
                    .find(|item| item.1 == a)
                    .map(|item| item.0)
                    .unwrap_or_else(|| a.short_label())
                    .to_string()
            } else {
                format!(
                    "{} / {} / {}",
                    a.short_label(),
                    b.short_label(),
                    c.short_label()
                )
            }
        });
        let params = self.params.clone();
        let step = self.clone();
        let select = self.clone();
        build_multi_sectioned_enum_dropdown(
            cx,
            text,
            move || {
                let [a, b, c] = modes(&params);
                a == b && b == c
            },
            move |cx, delta| {
                let [a, b, c] = modes(&step.params);
                if a != b || b != c {
                    return;
                }
                if let Some(idx) = MB_DIST_MODE_ITEMS.iter().position(|item| item.1 == a) {
                    let next = idx
                        .saturating_add_signed(delta)
                        .min(MB_DIST_MODE_ITEMS.len() - 1);
                    if next != idx {
                        step.set_modes(cx, MB_DIST_MODE_ITEMS[next].1);
                    }
                }
            },
            move |cx, val| select.set_modes(cx, val),
            DISTORTION_MODE_CATEGORIES,
        )
        .name("mb-all")
        .width(Pixels(MBDIST_MODE_W))
        .height(Pixels(CONTROL_H));
    }

    fn scope(&self, cx: &mut Context, ring: Arc<FxScopeRing>) {
        VStack::new(cx, |cx| {
            HStack::new(cx, |cx| {
                bold_label(cx, "CROSSOVER", "mini-label")
                    .width(Auto)
                    .height(Stretch(1.0))
                    .child_space(Stretch(1.0));
                HStack::new(cx, |cx| {
                    let text = Ui::params.map(|p| {
                        let (lo, hi) = mb_ordered_xover_hz(
                            UNIT.low_xover(p).value(),
                            UNIT.high_xover(p).value(),
                        );
                        format!("LOW {}  •  HIGH {}", format_hz(lo), format_hz(hi))
                    });
                    bold_label(cx, text, "knob-readout-text")
                        .width(Stretch(1.0))
                        .height(Stretch(1.0))
                        .child_space(Stretch(1.0));
                })
                .class("knob-readout-box")
                .width(Pixels(MBDIST_READOUT_W))
                .height(Pixels(CONTROL_H));
                Element::new(cx).width(Stretch(1.0));
                bold_label(cx, "ALL", "mini-label")
                    .width(Auto)
                    .height(Stretch(1.0))
                    .child_space(Stretch(1.0));
                self.all_modes(cx);
            })
            .height(Pixels(CONTROL_H))
            .col_between(Pixels(SPACE_MD));
            ZStack::new(cx, |cx| {
                let p_scope = self.params.clone();
                FxSlotVisualizer::new(cx, move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::MultibandDist,
                        eff_p: [
                            p_scope.low_xover.value(),
                            p_scope.high_xover.value(),
                            p_scope.out_gain.value(),
                            p_scope.mix.value(),
                        ],
                        mb_xover_p1: p_scope.low_xover.value(),
                        mb_xover_p2: p_scope.high_xover.value(),
                        mb_tab: 0,
                        mb_bands: std::array::from_fn(|b| {
                            let mb = p_scope.band(b);
                            MbBandScopeSnapshot {
                                enabled: mb.enabled.value(),
                                solo: mb.solo.value(),
                                drive: mb.drive.value().clamp(0.0, 1.0),
                                level: mb.level.value(),
                            }
                        }),
                        pre,
                        post,
                        activity: act,
                        stack: p_scope.stack.value().clamp(1, 4) as u8,
                        ..FxSlotScopeSnapshot::default()
                    }
                })
                .hoverable(false)
                .width(Stretch(1.0))
                .height(Stretch(1.0));
                MultibandXoverDragOverlay::new(cx, Arc::new(self.clone()))
                    .position_type(PositionType::SelfDirected)
                    .top(Pixels(0.0))
                    .bottom(Pixels(0.0))
                    .left(Pixels(0.0))
                    .right(Pixels(0.0));
            })
            .height(Pixels(MBDIST_SCOPE_H))
            .width(Stretch(1.0));
        })
        .class("hardware-module")
        .height(Pixels(MBDIST_SCOPE_CARD_H))
        .child_space(Pixels(CARD_PAD))
        .row_between(Pixels(SPACE_MD));
    }

    fn solo(&self, cx: &mut EventContext, band: usize) {
        let setter = ParamSetter::new(self.gui.as_ref());
        let current = std::array::from_fn(|i| UNIT.band_solo(&self.params, i).value());
        let targets = solo_targets(current, band, cx.modifiers().contains(Modifiers::SHIFT));
        for (i, target) in targets.into_iter().enumerate() {
            if target != current[i] {
                let param = UNIT.band_solo(&self.params, i);
                setter.begin_set_parameter(param);
                setter.set_parameter(param, target);
                setter.end_set_parameter(param);
            }
        }
        cx.emit(UiKitEvent::ModUiChanged);
    }

    fn knob(&self, cx: &mut Context, band: Option<usize>, idx: usize) {
        let tab = u8::from(band.is_some());
        let ty = FxType::MultibandDist;
        let title = fx_slot_param_label(ty, false, false, tab, idx);
        let (size, bipolar, default) = if band.is_some() {
            (KNOB_FX_UNIT_2X2, idx == 1, mb_band_default_norm(idx))
        } else {
            (
                KNOB_PANEL,
                idx == 2,
                FxSlotParams::default_params_for_type(ty)[idx],
            )
        };
        let formatter: ValueFormatter = if let Some(b) = band.filter(|_| idx == 0) {
            let params = self.params.clone();
            Arc::new(move |norm, _| {
                format_distortion_drive_value(UNIT.band_mode(&params, b).value().into(), norm)
            })
        } else {
            Arc::new(move |norm, _| format_fx_slot_param_value(ty, false, tab, idx, norm))
        };
        VStack::new(cx, |cx| {
            bold_label(cx, title, "knob-title")
                .width(Stretch(1.0))
                .height(Pixels(KNOB_TITLE_H))
                .child_space(Stretch(1.0));
            RotaryKnob::new_with_opt_mod_formatter(
                cx,
                Ui::params,
                move |p: &Arc<JMbDistParams>| match (band, idx) {
                    (Some(b), 0) => UNIT.band_drive(p, b),
                    (Some(b), 1) => UNIT.band_bias(p, b),
                    (Some(b), 2) => UNIT.band_level(p, b),
                    (Some(b), _) => UNIT.band_mix(p, b),
                    (None, 0) => UNIT.low_xover(p),
                    (None, 1) => UNIT.high_xover(p),
                    (None, 2) => UNIT.out_gain(p),
                    (None, _) => UNIT.mix(p),
                },
                bipolar,
                None,
                Some(formatter),
            )
            .default_norm(Some(default))
            .enabled_by(self.params.clone(), move |p| {
                UNIT.enabled(p).value() && band.is_none_or(|b| UNIT.band_enabled(p, b).value())
            })
            .width(Pixels(size))
            .height(Pixels(size))
            .left(Stretch(1.0))
            .right(Stretch(1.0));
        })
        .class("knob-cell")
        .width(Stretch(1.0))
        .height(Auto)
        .row_between(Pixels(SPACE_XS));
    }

    fn band(&self, cx: &mut Context, b: usize, title: &'static str) {
        VStack::new(cx, |cx| {
            HStack::new(cx, |cx| {
                LedToggleSwitch::new(cx, Ui::params, move |p| UNIT.band_enabled(p, b), "", "")
                    .width(Pixels(FX_UNIT_LED_W))
                    .height(Pixels(FX_UNIT_ARROW_H))
                    .top(Stretch(1.0))
                    .bottom(Stretch(1.0));
                bold_label(cx, title, "module-title")
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));
                let host = self.clone();
                Button::new(
                    cx,
                    move |cx| host.solo(cx, b),
                    |cx| bold_label(cx, "S", "fx-subtab-lbl").hoverable(false),
                )
                .name(["low-solo", "mid-solo", "high-solo"][b])
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    Ui::params.map(move |p| UNIT.band_solo(p, b).value()),
                )
                .width(Pixels(MBDIST_SOLO_W))
                .height(Pixels(CONTROL_H));
            })
            .height(Pixels(CONTROL_H))
            .col_between(Pixels(SPACE_SM));
            build_sectioned_enum_dropdown(
                cx,
                Ui::params,
                self.params.clone(),
                self.gui.clone(),
                move |p: &Arc<JMbDistParams>| UNIT.band_mode(p, b),
                MB_DIST_MODE_ITEMS,
                &[],
                DISTORTION_MODE_CATEGORIES,
            )
            .name(["low-mode", "mid-mode", "high-mode"][b])
            .width(Stretch(1.0))
            .height(Pixels(CONTROL_H));
            VStack::new(cx, |cx| {
                for row in 0..2 {
                    HStack::new(cx, |cx| {
                        self.knob(cx, Some(b), row * 2);
                        self.knob(cx, Some(b), row * 2 + 1);
                    })
                    .height(Stretch(1.0));
                }
            })
            .row_between(Pixels(SPACE_MD))
            .top(Pixels(SPACE_SM))
            .bottom(Pixels(SPACE_SM))
            .height(Stretch(1.0));
        })
        .class("hardware-module")
        .toggle_class(
            "module-disabled",
            Ui::params.map(move |p| !UNIT.enabled(p).value() || !UNIT.band_enabled(p, b).value()),
        )
        .child_space(Pixels(CARD_PAD))
        .row_between(Pixels(SPACE_MD))
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    }
    fn master(&self, cx: &mut Context) {
        HStack::new(cx, |cx| {
            for (bank, title) in ["CROSSOVER", "MASTER"].into_iter().enumerate() {
                if bank == 1 {
                    Element::new(cx)
                        .class("seg-tab-sep")
                        .width(Pixels(MBDIST_DIVIDER_W))
                        .height(Stretch(1.0));
                }
                VStack::new(cx, |cx| {
                    bold_label(cx, title, "mini-label")
                        .height(Pixels(MBDIST_BANK_TITLE_H))
                        .width(Stretch(1.0))
                        .child_space(Stretch(1.0));
                    HStack::new(cx, |cx| {
                        self.knob(cx, None, bank * 2);
                        self.knob(cx, None, bank * 2 + 1);
                    });
                })
                .width(Stretch(1.0))
                .row_between(Pixels(SPACE_SM));
            }
        })
        .class("hardware-module")
        .toggle_class(
            "module-disabled",
            Ui::params.map(|p| !UNIT.enabled(p).value()),
        )
        .height(Pixels(MBDIST_MASTER_H))
        .child_space(Pixels(CARD_PAD))
        .col_between(Pixels(SPACE_MD));
    }
}
fn solo_targets(mut current: [bool; 3], band: usize, multi: bool) -> [bool; 3] {
    if multi {
        current[band] = !current[band];
        return current;
    }
    let exclusive = std::array::from_fn(|i| i == band);
    if current == exclusive {
        [false; 3]
    } else {
        exclusive
    }
}

pub fn build_mbdist_ui(
    cx: &mut Context,
    params: Arc<JMbDistParams>,
    gui_context: Arc<dyn GuiContext>,
    scope_ring: Arc<FxScopeRing>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    let host = Workstation {
        params: params.clone(),
        gui: gui_context,
    };
    build_expanded_standalone_shell(
        cx,
        ExpandedStandaloneHeaderSpec {
            header_title: "J-MBDIST",
            width: MBDIST_WINDOW_W,
            height: MBDIST_WINDOW_H,
        },
        params,
        initial_theme,
        initial_scale_pct,
        persist_settings,
        |cx| {
            LedToggleSwitch::new(cx, Ui::params, |p| &p.enabled, "", "")
                .width(Pixels(FX_UNIT_LED_W))
                .height(Pixels(FX_UNIT_ARROW_H))
                .top(Stretch(1.0))
                .bottom(Stretch(1.0));
            HStack::new(cx, |cx| {
                build_inline_pill_cell(cx, Ui::params, |p| &p.stack, "STK", 4, 1.0)
                    .class("stk-pill");
            })
            .width(Pixels(FX_UNIT_STACK_W))
            .height(Pixels(CONTROL_H))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));
        },
        move |cx| {
            VStack::new(cx, |cx| {
                host.scope(cx, scope_ring.clone());
                HStack::new(cx, |cx| {
                    for (b, title) in ["LOW", "MID", "HIGH"].into_iter().enumerate() {
                        host.band(cx, b, title);
                    }
                })
                .height(Pixels(MBDIST_BAND_H))
                .col_between(Pixels(SPACE_MD));
                host.master(cx);
            })
            .row_between(Pixels(SPACE_LG));
        },
    );
}
pub fn create(
    params: Arc<JMbDistParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_mbdist_ui(
            cx,
            params.clone(),
            gui_context,
            scope_ring.clone(),
            pal,
            scale_pct,
            true,
        );
    })
}

#[test]
fn solo_clicks_toggle_or_replace_the_selection() {
    let low = solo_targets([false; 3], 0, false);
    assert_eq!(low, [true, false, false]);
    let both = solo_targets(low, 2, true);
    assert_eq!(both, [true, false, true]);
    assert_eq!(solo_targets(both, 2, true), low);
    assert_eq!(solo_targets(both, 0, false), low);
    assert_eq!(solo_targets(low, 1, false), [false, true, false]);
    assert_eq!(solo_targets(low, 0, false), [false; 3]);
}
