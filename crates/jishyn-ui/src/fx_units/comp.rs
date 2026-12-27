//! Shared dynamics controls for the rack, modal editor and standalone workstation.
use super::params::{
    CurveDynamicsModeParam as Mode, CurvePolarityModeParam as Polarity,
    DetectorFilterModeParam as Filter,
};
use crate::{
    controls::{bold_label, build_segmented_tab_bar},
    fx_rack::{FxRackEvent, ModHook},
    scopes::DynamicsHistoryScope,
    shell::UiKitEvent,
    tokens::*,
    widgets::{KnobDimExt, RotaryKnob, TransferCurveEditor, TransferCurveEvent},
};
use jishyn_dsp::{
    CurveBandTelemetry, FxSlotParams, FxType, TransferCurve, mod_matrix::ModDestination,
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;

pub struct CompControls<'a> {
    pub enabled: &'a BoolParam,
    pub mode: &'a EnumParam<Mode>,
    pub polarity: &'a EnumParam<Polarity>,
    pub dc: &'a BoolParam,
    pub filter: &'a EnumParam<Filter>,
    pub external: Option<(&'a BoolParam, &'a BoolParam)>,
    pub values: [&'a FloatParam; 11],
}

pub trait CompUnitParams<P: Send + Sync + 'static>: Copy + Send + Sync + 'static {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone;
    fn controls(self, p: &P) -> CompControls<'_>;
    fn curve(self, p: &P) -> TransferCurve;
    fn write(self, p: &P, curve: TransferCurve);
}

pub struct CompPanel<P, A> {
    pub params: Arc<P>,
    pub gui: Arc<dyn GuiContext>,
    pub adapter: A,
    pub meters: Arc<CurveBandTelemetry>,
    pub targets: Option<([ModDestination; 11], ModHook, u8)>,
}
type Panel<P, A> = Arc<CompPanel<P, A>>;

pub fn default_norm(i: usize) -> f32 {
    match i {
        0..=3 => FxSlotParams::default_params_for_type(FxType::Comp)[i],
        4..=7 => FxSlotParams::default_eq_params_for_type(FxType::Comp)[i - 4],
        _ => FxSlotParams::default_extra_params_for_type(FxType::Comp)[i - 8],
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Snapshot(TransferCurve);
impl Data for Snapshot {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl<P: Send + Sync + 'static, A: CompUnitParams<P>> CompPanel<P, A> {
    fn controls(&self) -> CompControls<'_> {
        self.adapter.controls(&self.params)
    }
    fn set<T: Param>(&self, cx: &mut EventContext, param: &T, value: T::Plain) {
        let setter = ParamSetter::new(self.gui.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
        cx.emit(UiKitEvent::ModValChanged);
    }
    fn modes(self: &Arc<Self>, cx: &mut Context, compact: bool) {
        let a = self.adapter;
        let host = self.clone();
        let width = if compact { Pixels(74.) } else { Stretch(1.5) };
        build_segmented_tab_bar(
            cx,
            &[Mode::Comp, Mode::Shape],
            A::lens().map(move |p| a.controls(p).mode.value()),
            |v| if v == Mode::Comp { "COMP" } else { "SHP" },
            move |cx, v| host.set(cx, host.controls().mode, v),
        )
        .width(width)
        .height(Pixels(CONTROL_H));
        let host = self.clone();
        build_segmented_tab_bar(
            cx,
            &[Polarity::Sym, Polarity::Asym],
            A::lens().map(move |p| a.controls(p).polarity.value()),
            |v| if v == Polarity::Sym { "SYM" } else { "ASYM" },
            move |cx, v| {
                if host.controls().mode.value() == Mode::Shape {
                    host.set(cx, host.controls().polarity, v)
                }
            },
        )
        .disabled(A::lens().map(move |p| a.controls(p).mode.value() == Mode::Comp))
        .opacity(A::lens().map(move |p| {
            if a.controls(p).mode.value() == Mode::Comp {
                0.4
            } else {
                1.
            }
        }))
        .width(width)
        .height(Pixels(CONTROL_H));
    }
    fn editor(self: &Arc<Self>, cx: &mut Context, slot: Option<(usize, usize)>) {
        let a = self.adapter;
        let panel = self.clone();
        let dual = A::lens().map(move |p| {
            let c = a.controls(p);
            c.mode.value() == Mode::Shape && c.polarity.value() == Polarity::Asym
        });
        Binding::new(cx, dual, move |cx, _| {
            let c = panel.controls();
            let params = panel.params.clone();
            let editor = TransferCurveEditor::new(
                cx,
                a.curve(&params),
                c.mode.value().into(),
                c.polarity.value().into(),
                slot.is_none(),
                panel.meters.clone(),
                move |cx, event| match event {
                    TransferCurveEvent::Changed(curve) => {
                        a.write(&params, *curve);
                        cx.emit(UiKitEvent::ModValChanged);
                    }
                    TransferCurveEvent::OpenPopout => {
                        if let Some((bus, slot)) = slot {
                            cx.emit(FxRackEvent::OpenFxPopout(bus, slot));
                        }
                    }
                },
            );
            let editor = if slot.is_some() {
                editor
                    .name("comp-preview")
                    .height(Pixels(FX_UNIT_SCOPE_TALL_H))
            } else {
                editor
            };
            // Refresh the preview and restored states without remounting a captured editor.
            editor.bind(
                A::lens().map(move |p| Snapshot(a.curve(p))),
                |handle, lens| {
                    let curve = lens.get(&handle).0;
                    handle.modify(move |editor| editor.sync_curve(curve));
                },
            );
        });
    }
    fn row(&self, cx: &mut Context, indices: &[usize]) {
        let a = self.adapter;
        HStack::new(cx, |cx| {
            for &i in indices {
                let target = self
                    .targets
                    .as_ref()
                    .filter(|_| !FxType::Comp.is_lookahead_param(i))
                    .map(|(d, h, t)| (d[i], h.clone(), *t));
                VStack::new(cx, |cx| {
                    bold_label(
                        cx,
                        super::fx_slot_param_label(FxType::Comp, false, false, 0, i),
                        "knob-title",
                    )
                    .height(Pixels(KNOB_TITLE_H))
                    .width(Stretch(1.))
                    .child_space(Stretch(1.));
                    RotaryKnob::new_with_opt_mod_formatter(
                        cx,
                        A::lens(),
                        move |p| a.controls(p).values[i],
                        matches!(i, 0 | 4 | 7),
                        target,
                        Some(Arc::new(move |v, _| {
                            super::format_fx_slot_param_value(FxType::Comp, false, 0, i, v)
                        })),
                    )
                    .default_norm(Some(default_norm(i)))
                    .enabled_by(self.params.clone(), move |p| a.controls(p).enabled.value())
                    .size(Pixels(KNOB_FX_UNIT_2X2))
                    .left(Stretch(1.))
                    .right(Stretch(1.));
                })
                .class("knob-cell")
                .width(Stretch(1.))
                .row_between(Pixels(SPACE_XS));
            }
        })
        .class("fx-unit-2x2")
        .height(Pixels(FX_UNIT_KNOB_ROW_2X2_H));
    }
}

pub fn build_comp_fx_unit<P: Send + Sync + 'static, A: CompUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    bus: usize,
    slot: usize,
) {
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            panel.modes(cx, true);
            Button::new(
                cx,
                move |cx| cx.emit(FxRackEvent::OpenFxPopout(bus, slot)),
                |cx| bold_label(cx, "EDIT", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .height(Pixels(CONTROL_H))
            .width(Stretch(1.));
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_XS));
        panel.editor(cx, Some((bus, slot)));
        panel.row(cx, &[0, 1, 2]);
        panel.row(cx, &[4, 5, 3]);
    })
    .class("comp-unit")
    .height(Auto)
    .width(Pixels(FX_UNIT_W - 2. * CARD_PAD))
    .left(Stretch(1.))
    .right(Stretch(1.))
    .row_between(Pixels(SPACE_SM));
}

