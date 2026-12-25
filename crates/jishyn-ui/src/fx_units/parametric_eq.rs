//! Shared parametric equalizer workstation.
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
    fn band(&self, i: usize) -> EqBandControls<'_>;
    fn global(&self) -> EqGlobalControls<'_>;
    fn mod_target(
        &self,
        _band: Option<usize>,
        _control: usize,
    ) -> Option<(jishyn_dsp::ModDestination, crate::fx_rack::ModHook, u8)> {
        None
    }
    fn snapshot(&self) -> EqProcessParams {
        let g = self.global();
        EqProcessParams {
            bands: std::array::from_fn(|i| self.band(i).snapshot()),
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
            selected: (0..EQ_MAX_BANDS).find(|&i| params.band(i).used.value()),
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
    fn remove(&self, cx: &mut EventContext, i: usize) {
        self.set(cx, self.params.band(i).used, false);
        cx.emit(Action::Select(
            (0..EQ_MAX_BANDS).find(|&j| j != i && self.params.band(j).used.value()),
        ))
    }
    fn add(&self, cx: &mut EventContext, hz: f32, gain: f32) {
        let Some(i) = (0..EQ_MAX_BANDS).find(|&i| !self.params.band(i).used.value()) else {
            return;
        };
        let b = self.params.band(i);
        self.set(cx, b.enabled, true);
        self.set(cx, b.solo, false);
        self.set(cx, b.shape, default_shape(hz, gain));
        self.set(cx, b.slope, EqSlopeParam::Db12);
        self.set(cx, b.placement, EqPlacementParam::Stereo);
        for (v, x) in b
            .values
            .into_iter()
            .zip([eq_freq_norm(hz), gain, eq_q_norm(0.707)])
        {
            self.set(cx, v, x)
        }
        self.set(cx, b.used, true);
        cx.emit(Action::Select(Some(i)));
    }
    pub fn header(self: &Arc<Self>, cx: &mut Context) {
        LedToggleSwitch::new(cx, P::lens(), |p| p.global().enabled, "", "")
            .width(Pixels(CONTROL_H))
            .height(Pixels(CONTROL_H))
            .top(Stretch(1.))
            .bottom(Stretch(1.));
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
            P::lens().map(|p| p.global().phase.value() as usize),
            |i| EQ_PHASEMODE_ITEMS[i].0,
            move |cx, i| host.set(cx, host.params.global().phase, EQ_PHASEMODE_ITEMS[i].1),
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
                let used = host.params.band(i).used;
                if used.value() {
                    host.set(cx, used, false)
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
                        let host = host.clone();
                        ScrollView::new(cx, 0., 0., false, true, move |cx| {
                            VStack::new(cx, |cx| {
                                for i in 0..EQ_MAX_BANDS {
                                    let panel = host.clone();
                                    Binding::new(
                                        cx,
                                        P::lens().map(move |p| p.band(i).used.value()),
                                        move |cx, used| {
                                            if used.get(cx) {
                                                VStack::new(cx, |cx| {
                                                    panel.band_header(cx, i, false);
                                                    panel.knobs(cx, Some(i));
                                                })
                                                .class("hardware-module")
                                                .class("eq-row")
                                                .child_space(Pixels(CARD_PAD))
                                                .row_between(Pixels(SPACE_SM))
                                                .height(Pixels(
                                                    CONTROL_H + EQ_ROW_H + SPACE_SM + 2. * CARD_PAD,
                                                ));
                                            }
                                        },
                                    );
                                }
                            })
                            .height(Auto)
                            .row_between(Pixels(SPACE_SM))
                            .child_right(Pixels(FX_LANE_SCROLL_GUTTER));
                        })
                        .id("eq-drawer")
                        .width(Pixels(EQ_DRAWER_W))
                        .height(Stretch(1.));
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
                                .filter(|&i| p.band(i).used.value())
                                .or_else(|| (0..EQ_MAX_BANDS).find(|&i| p.band(i).used.value()))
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
                                    .build(cx, move |cx| {
                                        build_param_readout_box(cx, P::lens(), move |p| {
                                            p.band(i).values[k]
                                        })
                                        .width(Stretch(1.))
                                        .height(Stretch(1.))
                                        .hoverable(false);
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
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    |p| p.global().tilt,
                    EQ_TILT_ITEMS,
                )
                .width(Pixels(100.))
                .height(Pixels(CONTROL_H));
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    |p| p.global().range,
                    EQ_RANGE_ITEMS,
                )
                .width(Pixels(80.))
                .height(Pixels(CONTROL_H));
                Element::new(cx).width(Stretch(1.));
                self.knobs(cx, None);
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
    fn band_header(self: &Arc<Self>, cx: &mut Context, i: usize, wide: bool) {
        HStack::new(cx, |cx| {
            pill(cx, INDEX[i], 24., move |cx| {
                cx.emit(Action::Select(Some(i)))
            })
            .toggle_class(
                "fx-subtab-active",
                EqState::selected.map(move |s| *s == Some(i)),
            );
            build_enum_dropdown(
                cx,
                P::lens(),
                self.params.clone(),
                self.gui.clone(),
                move |p| p.band(i).shape,
                EQ_SHAPE_ITEMS,
            )
            .width(Stretch(1.))
            .height(Pixels(CONTROL_H));
            if wide {
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    move |p| p.band(i).slope,
                    EQ_SLOPE_ITEMS,
                )
                .width(Pixels(72.))
                .height(Pixels(CONTROL_H));
            }
            build_enum_dropdown(
                cx,
                P::lens(),
                self.params.clone(),
                self.gui.clone(),
                move |p| p.band(i).placement,
                EQ_PLACEMENT_ITEMS,
            )
            .width(Pixels(42.))
            .height(Pixels(CONTROL_H));
            let panel = self.clone();
            pill(cx, "S", CONTROL_H, move |cx| {
                let s = panel.params.band(i).solo;
                panel.set(cx, s, !s.value())
            })
            .toggle_class(
                "fx-subtab-active",
                P::lens().map(move |p| p.band(i).solo.value()),
            );
            LedToggleSwitch::new(cx, P::lens(), move |p| p.band(i).enabled, "", "")
                .width(Pixels(FX_UNIT_LED_W))
                .height(Pixels(CONTROL_H));
            let panel = self.clone();
            CrossButton::new(cx, move |cx| panel.remove(cx, i))
                .width(Pixels(CONTROL_H))
                .height(Pixels(CONTROL_H));
        })
        .height(Pixels(CONTROL_H))
        .width(if wide { Pixels(336.) } else { Stretch(1.) })
        .col_between(Pixels(SPACE_XS));
    }
    fn knobs(&self, cx: &mut Context, band: Option<usize>) {
        let (titles, size) = if band.is_some() {
            (["FREQ", "GAIN", "Q"], EQ_KNOB)
        } else {
            (["SCALE", "OUT GAIN", "MIX"], EQ_GLOBAL_KNOB)
        };
        HStack::new(cx, |cx| {
            for (k, title) in titles.into_iter().enumerate() {
                VStack::new(cx, |cx| {
                    bold_label(cx, title, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    RotaryKnob::new_with_opt_mod_formatter(
                        cx,
                        P::lens(),
                        move |p| match band {
                            Some(i) => p.band(i).values[k],
                            None => p.global().values[k],
                        },
                        k == 1 || (band.is_none() && k == 0),
                        self.params.mod_target(band, k),
                        None,
                    )
                    .enabled_by(self.params.clone(), move |p| {
                        band.is_none_or(|i| {
                            k != 1 || EqShape::from(p.band(i).shape.value()).has_gain()
                        })
                    })
                    .width(Pixels(size))
                    .height(Pixels(size))
                    .left(Stretch(1.))
                    .right(Stretch(1.));
                })
                .row_between(Pixels(SPACE_XS))
                .width(Stretch(1.));
            }
        })
        .width(if band.is_some() {
            Stretch(1.)
        } else {
            Pixels(EQ_DRAWER_W)
        })
        .height(Pixels(if band.is_some() {
            EQ_ROW_H
        } else {
            size + KNOB_TITLE_H + SPACE_XS
        }));
    }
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
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter(self.panel.params.band(self.index).values[self.control]);
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }
}
impl<P: ParametricEqUnitParams> View for Readout<P> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let band = self.panel.params.band(self.index);
            let param = band.values[self.control];
            let active = self.control != 1 || EqShape::from(band.shape.value()).has_gain();
            let setter = ParamSetter::new(self.panel.gui.as_ref());
            match e {
                WindowEvent::MouseDown(MouseButton::Left)
                    if active && pointer_inside_control(cx) =>
                {
                    self.drag = Some((cx.mouse().cursory, param.unmodulated_normalized_value()));
                    setter.begin_set_parameter(param);
                    capture_parameter_drag(cx, Self::cancel);
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left)
                    if active && pointer_inside_control(cx) =>
                {
                    self.panel.set(cx, param, param.default_plain_value())
                }
                WindowEvent::MouseMove(_, y) if self.drag.is_some() => {
                    let (last, value) = self.drag.unwrap();
                    let speed = if cx.modifiers().shift() { 0.2 } else { 1. };
                    let v =
                        (value + (last - *y) * speed / (180. * cx.scale_factor())).clamp(0., 1.);
                    self.drag = Some((*y, v));
                    setter.set_parameter_normalized(param, v);
                    cx.emit(UiKitEvent::ModValChanged);
                }
                WindowEvent::MouseUp(MouseButton::Left) => self.cancel(cx),
                _ => return,
            }
            meta.consume()
        });
    }
}

