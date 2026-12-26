//! Shared parametric equalizer workstation.
mod drawer;
mod graph;
use super::{format_hz, params::*};
use crate::{
    controls::{
        CrossButton, bold_label, build_enum_dropdown, build_param_readout_box,
        build_segmented_tab_bar,
    },
    shell::{UiKitEvent, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{
        KnobDimExt, LedToggleSwitch, RotaryKnob, capture_parameter_drag, pointer_inside_control,
    },
};
use graph::Graph;
use jishyn_dsp::parametric_eq::*;
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, atomic::Ordering::Relaxed},
};

pub struct EqBandControls<'a> {
    pub used: &'a BoolParam,
    pub enabled: &'a BoolParam,
    pub solo: &'a BoolParam,
    pub shape: &'a EnumParam<EqShapeParam>,
    pub slope: &'a EnumParam<EqSlopeParam>,
    pub placement: &'a EnumParam<EqPlacementParam>,
    pub values: [&'a FloatParam; 3],
}
impl EqBandControls<'_> {
    fn snapshot(&self) -> EqBandParams {
        EqBandParams {
            used: self.used.value(),
            enabled: self.enabled.value(),
            solo: self.solo.value(),
            shape: self.shape.value().into(),
            slope: self.slope.value().into(),
            placement: self.placement.value().into(),
            freq_hz: eq_freq(self.values[0].value()),
            gain_db: self.values[1].value(),
            q: eq_q(self.values[2].value()),
        }
    }
}
pub struct EqGlobalControls<'a> {
    pub enabled: &'a BoolParam,
    pub phase: &'a EnumParam<EqPhaseModeParam>,
    pub range: &'a EnumParam<EqRangeParam>,
    pub tilt: &'a EnumParam<EqTiltParam>,
    pub values: [&'a FloatParam; 3],
}
pub trait ParametricEqUnitParams: Send + Sync + Sized + 'static {
    fn lens() -> impl Lens<Target = Arc<Self>> + Clone;
    fn band(&self, _i: usize) -> Option<EqBandControls<'_>> {
        None
    }
    fn global(&self) -> Option<EqGlobalControls<'_>> {
        None
    }
    fn globals(&self) -> [&FloatParam; 3] {
        self.global().unwrap().values
    }
    fn band_state(&self, i: usize) -> EqBandParams {
        self.band(i).unwrap().snapshot()
    }
    fn write_band(&self, _i: usize, _b: EqBandParams) {}
    fn phase(&self) -> EqPhaseMode {
        self.global().unwrap().phase.value().into()
    }
    fn write_phase(&self, _phase: EqPhaseMode) {}
    fn display(&self) -> (usize, usize) {
        let g = self.global().unwrap();
        (g.tilt.value() as usize, g.range.value() as usize)
    }
    fn set_display(&self, _tilt: bool, _index: usize) {}
    fn mod_target(
        &self,
        _band: Option<usize>,
        _control: usize,
    ) -> Option<(jishyn_dsp::ModDestination, crate::fx_rack::ModHook, u8)> {
        None
    }
    fn snapshot(&self) -> EqProcessParams {
        let g = self.global().unwrap();
        EqProcessParams {
            bands: std::array::from_fn(|i| self.band_state(i)),
            enabled: g.enabled.value(),
            phase_mode: g.phase.value().into(),
            scale: g.values[0].value(),
            out_gain_db: g.values[1].value(),
            mix: g.values[2].value(),
        }
    }
}
pub trait ParametricEqMeterSource: Send + Sync {
    fn meters(&self) -> &EqTelemetry;
}
impl ParametricEqMeterSource for EqTelemetry {
    fn meters(&self) -> &EqTelemetry {
        self
    }
}