pub fn build_comp_workstation_body<P: Send + Sync + 'static, A: CompUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
) {
    let a = panel.adapter;
    VStack::new(cx, |cx| {
        panel.editor(cx, None);
        let host = panel.clone();
        Binding::new(
            cx,
            A::lens().map(move |p| a.curve(p).floor as u8),
            move |cx, _| {
                DynamicsHistoryScope::for_band(
                    cx,
                    host.meters.clone(),
                    a.curve(&host.params).floor,
                );
            },
        );
        HStack::new(cx, |cx| {
            panel.modes(cx, false);
            super::build_fx_toggle_btn(
                cx,
                A::lens(),
                panel.params.clone(),
                panel.gui.clone(),
                "DC",
                move |p| a.controls(p).dc,
            );
            if panel.controls().external.is_some() {
                super::build_fx_toggle_btn(
                    cx,
                    A::lens(),
                    panel.params.clone(),
                    panel.gui.clone(),
                    "EXT SC",
                    move |p| a.controls(p).external.unwrap().0,
                );
                super::build_fx_toggle_btn(
                    cx,
                    A::lens(),
                    panel.params.clone(),
                    panel.gui.clone(),
                    "SC LISTEN",
                    move |p| a.controls(p).external.unwrap().1,
                );
            }
            let host = panel.clone();
            build_segmented_tab_bar(
                cx,
                &[Filter::Off, Filter::Hp, Filter::Bp, Filter::Lp],
                A::lens().map(move |p| a.controls(p).filter.value()),
                |v| match v {
                    Filter::Off => "OFF",
                    Filter::Hp => "HP",
                    Filter::Bp => "BP",
                    Filter::Lp => "LP",
                },
                move |cx, v| host.set(cx, host.controls().filter, v),
            )
            .width(Stretch(2.))
            .height(Pixels(CONTROL_H));
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_SM));
        panel.row(cx, &[0, 4, 1, 2, 8, 5, 10, 6, 3, 7, 9]);
    })
    .height(Stretch(1.))
    .row_between(Pixels(SPACE_MD));
}