struct Plot {
    bounds: BoundingBox,
    range: f32,
    d: f32,
}
impl Plot {
    fn x(&self, hz: f32) -> f32 {
        self.bounds.x + self.bounds.w * (hz / 20.).log(1000.).clamp(0., 1.)
    }
    fn y(&self, db: f32) -> f32 {
        self.bounds.y + self.bounds.h * (0.5 - 0.5 * (db / self.range).clamp(-1., 1.))
    }
    fn node(&self, b: EqBandParams) -> (f32, f32) {
        let pad = 10. * self.d;
        let x = self.x(b.freq_hz);
        let y = self.y(if b.shape.has_gain() { b.gain_db } else { 0. });
        (
            x.max(self.bounds.x + pad).min(self.bounds.right() - pad),
            y.max(self.bounds.y + pad).min(self.bounds.bottom() - pad),
        )
    }
}
struct Drag {
    values: [f32; 3],
    index: usize,
    x: f32,
    y: f32,
}
// The analyzer repaints continuously. Only resample the response when a band changes.
#[derive(Default)]
struct Curve {
    key: Option<(EqProcessParams, f32, EqPlacement)>,
    points: Vec<(f32, f32)>,
}
impl Curve {
    fn points(&mut self, params: &EqProcessParams, sr: f32, ch: EqPlacement) -> &[(f32, f32)] {
        let key = (*params, sr, ch);
        if self.key != Some(key) {
            let response = EqResponse::new(params, sr, ch);
            self.points.clear();
            self.points.extend((0..=768).map(|i| {
                let hz = 20. * 1000f32.powf(i as f32 / 768.);
                (hz, response.db(hz))
            }));
            self.key = Some(key);
        }
        &self.points
    }
}
struct Graph<P> {
    curves: RefCell<[Curve; 3]>,
    panel: Arc<ParametricEqPanel<P>>,
    font: Cell<Option<vg::FontId>>,
    hover: Option<usize>,
    drag: Option<Drag>,
    bins: RefCell<[[f32; EQ_SPECTRUM_BINS]; 3]>,
}
impl<P: ParametricEqUnitParams> Graph<P> {
    fn new(panel: Arc<ParametricEqPanel<P>>) -> Self {
        Self {
            panel,
            font: Cell::default(),
            curves: Default::default(),
            hover: None,
            drag: None,
            bins: RefCell::new([[-120.; EQ_SPECTRUM_BINS]; 3]),
        }
    }
    fn plot(&self, bounds: BoundingBox, d: f32) -> Plot {
        Plot {
            bounds,
            d,
            range: self.panel.params.global().range.value().db(),
        }
    }
    fn cancel(&mut self, cx: &mut EventContext) {
        if let Some(drag) = self.drag.take() {
            let setter = ParamSetter::new(self.panel.gui.as_ref());
            for param in self.panel.params.band(drag.index).values {
                setter.end_set_parameter(param)
            }
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }
    fn text(&self, c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: &str) {
        if let Some(id) = ensure_canvas_bold_font(c, &self.font) {
            let mut paint = vg::Paint::color(vg_color(color, 255));
            paint.set_font(&[id]);
            paint.set_font_size(size);
            paint.set_text_align(vg::Align::Center);
            paint.set_text_baseline(vg::Baseline::Middle);
            let _ = c.fill_text(x, y, s, &paint);
        }
    }
}
fn stroke(c: &mut Canvas, path: &vg::Path, color: &str, alpha: u8, width: f32) {
    let mut paint = vg::Paint::color(vg_color(color, alpha));
    paint.set_line_width(width);
    c.stroke_path(path, &paint)
}
impl<P: ParametricEqUnitParams> View for Graph<P> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let plot = self.plot(cx.bounds(), cx.scale_factor());
            let b = plot.bounds;
            let (x, y) = (cx.mouse().cursorx, cx.mouse().cursory);
            let inside = pointer_inside_control(cx);
            let hit = || {
                (0..EQ_MAX_BANDS).rev().find(|&i| {
                    let band = self.panel.params.band(i).snapshot();
                    let (u, v) = plot.node(band);
                    band.used && (u - x).hypot(v - y) < 12. * plot.d
                })
            };
            let fine = if cx.modifiers().shift() { 0.2 } else { 1. };
            match e {
                WindowEvent::MouseDoubleClick(MouseButton::Left) if inside => {
                    let node = hit();
                    self.cancel(cx);
                    if let Some(i) = node {
                        let en = self.panel.params.band(i).enabled;
                        self.panel.set(cx, en, !en.value());
                        cx.emit(Action::Select(Some(i)))
                    } else {
                        self.panel.add(
                            cx,
                            20. * 1000f32.powf((x - b.x) / b.w),
                            plot.range * (1. - 2. * (y - b.y) / b.h),
                        )
                    }
                    cx.focus();
                }
                WindowEvent::MouseDown(MouseButton::Right) if inside => {
                    if let Some(i) = hit() {
                        let mx = ((x - b.x) / plot.d).min(b.w / plot.d - 360.);
                        let my = ((y - b.y) / plot.d).min(b.h / plot.d - 64.);
                        cx.emit(Action::Menu(i, mx as i32, my as i32))
                    }
                }
                WindowEvent::MouseDown(MouseButton::Left) if inside => {
                    let node = hit();
                    cx.emit(Action::Select(node));
                    cx.focus();
                    if let Some(index) = node {
                        let setter = ParamSetter::new(self.panel.gui.as_ref());
                        for param in self.panel.params.band(index).values {
                            setter.begin_set_parameter(param)
                        }
                        self.drag = Some(Drag {
                            index,
                            x,
                            y,
                            values: self.panel.params.band(index).values.map(|v| v.value()),
                        });
                        capture_parameter_drag(cx, Self::cancel);
                    }
                }
                WindowEvent::MouseMove(..) => {
                    self.hover = hit();
                    if let Some(drag) = &mut self.drag {
                        let band = self.panel.params.band(drag.index);
                        let setter = ParamSetter::new(self.panel.gui.as_ref());
                        let dx = (x - drag.x) * fine / b.w;
                        let dy = (drag.y - y) * fine / b.h;
                        drag.x = x;
                        drag.y = y;
                        let [freq, gain, q] = band.values;
                        let alt = cx.modifiers().contains(Modifiers::ALT);
                        let [f, g, resonance] = &mut drag.values;
                        if !alt {
                            *f = (*f + dx * eq_freq_norm(10000.)).clamp(0., 1.);
                            setter.set_parameter(freq, *f)
                        }
                        if alt || !EqShape::from(band.shape.value()).has_gain() {
                            *resonance = (*resonance + dy).clamp(0., 1.);
                            setter.set_parameter(q, *resonance)
                        } else {
                            *g = (*g + dy * 2. * plot.range).clamp(EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB);
                            setter.set_parameter(gain, *g)
                        }
                        cx.emit(UiKitEvent::ModValChanged);
                    }
                }
                WindowEvent::MouseOut => self.hover = None,
                WindowEvent::MouseUp(MouseButton::Left) => self.cancel(cx),
                WindowEvent::MouseScroll(_, dy) if inside => {
                    let Some(i) = hit() else { return };
                    let q = self.panel.params.band(i).values[2];
                    self.panel
                        .set(cx, q, (q.value() + dy * 0.025 * fine).clamp(0., 1.));
                }
                WindowEvent::KeyDown(Code::Delete | Code::Backspace, _) => {
                    if let Some(i) = EqState::selected.get(cx) {
                        self.cancel(cx);
                        self.panel.remove(cx, i)
                    }
                }
                _ => return,
            }
            cx.needs_redraw();
            meta.consume()
        });
    }
    fn draw(&self, cx: &mut DrawContext, c: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        if b.w < 40. * d || b.h < 40. * d {
            return;
        }
        let plot = self.plot(b, d);
        let params = self.panel.params.snapshot();
        let frame = crate::scopes::ScopeFrame::begin(c, b, d, 0., 0., params.enabled, &p);
        let state = cx.data::<EqState>().unwrap();
        let selected = self
            .drag
            .as_ref()
            .map(|s| s.index)
            .or(self.hover)
            .or(state.selected)
            .filter(|&i| params.bands[i].used);
        let t = self.panel.meters.meters();
        let sr = f32::from_bits(t.sample_rate.load(Relaxed));
        let mut grid = vg::Path::new();
        for decade in [10., 100., 1000., 10000.] {
            for j in 1..10 {
                let hz = decade * j as f32;
                if !(20. ..=20000.).contains(&hz) {
                    continue;
                }
                let x = plot.x(hz);
                grid.move_to(x, b.y);
                grid.line_to(x, b.bottom());
                if [1, 2, 5].contains(&j) && hz > 20. && hz < 20000. {
                    let label = if hz >= 1000. {
                        format!("{}k", hz / 1000.)
                    } else {
                        hz.to_string()
                    };
                    self.text(c, x, b.bottom() - 12. * d, &label, 10. * d, &p.text_muted)
                }
            }
        }
        for step in -2..=2 {
            let db = step as f32 * plot.range / 3.;
            let y = plot.y(db);
            grid.move_to(b.x, y);
            grid.line_to(b.right(), y);
            self.text(
                c,
                b.x + 18. * d,
                y - 9. * d,
                &format!("{db:+.0}"),
                10. * d,
                &p.text_muted,
            )
        }
        stroke(c, &grid, &p.text_dim, 60, d);
        let mut bins = self.bins.borrow_mut();
        let tilt = self.panel.params.global().tilt.value().db();
        for (i, color) in [&p.mod_seq, &p.mod_midi, &p.accent_gold]
            .into_iter()
            .enumerate()
        {
            let mut path = vg::Path::new();
            for k in 0..EQ_SPECTRUM_BINS {
                if !state.traces[3] {
                    bins[i][k] = match i {
                        0 => f32::from_bits(t.pre_bins[k].load(Relaxed)),
                        1 => f32::from_bits(t.post_bins[k].load(Relaxed)),
                        _ if state.traces[2] => bins[2][k].max(bins[1][k]),
                        _ => -120.,
                    };
                }
                let hz = eq_bin_hz(k);
                let db = bins[i][k] + tilt * (hz / 1000.).log2();
                let y = b.y + b.h * (-db / 96.).clamp(0., 1.);
                if k == 0 {
                    path.move_to(b.x, y)
                } else {
                    path.line_to(plot.x(hz), y)
                }
            }
            if state.traces[i] {
                stroke(c, &path, color, 160, d);
                if i < 2 {
                    path.line_to(b.right(), b.bottom());
                    path.line_to(b.x, b.bottom());
                    path.close();
                    c.fill_path(&path, &vg::Paint::color(vg_color(color, 34)))
                }
            }
        }
        use EqPlacement::*;
        let ms = params
            .bands
            .iter()
            .any(|b| b.used && matches!(b.placement, Mid | Side));
        let mut curves = self.curves.borrow_mut();
        let channels = if ms { [Mid, Side] } else { [Left, Right] };
        if let Some(i) = selected {
            let band = params.bands[i];
            let mut single = EqProcessParams {
                scale: params.scale,
                phase_mode: params.phase_mode,
                ..Default::default()
            };
            single.bands[0] = band;
            let mut fill = vg::Path::new();
            fill.move_to(b.x, plot.y(0.));
            for &(hz, db) in curves[2].points(&single, sr, band.placement) {
                fill.line_to(plot.x(hz), plot.y(db))
            }
            fill.line_to(b.right(), plot.y(0.));
            fill.close();
            c.fill_path(&fill, &vg::Paint::color(vg_color(&p.accent_primary, 48)));
            self.text(
                c,
                b.x + b.w * 0.5,
                b.y + 18. * d,
                &format!(
                    "#{}    {}    {:+.1} dB    Q {:.2}",
                    i + 1,
                    format_hz(band.freq_hz),
                    band.gain_db,
                    band.q
                ),
                12. * d,
                &p.text_bright,
            );
        }
        for (idx, (ch, color)) in channels
            .into_iter()
            .zip([&p.mod_seq, &p.accent_primary])
            .enumerate()
        {
            self.text(
                c,
                b.right() - (56. - idx as f32 * 28.) * d,
                b.y + 18. * d,
                EQ_PLACEMENT_ITEMS[ch as usize].0,
                11. * d,
                color,
            );
            let mut path = vg::Path::new();
            for (j, &(hz, db)) in curves[idx].points(&params, sr, ch).iter().enumerate() {
                let y = plot.y(db);
                if j == 0 {
                    path.move_to(b.x, y)
                } else {
                    path.line_to(plot.x(hz), y)
                }
            }
            stroke(c, &path, color, 255, 2. * d);
        }
        for (i, &band) in params.bands.iter().enumerate() {
            if !band.used {
                continue;
            }
            let (x, y) = plot.node(band);
            let mut dot = vg::Path::new();
            dot.circle(x, y, 9. * d);
            c.fill_path(
                &dot,
                &vg::Paint::color(vg_color(
                    if !band.enabled {
                        &p.text_dim
                    } else if band.solo {
                        &p.mod_midi
                    } else {
                        &p.accent_primary
                    },
                    255,
                )),
            );
            if selected == Some(i) {
                stroke(c, &dot, &p.text_bright, 255, 1.5 * d)
            }
            self.text(c, x, y, INDEX[i], 10. * d, &p.scope_bg)
        }
        frame.end(c, &p);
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