#[derive(Lens)]
struct EqState {
    drawer: bool,
    selected: Option<usize>,
    menu: Option<(usize, i32, i32)>,
    traces: [bool; 4],
}
#[derive(Clone, Copy)]
enum Action {
    Drawer,
    Select(Option<usize>),
    Menu(usize, i32, i32),
    Trace(usize),
}
impl Model for EqState {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|a: &Action, meta| {
            self.menu = None;
            match *a {
                Action::Drawer => self.drawer = !self.drawer,
                Action::Select(i) => self.selected = i,
                Action::Menu(i, x, y) => {
                    self.selected = Some(i);
                    self.menu = Some((i, x, y))
                }
                Action::Trace(i) => self.traces[i] = !self.traces[i],
            }
            cx.needs_redraw();
            meta.consume()
        });
    }
}
pub struct ParametricEqPanel<P> {
    params: Arc<P>,
    gui: Arc<dyn GuiContext>,
    meters: Arc<dyn ParametricEqMeterSource>,
}
fn pill<'a>(
    cx: &'a mut Context,
    label: &'static str,
    width: f32,
    action: impl Fn(&mut EventContext) + 'static,
) -> Handle<'a, Button> {
    Button::new(cx, action, move |cx| {
        bold_label(cx, label, "fx-subtab-lbl").hoverable(false)
    })
    .class("fx-mb-side-btn")
    .width(Pixels(width))
    .height(Pixels(CONTROL_H))
    .top(Stretch(1.))
    .bottom(Stretch(1.))
}
impl<P: ParametricEqUnitParams> ParametricEqPanel<P> {
    pub fn new(
        cx: &mut Context,
        params: Arc<P>,
        gui: Arc<dyn GuiContext>,
        meters: Arc<dyn ParametricEqMeterSource>,
    ) -> Arc<Self> {
        EqState {
            drawer: false,
            selected: (0..EQ_MAX_BANDS).find(|&i| params.band_state(i).used),
            menu: None,
            traces: [true, true, false, false],
        }
        .build(cx);
        Arc::new(Self {
            params,
            gui,
            meters,
        })
    }
    fn set<T: Param>(&self, cx: &mut EventContext, param: &T, value: T::Plain) {
        let setter = ParamSetter::new(self.gui.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
        cx.emit(UiKitEvent::ModValChanged);
    }
    fn edit_band(&self, cx: &mut EventContext, i: usize, edit: impl FnOnce(&mut EqBandParams)) {
        let old = self.params.band_state(i);
        let mut b = old;
        edit(&mut b);
        if let Some(p) = self.params.band(i) {
            if old.enabled != b.enabled {
                self.set(cx, p.enabled, b.enabled)
            }
            if old.solo != b.solo {
                self.set(cx, p.solo, b.solo)
            }
            if old.shape != b.shape {
                self.set(cx, p.shape, EQ_SHAPE_ITEMS[b.shape as usize].1)
            }
            if old.slope != b.slope {
                self.set(cx, p.slope, EQ_SLOPE_ITEMS[b.slope as usize].1)
            }
            if old.placement != b.placement {
                self.set(cx, p.placement, EQ_PLACEMENT_ITEMS[b.placement as usize].1)
            }
            for (k, param) in p.values.into_iter().enumerate() {
                if old.normalized(k) != b.normalized(k) {
                    self.set(cx, param, if k == 1 { b.gain_db } else { b.normalized(k) })
                }
            }
            if old.used != b.used {
                self.set(cx, p.used, b.used)
            }
        } else {
            self.params.write_band(i, b);
            cx.emit(UiKitEvent::ModValChanged);
            cx.needs_redraw();
        }
    }
    fn phase(&self, cx: &mut EventContext, i: usize) {
        if let Some(g) = self.params.global() {
            self.set(cx, g.phase, EQ_PHASEMODE_ITEMS[i].1)
        } else {
            self.params.write_phase(EQ_PHASEMODE_ITEMS[i].1.into());
            cx.emit(UiKitEvent::ModValChanged);
            cx.needs_redraw();
        }
    }
    fn remove(&self, cx: &mut EventContext, i: usize) {
        self.edit_band(cx, i, |b| b.used = false);
        cx.emit(Action::Select(
            (0..EQ_MAX_BANDS).find(|&j| j != i && self.params.band_state(j).used),
        ))
    }
    fn add(&self, cx: &mut EventContext, hz: f32, gain: f32) {
        let Some(i) = (0..EQ_MAX_BANDS).find(|&i| !self.params.band_state(i).used) else {
            return;
        };
        self.edit_band(cx, i, |b| {
            *b = EqBandParams {
                used: true,
                shape: default_shape(hz, gain).into(),
                freq_hz: hz,
                gain_db: gain.clamp(-30., 30.),
                ..Default::default()
            }
        });
        cx.emit(Action::Select(Some(i)));
    }
    pub fn header(self: &Arc<Self>, cx: &mut Context) {
        if self.params.global().is_some() {
            LedToggleSwitch::new(cx, P::lens(), |p| p.global().unwrap().enabled, "", "")
                .width(Pixels(CONTROL_H))
                .height(Pixels(CONTROL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
        }
        let meters = self.meters.clone();
        bold_label(
            cx,
            P::lens().map(move |_| {
                format!("PDC {} smp", meters.meters().reported_latency.load(Relaxed))
            }),
            "mini-label",
        )
        .width(Pixels(98.))
        .height(Pixels(CONTROL_H))
        .child_space(Stretch(1.))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
        pill(cx, "BANDS", 58., |cx| cx.emit(Action::Drawer))
            .toggle_class("fx-subtab-active", EqState::drawer)
            .id("eq-bands");
        let host = self.clone();
        build_segmented_tab_bar(
            cx,
            &[0usize, 1],
            P::lens().map(|p| p.phase() as usize),
            |i| EQ_PHASEMODE_ITEMS[i].0,
            move |cx, i| host.phase(cx, i),
        )
        .width(Pixels(160.))
        .height(Pixels(PILL_H))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
        let host = self.clone();
        pill(cx, "+ ADD", 54., move |cx| host.add(cx, 1000., 0.)).id("eq-add");
        let host = self.clone();
        pill(cx, "CLEAR", 54., move |cx| {
            for i in 0..EQ_MAX_BANDS {
                if host.params.band_state(i).used {
                    host.edit_band(cx, i, |b| b.used = false)
                }
            }
            cx.emit(Action::Select(None))
        });
    }
    pub fn body(self: &Arc<Self>, cx: &mut Context) {
        VStack::new(cx, |cx| {
            HStack::new(cx, |cx| {
                ZStack::new(cx, |cx| {
                    Graph::new(self.clone())
                        .build(cx, |_| {})
                        .id("eq-graph")
                        .width(Stretch(1.))
                        .height(Stretch(1.))
                        .focusable(true);
                    let host = self.clone();
                    Binding::new(cx, EqState::menu, move |cx, m| {
                        if let Some((i, x, y)) = m.get(cx) {
                            VStack::new(cx, |cx| {
                                host.band_header(cx, i, true);
                                pill(cx, "CLOSE", 64., move |cx| cx.emit(Action::Select(Some(i))));
                            })
                            .class("hardware-module")
                            .position_type(PositionType::SelfDirected)
                            .left(Pixels(x as f32))
                            .top(Pixels(y as f32))
                            .width(Pixels(360.))
                            .height(Pixels(64.))
                            .child_space(Pixels(CARD_PAD))
                            .row_between(Pixels(SPACE_SM));
                        }
                    });
                })
                .width(Stretch(1.));
                let host = self.clone();
                Binding::new(cx, EqState::drawer, move |cx, open| {
                    if open.get(cx) {
                        host.drawer(cx);
                    }
                });
            })
            .height(Stretch(1.))
            .col_between(Pixels(SPACE_MD));
            HStack::new(cx, |cx| {
                let host = self.clone();
                Binding::new(cx, EqState::selected, move |cx, sel| {
                    let panel = host.clone();
                    let selected = sel.get(cx);
                    Binding::new(
                        cx,
                        P::lens().map(move |p| {
                            selected
                                .filter(|&i| p.band_state(i).used)
                                .or_else(|| (0..EQ_MAX_BANDS).find(|&i| p.band_state(i).used))
                        }),
                        move |cx, idx| {
                            if let Some(i) = idx.get(cx) {
                                panel.band_header(cx, i, true);
                                for k in 0..3 {
                                    Readout {
                                        panel: panel.clone(),
                                        index: i,
                                        control: k,
                                        drag: None,
                                    }
                                    .build(cx, |cx| {
                                        if panel.params.global().is_none() {
                                            bold_label(
                                                cx,
                                                P::lens().map(move |p| {
                                                    eq_text(
                                                        3 + i * 3 + k,
                                                        p.band_state(i).normalized(k),
                                                    )
                                                }),
                                                "mini-label",
                                            )
                                            .width(Stretch(1.))
                                            .height(Stretch(1.))
                                            .child_space(Stretch(1.))
                                            .hoverable(false);
                                        } else {
                                            build_param_readout_box(cx, P::lens(), move |p| {
                                                p.band(i).unwrap().values[k]
                                            })
                                            .width(Stretch(1.))
                                            .height(Stretch(1.))
                                            .hoverable(false);
                                        }
                                    })
                                    .cursor(CursorIcon::NsResize)
                                    .width(Pixels(94.))
                                    .height(Pixels(CONTROL_H));
                                }
                                let host = panel.clone();
                                pill(cx, "DELETE", 62., move |cx| host.remove(cx, i));
                            } else {
                                bold_label(cx, "Double-click curve to add a band", "mini-label")
                                    .width(Stretch(1.))
                                    .height(Pixels(CONTROL_H))
                                    .child_space(Stretch(1.));
                            }
                        },
                    );
                });
            })
            .height(Pixels(EQ_INSPECTOR_H))
            .class("hardware-module")
            .child_space(Stretch(1.))
            .col_between(Pixels(SPACE_MD));
            HStack::new(cx, |cx| {
                for (i, label) in ["PRE", "POST", "PEAK", "FREEZE"].into_iter().enumerate() {
                    pill(cx, label, 58., move |cx| cx.emit(Action::Trace(i)))
                        .toggle_class("fx-subtab-active", EqState::traces.map(move |t| t[i]));
                }
                if self.params.global().is_none() {
                    self.choice(
                        cx,
                        Pixels(100.),
                        EQ_TILT_ITEMS,
                        |p| p.display().0,
                        |p, i| p.set_display(true, i),
                    );
                    self.choice(
                        cx,
                        Pixels(80.),
                        EQ_RANGE_ITEMS,
                        |p| p.display().1,
                        |p, i| p.set_display(false, i),
                    );
                } else {
                    build_enum_dropdown(
                        cx,
                        P::lens(),
                        self.params.clone(),
                        self.gui.clone(),
                        |p| p.global().unwrap().tilt,
                        EQ_TILT_ITEMS,
                    )
                    .width(Pixels(100.))
                    .height(Pixels(CONTROL_H));
                    build_enum_dropdown(
                        cx,
                        P::lens(),
                        self.params.clone(),
                        self.gui.clone(),
                        |p| p.global().unwrap().range,
                        EQ_RANGE_ITEMS,
                    )
                    .width(Pixels(80.))
                    .height(Pixels(CONTROL_H));
                }
                Element::new(cx).width(Stretch(1.));
                self.knobs(cx, None, false);
            })
            .class("hardware-module")
            .height(Pixels(EQ_FOOTER_H))
            .child_left(Pixels(SPACE_LG))
            .child_right(Pixels(SPACE_LG))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.))
            .col_between(Pixels(SPACE_MD));
        })
        .row_between(Pixels(SPACE_MD));
    }
}
pub fn build_parametric_eq_fx_unit_body<P: ParametricEqUnitParams>(
    cx: &mut Context,
    panel: &Arc<ParametricEqPanel<P>>,
    bus: usize,
    slot: usize,
) {
    VStack::new(cx, |cx| {
        let mut graph = Graph::new(panel.clone());
        graph.compact = Some((bus, slot));
        graph
            .build(cx, |_| {})
            .height(Pixels(FX_UNIT_SCOPE_TALL_H))
            .width(Stretch(1.));
        HStack::new(cx, |cx| {
            let host = panel.clone();
            build_segmented_tab_bar(
                cx,
                &[0usize, 1],
                P::lens().map(|p| p.phase() as usize),
                |i| ["ZERO", "LIN"][i],
                move |cx, i| host.phase(cx, i),
            )
            .width(Pixels(78.))
            .height(Pixels(CONTROL_H));
            bold_label(
                cx,
                P::lens().map(|p| {
                    let n = (0..EQ_MAX_BANDS).filter(|&i| p.band_state(i).used).count();
                    format!("{n} BAND{}", if n == 1 { "" } else { "S" })
                }),
                "mini-label",
            )
            .width(Stretch(1.))
            .height(Pixels(CONTROL_H))
            .child_space(Stretch(1.));
            pill(cx, "EDIT", 42., move |cx| {
                cx.emit(crate::fx_rack::FxRackEvent::OpenFxPopout(bus, slot))
            });
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_SM));
        panel.knobs(cx, None, true);
    })
    .class("fx-unit-2x2")
    .height(Auto)
    .row_between(Pixels(SPACE_MD))
    .bottom(Pixels(FX_UNIT_2X2_BOTTOM_PAD));
}
fn eq_text(idx: usize, n: f32) -> String {
    super::format_fx_slot_param_value(jishyn_dsp::FxType::ParametricEq, false, 0, idx, n)
}
const INDEX: [&str; 16] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];
fn default_shape(hz: f32, gain: f32) -> EqShapeParam {
    use EqShapeParam::*;
    match (hz, gain < -6.) {
        (x, true) if x < 60. => LowCut,
        (x, false) if x < 60. => LowShelf,
        (x, true) if x > 10000. => HighCut,
        (x, false) if x > 10000. => HighShelf,
        _ => Bell,
    }
}

