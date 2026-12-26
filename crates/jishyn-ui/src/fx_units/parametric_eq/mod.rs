//! Shared parametric equalizer workstation.
mod drawer;
mod graph;
use super::{format_hz, params::*};
use crate::{
    controls::{CrossButton, bold_label, build_enum_dropdown, build_segmented_tab_bar},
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EqChannelView {
    All,
    Left,
    Right,
    Mid,
    Side,
}

impl Data for EqChannelView {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl EqChannelView {
    fn placement(self) -> EqPlacement {
        match self {
            Self::All => EqPlacement::Stereo,
            Self::Left => EqPlacement::Left,
            Self::Right => EqPlacement::Right,
            Self::Mid => EqPlacement::Mid,
            Self::Side => EqPlacement::Side,
        }
    }

    fn includes(self, channel: EqPlacement) -> bool {
        self == Self::All || channel == EqPlacement::Stereo || self.placement() == channel
    }

    fn split(bands: &[EqBandParams]) -> (bool, bool) {
        let mut lr = false;
        let mut ms = false;
        for band in bands.iter().filter(|b| b.used && b.enabled) {
            match band.placement {
                EqPlacement::Left | EqPlacement::Right => lr = true,
                EqPlacement::Mid | EqPlacement::Side => ms = true,
                EqPlacement::Stereo => {}
            }
        }
        (lr, ms)
    }

    fn tabs(split: (bool, bool)) -> &'static [Self] {
        use EqChannelView::*;
        match split {
            (false, false) => &[All],
            (true, false) => &[All, Left, Right],
            (false, true) => &[All, Mid, Side],
            (true, true) => &[All, Left, Right, Mid, Side],
        }
    }
}

#[derive(Lens)]
struct EqState {
    focus: EqChannelView,
    drawer: bool,
    selected: Option<usize>,
    traces: [bool; 4],
}
#[derive(Clone, Copy)]
enum Action {
    Focus(EqChannelView),
    Drawer,
    Select(Option<usize>),
    Trace(usize),
}
impl Model for EqState {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|a: &Action, meta| {
            match *a {
                Action::Focus(view) => self.focus = view,
                Action::Drawer => self.drawer = !self.drawer,
                Action::Select(i) => self.selected = i,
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
            focus: EqChannelView::All,
            drawer: false,
            selected: (0..EQ_MAX_BANDS).find(|&i| params.band_state(i).used),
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
    fn add(&self, cx: &mut EventContext, band: EqBandParams) -> Option<usize> {
        let i = (0..EQ_MAX_BANDS).find(|&i| !self.params.band_state(i).used)?;
        self.edit_band(cx, i, |b| *b = band);
        cx.emit(Action::Select(Some(i)));
        Some(i)
    }
    pub fn header(self: &Arc<Self>, cx: &mut Context) {
        let split = P::lens().map(|p| EqChannelView::split(&p.snapshot().bands));
        Binding::new(cx, split, |cx, split| {
            let tabs = EqChannelView::tabs(split.get(cx));
            if !tabs.contains(&EqState::focus.get(cx)) {
                cx.emit(Action::Focus(EqChannelView::All));
            }
            if tabs.len() > 1 {
                build_segmented_tab_bar(
                    cx,
                    tabs,
                    EqState::focus,
                    |view| match view {
                        EqChannelView::All => "ALL",
                        _ => EQ_PLACEMENT_ITEMS[view.placement() as usize].0,
                    },
                    |cx, view| cx.emit(Action::Focus(view)),
                )
                .name("eq-channel-focus")
                .width(Pixels(34. * tabs.len() as f32))
                .height(Pixels(PILL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
            }
        });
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
        pill(cx, "CLEAR", 54., move |cx| {
            for i in 0..EQ_MAX_BANDS {
                if host.params.band_state(i).used {
                    host.edit_band(cx, i, |b| b.used = false)
                }
            }
            cx.emit(Action::Select(None))
        });
        pill(cx, "BANDS", 58., |cx| cx.emit(Action::Drawer))
            .toggle_class("fx-subtab-active", EqState::drawer)
            .id("eq-bands");
    }
    pub fn body(self: &Arc<Self>, cx: &mut Context) {
        VStack::new(cx, |cx| {
            HStack::new(cx, |cx| {
                Graph::new(self.clone())
                    .build(cx, |_| {})
                    .id("eq-graph")
                    .width(Stretch(1.))
                    .height(Stretch(1.))
                    .focusable(true);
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
                        P::lens().map(move |p| selected.filter(|&i| p.band_state(i).used)),
                        move |cx, idx| {
                            if let Some(i) = idx.get(cx) {
                                panel.band_header(cx, i, true);
                                panel.knobs(cx, Some(i), false);
                            } else {
                                bold_label(cx, "Double-click curve to add a band", "mini-label")
                                    .width(Stretch(1.))
                                    .height(Pixels(CONTROL_H))
                                    .child_space(Stretch(1.));
                            }
                        },
                    );
                });
                Element::new(cx)
                    .class("route-divider")
                    .width(Pixels(1.))
                    .height(Pixels(EQ_ROW_H));
                self.knobs(cx, None, false);
            })
            .id("eq-deck")
            .class("eq-bottom")
            .height(Pixels(EQ_FOOTER_H))
            .class("hardware-module")
            .child_left(Pixels(SPACE_LG))
            .child_right(Pixels(SPACE_LG))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.))
            .col_between(Pixels(SPACE_MD));
            HStack::new(cx, |cx| {
                for (i, label) in ["PRE", "POST", "PEAK", "FREEZE"].into_iter().enumerate() {
                    pill(cx, label, 58., move |cx| cx.emit(Action::Trace(i)))
                        .height(Pixels(PILL_H))
                        .toggle_class("fx-subtab-active", EqState::traces.map(move |t| t[i]));
                }
                if self.params.global().is_none() {
                    self.choice(
                        cx,
                        Pixels(100.),
                        EQ_TILT_ITEMS,
                        |p| p.display().0,
                        |p, i| p.set_display(true, i),
                    )
                    .height(Pixels(PILL_H));
                    self.choice(
                        cx,
                        Pixels(80.),
                        EQ_RANGE_ITEMS,
                        |p| p.display().1,
                        |p, i| p.set_display(false, i),
                    )
                    .height(Pixels(PILL_H));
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
                    .height(Pixels(PILL_H));
                    build_enum_dropdown(
                        cx,
                        P::lens(),
                        self.params.clone(),
                        self.gui.clone(),
                        |p| p.global().unwrap().range,
                        EQ_RANGE_ITEMS,
                    )
                    .width(Pixels(80.))
                    .height(Pixels(PILL_H));
                }
                Element::new(cx).width(Stretch(1.));
                let meters = self.meters.clone();
                bold_label(
                    cx,
                    P::lens().map(move |_| {
                        format!("PDC {} smp", meters.meters().reported_latency.load(Relaxed))
                    }),
                    "mini-label",
                )
                .width(Pixels(98.))
                .height(Pixels(PILL_H))
                .child_space(Stretch(1.))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
                if self.params.global().is_some() {
                    let panel = self.clone();
                    pill(cx, "BYPASS", 68., move |cx| {
                        let enabled = panel.params.global().unwrap().enabled;
                        panel.set(cx, enabled, !enabled.value());
                    })
                    .name("eq-bypass")
                    .height(Pixels(PILL_H))
                    .toggle_class(
                        "fx-subtab-active",
                        P::lens().map(|p| !p.global().unwrap().enabled.value()),
                    );
                }
            })
            .id("eq-status")
            .class("eq-bottom")
            .class("eq-status-strip")
            .height(Pixels(EQ_STATUS_H))
            .child_left(Pixels(SPACE_LG))
            .child_right(Pixels(SPACE_LG))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.))
            .col_between(Pixels(SPACE_LG));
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
fn default_shape(hz: f32) -> EqShape {
    use EqShape::*;
    match hz {
        ..40. => LowCut,
        ..80. => LowShelf,
        ..5000. => Bell,
        ..10000. => HighShelf,
        _ => HighCut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_choices_follow_enabled_bands() {
        use EqChannelView::*;
        let tabs = |bands: &[EqBandParams]| EqChannelView::tabs(EqChannelView::split(bands));
        let mut bands = [EqBandParams::default(); 2];
        bands[0].used = true;
        bands[1].placement = EqPlacement::Mid;
        assert_eq!(tabs(&bands), &[All]);
        bands[0].placement = EqPlacement::Right;
        assert_eq!(tabs(&bands), &[All, Left, Right]);
        bands[1].used = true;
        assert_eq!(tabs(&bands), &[All, Left, Right, Mid, Side]);
        bands[0].enabled = false;
        assert_eq!(tabs(&bands), &[All, Mid, Side]);
        bands[1].used = false;
        assert_eq!(tabs(&bands), &[All]);
    }

    #[test]
    fn focus_keeps_shared_nodes_and_sets_new_placement() {
        use EqChannelView::*;
        assert_eq!(All.placement(), EqPlacement::Stereo);
        for view in [Left, Right, Mid, Side] {
            assert!(view.includes(EqPlacement::Stereo));
            assert!(All.includes(view.placement()));
            for other in [Left, Right, Mid, Side] {
                assert_eq!(view.includes(other.placement()), view == other);
            }
        }
    }

    #[test]
    fn horizontal_shape_boundaries() {
        use EqShape::*;
        for (hz, shape) in [
            (39.99, LowCut),
            (40., LowShelf),
            (79.99, LowShelf),
            (80., Bell),
            (4999., Bell),
            (5000., HighShelf),
            (9999., HighShelf),
            (10000., HighCut),
        ] {
            assert_eq!(default_shape(hz), shape);
        }
    }
}
