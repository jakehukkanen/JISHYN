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
    /// Mount only visible rows. Offscreen knobs would otherwise register drop targets
    /// over the footer and modulation source dock.
    fn drawer(self: &Arc<Self>, cx: &mut Context) {
        const PER_PAGE: usize = 4;
        let host = self.clone();
        let mask = P::lens().map(|p| {
            (0..EQ_MAX_BANDS).fold(0u16, |mask, i| mask | ((p.band_state(i).used as u16) << i))
        });
        VStack::new(cx, move |cx| {
            Binding::new(cx, mask, move |cx, mask| {
                let mask = mask.get(cx);
                let pages: Vec<_> = (0..EQ_MAX_BANDS / PER_PAGE)
                    .filter(|page| mask & (0xf << (page * PER_PAGE)) != 0)
                    .collect();
                let first = pages.first().copied().unwrap_or(0);
                let current = EqState::selected.map(move |selection| {
                    selection
                        .filter(|i| mask & (1 << i) != 0)
                        .map_or(first, |i| i / PER_PAGE)
                });
                let paged = pages.len() > 1;
                let panel = host.clone();
                Binding::new(cx, current, move |cx, page| {
                    let start = page.get(cx) * PER_PAGE;
                    let pad = if paged { SPACE_SM } else { CARD_PAD };
                    for i in start..start + PER_PAGE {
                        if mask & (1 << i) == 0 {
                            continue;
                        }
                        VStack::new(cx, |cx| {
                            panel.band_header(cx, i, false);
                            panel.knobs(cx, Some(i), false);
                        })
                        .class("hardware-module")
                        .class("eq-row")
                        .child_space(Pixels(pad))
                        .row_between(Pixels(SPACE_SM))
                        .height(Pixels(CONTROL_H + EQ_ROW_H + SPACE_SM + 2. * pad));
                    }
                });
                if paged {
                    build_segmented_tab_bar(
                        cx,
                        &pages,
                        current,
                        |i| ["1–4", "5–8", "9–12", "13–16"][i],
                        move |cx, page| {
                            let start = page * PER_PAGE;
                            cx.emit(Action::Select(
                                (start..start + PER_PAGE).find(|i| mask & (1 << i) != 0),
                            ));
                        },
                    )
                    .height(Pixels(CONTROL_H));
                }
            });
        })
        .id("eq-drawer")
        .width(Pixels(EQ_DRAWER_W))
        .height(Stretch(1.))
        .row_between(Pixels(SPACE_XS))
        .child_right(Pixels(FX_LANE_SCROLL_GUTTER));
    }
    fn choice<T: Sync + 'static>(
        &self,
        cx: &mut Context,
        width: Units,
        items: &'static [(&'static str, T)],
        get: impl Fn(&P) -> usize + Send + Sync + Copy + 'static,
        set: impl Fn(&P, usize) + Send + Sync + Copy + 'static,
    ) {
        let p = self.params.clone();
        let change = move |cx: &mut EventContext, i| {
            set(&p, i);
            cx.emit(UiKitEvent::ModValChanged);
            cx.emit(PopupEvent::Close);
            cx.needs_redraw();
        };
        let scroll = change.clone();
        let values = self.params.clone();
        crate::controls::ScrollDropdown::new(
            cx,
            move |cx, step| {
                scroll(
                    cx,
                    (get(&values) as isize + step).rem_euclid(items.len() as isize) as usize,
                )
            },
            move |cx| {
                Dropdown::new(
                    cx,
                    move |cx| {
                        HStack::new(cx, move |cx| {
                            crate::controls::build_dropdown_trigger_labels(
                                cx,
                                P::lens().map(move |p| items[get(p)].0.to_owned()),
                            )
                        })
                    },
                    move |cx| {
                        VStack::new(cx, |cx| {
                            for (i, (label, _)) in items.iter().enumerate() {
                                let cb = change.clone();
                                bold_label(cx, *label, "dropdown-item")
                                    .on_press(move |cx| cb(cx, i));
                            }
                        })
                        .height(Auto);
                    },
                )
            },
        )
        .width(width)
        .height(Pixels(CONTROL_H));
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
            if self.params.global().is_none() {
                self.choice(
                    cx,
                    Stretch(1.),
                    EQ_SHAPE_ITEMS,
                    move |p| p.band_state(i).shape as usize,
                    move |p, j| {
                        let mut b = p.band_state(i);
                        b.shape = EQ_SHAPE_ITEMS[j].1.into();
                        p.write_band(i, b)
                    },
                );
                if wide {
                    self.choice(
                        cx,
                        Pixels(72.),
                        EQ_SLOPE_ITEMS,
                        move |p| p.band_state(i).slope as usize,
                        move |p, j| {
                            let mut b = p.band_state(i);
                            b.slope = EQ_SLOPE_ITEMS[j].1.into();
                            p.write_band(i, b)
                        },
                    );
                }
                self.choice(
                    cx,
                    Pixels(42.),
                    EQ_PLACEMENT_ITEMS,
                    move |p| p.band_state(i).placement as usize,
                    move |p, j| {
                        let mut b = p.band_state(i);
                        b.placement = EQ_PLACEMENT_ITEMS[j].1.into();
                        p.write_band(i, b)
                    },
                );
                for (solo, label) in [(true, "S"), (false, "ON")] {
                    let panel = self.clone();
                    pill(cx, label, if solo { CONTROL_H } else { 28. }, move |cx| {
                        panel.edit_band(cx, i, |b| {
                            if solo {
                                b.solo = !b.solo
                            } else {
                                b.enabled = !b.enabled
                            }
                        })
                    })
                    .toggle_class(
                        "fx-subtab-active",
                        P::lens().map(move |p| {
                            if solo {
                                p.band_state(i).solo
                            } else {
                                p.band_state(i).enabled
                            }
                        }),
                    );
                }
            } else {
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    move |p| p.band(i).unwrap().shape,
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
                        move |p| p.band(i).unwrap().slope,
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
                    move |p| p.band(i).unwrap().placement,
                    EQ_PLACEMENT_ITEMS,
                )
                .width(Pixels(42.))
                .height(Pixels(CONTROL_H));
                let panel = self.clone();
                pill(cx, "S", CONTROL_H, move |cx| {
                    let s = panel.params.band(i).unwrap().solo;
                    panel.set(cx, s, !s.value())
                })
                .toggle_class(
                    "fx-subtab-active",
                    P::lens().map(move |p| p.band(i).unwrap().solo.value()),
                );
                LedToggleSwitch::new(cx, P::lens(), move |p| p.band(i).unwrap().enabled, "", "")
                    .width(Pixels(FX_UNIT_LED_W))
                    .height(Pixels(CONTROL_H));
            }
            let panel = self.clone();
            CrossButton::new(cx, move |cx| panel.remove(cx, i))
                .width(Pixels(CONTROL_H))
                .height(Pixels(CONTROL_H));
        })
        .height(Pixels(CONTROL_H))
        .width(if wide { Pixels(336.) } else { Stretch(1.) })
        .col_between(Pixels(SPACE_XS));
    }
    fn knobs(&self, cx: &mut Context, band: Option<usize>, compact: bool) {
        let (titles, size) = if compact {
            (["SCALE", "GAIN", "MIX"], KNOB_FX_UNIT_2X2)
        } else if band.is_some() {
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
                    let idx = band.map_or(k, |i| 3 + i * 3 + k);
                    let target = self.params.mod_target(band, k);
                    let fmt: crate::widgets::ValueFormatter = Arc::new(move |n, _| eq_text(idx, n));
                    if let Some(i) = band
                        && self.params.global().is_none()
                    {
                        let read = self.params.clone();
                        let write = read.clone();
                        RotaryKnob::local(
                            cx,
                            move || read.band_state(i).normalized(k),
                            move |n| {
                                let mut b = write.band_state(i);
                                b.set_normalized(k, n);
                                write.write_band(i, b)
                            },
                            EqBandParams::default().normalized(k),
                            k == 1,
                            target,
                            fmt,
                        )
                    } else {
                        RotaryKnob::new_with_opt_mod_formatter(
                            cx,
                            P::lens(),
                            move |p| match band {
                                Some(i) => p.band(i).unwrap().values[k],
                                None => p.globals()[k],
                            },
                            k == 1 || (band.is_none() && k == 0),
                            target,
                            self.params.global().is_none().then_some(fmt),
                        )
                        .default_norm(self.params.global().is_none().then_some([0.75, 0.5, 1.][k]))
                    }
                    .enabled_by(self.params.clone(), move |p| {
                        p.global().is_none()
                            || band.is_none_or(|i| k != 1 || p.band_state(i).shape.has_gain())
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
        .width(if compact || band.is_some() {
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
                    let n = p.snapshot().bands.iter().filter(|b| b.used).count();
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
    compact: Option<(usize, usize)>,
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
            compact: None,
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
            range: EQ_RANGE_ITEMS[self.panel.params.display().1].1.db(),
        }
    }
    fn cancel(&mut self, cx: &mut EventContext) {
        if let Some(drag) = self.drag.take() {
            let setter = ParamSetter::new(self.panel.gui.as_ref());
            for param in self
                .panel
                .params
                .band(drag.index)
                .into_iter()
                .flat_map(|b| b.values)
            {
                setter.end_set_parameter(param)
            }
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }
    fn text(&self, c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: &str) {
        if self.compact.is_some() {
            return;
        }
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
            if let Some((bus, slot)) = self.compact {
                if matches!(e, WindowEvent::MouseDoubleClick(MouseButton::Left)) && inside {
                    cx.emit(crate::fx_rack::FxRackEvent::OpenFxPopout(bus, slot));
                    meta.consume();
                }
                return;
            }
            let hit = || {
                let snapshot = self.panel.params.snapshot();
                (0..EQ_MAX_BANDS).rev().find(|&i| {
                    let band = snapshot.bands[i];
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
                        self.panel.edit_band(cx, i, |b| b.enabled = !b.enabled);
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
                        for param in self
                            .panel
                            .params
                            .band(index)
                            .into_iter()
                            .flat_map(|b| b.values)
                        {
                            setter.begin_set_parameter(param)
                        }
                        self.drag = Some(Drag {
                            index,
                            x,
                            y,
                            values: {
                                let b = self.panel.params.band_state(index);
                                [b.normalized(0), b.gain_db, b.normalized(2)]
                            },
                        });
                        capture_parameter_drag(cx, Self::cancel);
                    }
                }
                WindowEvent::MouseMove(..) => {
                    self.hover = hit();
                    if let Some(drag) = &mut self.drag {
                        let mut band = self.panel.params.band_state(drag.index);
                        let controls = self.panel.params.band(drag.index);
                        let setter = ParamSetter::new(self.panel.gui.as_ref());
                        let dx = (x - drag.x) * fine / b.w;
                        let dy = (drag.y - y) * fine / b.h;
                        drag.x = x;
                        drag.y = y;

                        let alt = cx.modifiers().contains(Modifiers::ALT);
                        let [f, g, resonance] = &mut drag.values;
                        if !alt {
                            *f = (*f + dx * eq_freq_norm(10000.)).clamp(0., 1.);
                            if let Some(p) = &controls {
                                setter.set_parameter(p.values[0], *f)
                            } else {
                                band.set_normalized(0, *f)
                            }
                        }
                        if alt || !band.shape.has_gain() {
                            *resonance = (*resonance + dy).clamp(0., 1.);
                            if let Some(p) = &controls {
                                setter.set_parameter(p.values[2], *resonance)
                            } else {
                                band.set_normalized(2, *resonance)
                            }
                        } else {
                            *g = (*g + dy * 2. * plot.range).clamp(EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB);
                            if let Some(p) = &controls {
                                setter.set_parameter(p.values[1], *g)
                            } else {
                                band.gain_db = *g
                            }
                        }
                        if controls.is_none() {
                            self.panel.params.write_band(drag.index, band)
                        }
                        cx.emit(UiKitEvent::ModValChanged);
                    }
                }
                WindowEvent::MouseOut => self.hover = None,
                WindowEvent::MouseUp(MouseButton::Left) => self.cancel(cx),
                WindowEvent::MouseScroll(_, dy) if inside => {
                    let Some(i) = hit() else { return };
                    self.panel.edit_band(cx, i, |b| {
                        b.set_normalized(2, b.normalized(2) + dy * 0.025 * fine)
                    });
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
            .filter(|&i| self.compact.is_none() && params.bands[i].used);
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
        let tilt = EQ_TILT_ITEMS[self.panel.params.display().0].1.db();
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
            dot.circle(
                x,
                y,
                if self.compact.is_some() {
                    3. * d
                } else {
                    9. * d
                },
            );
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