struct Readout<P> {
    panel: Arc<ParametricEqPanel<P>>,
    index: usize,
    control: usize,
    drag: Option<(f32, f32)>,
}
impl<P: ParametricEqUnitParams> Readout<P> {
    fn cancel(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            if let Some(b) = self.panel.params.band(self.index) {
                ParamSetter::new(self.panel.gui.as_ref()).end_set_parameter(b.values[self.control]);
            }
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }
}
impl<P: ParametricEqUnitParams> View for Readout<P> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let band = self.panel.params.band_state(self.index);
            let param = self
                .panel
                .params
                .band(self.index)
                .map(|p| p.values[self.control]);
            let active = self.control != 1 || band.shape.has_gain();
            let setter = ParamSetter::new(self.panel.gui.as_ref());
            match e {
                WindowEvent::MouseDown(MouseButton::Left)
                    if active && pointer_inside_control(cx) =>
                {
                    self.drag = Some((cx.mouse().cursory, band.normalized(self.control)));
                    if let Some(param) = param {
                        setter.begin_set_parameter(param);
                    }
                    capture_parameter_drag(cx, Self::cancel);
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left)
                    if active && pointer_inside_control(cx) =>
                {
                    self.panel.edit_band(cx, self.index, |b| {
                        b.set_normalized(
                            self.control,
                            EqBandParams::default().normalized(self.control),
                        )
                    })
                }
                WindowEvent::MouseMove(_, y) if self.drag.is_some() => {
                    let (last, value) = self.drag.unwrap();
                    let speed = if cx.modifiers().shift() { 0.2 } else { 1. };
                    let v =
                        (value + (last - *y) * speed / (180. * cx.scale_factor())).clamp(0., 1.);
                    self.drag = Some((*y, v));
                    if let Some(p) = param {
                        setter.set_parameter_normalized(p, v)
                    } else {
                        self.panel
                            .edit_band(cx, self.index, |b| b.set_normalized(self.control, v))
                    }
                    cx.emit(UiKitEvent::ModValChanged);
                }
                WindowEvent::MouseUp(MouseButton::Left) => self.cancel(cx),
                _ => return,
            }
            meta.consume()
        });
    }
}

#[test]
fn placement_on_graph_selects_initial_shape() {
    use EqShapeParam::*;
    for (hz, db, shape) in [
        (50., -7., LowCut),
        (50., -6., LowShelf),
        (60., -12., Bell),
        (10000., 9., Bell),
        (12000., 3., HighShelf),
        (12000., -12., HighCut),
    ] {
        assert_eq!(default_shape(hz, db), shape)
    }
}
