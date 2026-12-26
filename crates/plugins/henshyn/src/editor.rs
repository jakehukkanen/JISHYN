//! Expanded standalone spectral workstation.
use crate::{
    HenshynModeParam, HenshynParams, HenshynResParam, HenshynScFilterSlopeParam,
    HenshynScFilterTypeParam, presets,
};
use jishyn_dsp::{
    HenshynTelemetry, henshyn_hi_split_hz, henshyn_hi_split_norm, henshyn_lo_split_hz,
    henshyn_lo_split_norm,
};
use jishyn_ui::{
    controls::{bold_label, build_enum_dropdown, build_param_readout_box, build_segmented_tab_bar},
    fx_units::{
        ExpandedStandaloneHeaderSpec, StandaloneFxUiData, build_expanded_standalone_shell,
        create_standalone_fx_editor,
    },
    scopes::ScopeFrame,
    shell::{TooltipState, UiKitEvent, UiShellState, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{KnobDimExt, RotaryKnob, capture_parameter_drag, pointer_inside_control},
};
use nih_plug::prelude::{Editor, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

type DataModel = StandaloneFxUiData<HenshynParams>;
type Picker = fn(&Arc<HenshynParams>) -> &FloatParam;
type Font = Cell<Option<vg::FontId>>;
#[derive(Clone)]
struct Panel {
    traces: Arc<[AtomicBool; 3]>,
    params: Arc<HenshynParams>,
    gui: Arc<dyn GuiContext>,
    meters: Arc<HenshynTelemetry>,
}
impl Panel {
    fn set<P: Param>(&self, cx: &mut EventContext, param: &P, value: P::Plain) {
        let setter = ParamSetter::new(self.gui.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
        cx.emit(UiKitEvent::ModValChanged);
    }
}
pub fn create(
    params: Arc<HenshynParams>,
    meters: Arc<HenshynTelemetry>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        presets::install(cx, params.clone(), gui.clone());
        let panel = Panel {
            traces: Arc::new(std::array::from_fn(|_| AtomicBool::new(true))),
            params: params.clone(),
            gui,
            meters: meters.clone(),
        };
        let header = panel.clone();
        build_expanded_standalone_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "HENSHYN",
                width: HENSHYN_WINDOW_W,
                height: HENSHYN_WINDOW_H,
            },
            params.clone(),
            theme,
            scale,
            true,
            move |cx| {
                use HenshynResParam::*;
                presets::header(cx, header.params.clone());
                bold_label(cx, "RES", "mini-label")
                    .width(Auto)
                    .height(Pixels(CONTROL_H))
                    .child_top(Stretch(1.))
                    .child_bottom(Stretch(1.))
                    .top(Stretch(1.))
                    .bottom(Stretch(1.));
                let meters = header.meters.clone();
                build_enum_dropdown(
                    cx,
                    DataModel::params,
                    header.params,
                    header.gui,
                    |p| &p.resolution,
                    &[
                        ("256", UltraTight),
                        ("512", Tight),
                        ("1024", Standard),
                        ("2048", High),
                        ("4096", Chord),
                    ],
                )
                .id("henshyn-res")
                .width(Pixels(64.))
                .height(Pixels(CONTROL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
                SidechainBadgeView {
                    meters,
                    bold_font: Font::default(),
                }
                .build(cx, |_| {})
                .width(Pixels(88.))
                .height(Pixels(PILL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
            },
            move |cx| build_body(cx, &panel),
        );
        presets::overlay(cx);
    })
}
fn build_body(cx: &mut Context, panel: &Panel) {
    let disabled = DataModel::params.map(|p| !p.enabled.value());
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            for build in [dna as fn(&mut Context, &Panel), routing] {
                VStack::new(cx, |cx| build(cx, panel))
                    .class("hardware-module")
                    .toggle_class("module-disabled", disabled.clone())
                    .width(Pixels(344.))
                    .height(Stretch(1.))
                    .child_space(Pixels(CARD_PAD))
                    .row_between(Pixels(SPACE_MD));
            }
        })
        .height(Pixels(276.))
        .col_between(Pixels(SPACE_LG));
        HStack::new(cx, |cx| {
            bank(
                cx,
                panel,
                "SCULPT",
                &[
                    ("FRMNT", |p| &p.formant, true),
                    ("DETAIL", |p| &p.detail, false),
                    ("SNAP", |p| &p.snap, false),
                ],
            );
            divider(cx);
            bank(
                cx,
                panel,
                "BANDS",
                &[
                    ("LO SPL", |p| &p.lo_split, false),
                    ("HI SPL", |p| &p.hi_split, false),
                ],
            );
            divider(cx);
            bank(
                cx,
                panel,
                "SC FILTER",
                &[("FREQ", |p| &p.sc_flt_freq, false)],
            );
            divider(cx);
            bank(
                cx,
                panel,
                "I/O & MIX",
                &[
                    ("A GN", |p| &p.a_gain, true),
                    ("SC GN", |p| &p.sc_gain, true),
                    ("MIX", |p| &p.mix, false),
                    ("OUT", |p| &p.out_gain, true),
                ],
            );
        })
        .class("hardware-module")
        .toggle_class("module-disabled", disabled)
        .height(Pixels(110.))
        .child_space(Pixels(CARD_PAD))
        .col_between(Pixels(SPACE_MD));
    })
    .row_between(Pixels(SPACE_LG));
}
fn divider(cx: &mut Context) {
    Element::new(cx)
        .class("seg-tab-sep")
        .width(Pixels(1.))
        .height(Stretch(1.));
}
fn bank(
    cx: &mut Context,
    panel: &Panel,
    title: &'static str,
    items: &[(&'static str, Picker, bool)],
) {
    let filter = title == "SC FILTER";
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            bold_label(cx, title, "mini-label")
                .height(Stretch(1.))
                .width(Stretch(1.))
                .child_top(Stretch(1.))
                .child_bottom(Stretch(1.));
            if title == "SCULPT" {
                let host = panel.clone();
                Button::new(
                    cx,
                    move |cx| {
                        host.set(
                            cx,
                            &host.params.formant_snap,
                            !host.params.formant_snap.value(),
                        )
                    },
                    |cx| bold_label(cx, "ST", "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    DataModel::params.map(|p| p.formant_snap.value()),
                )
                .width(Pixels(32.))
                .height(Pixels(PILL_H));
            }
        })
        .height(Pixels(PILL_H));
        HStack::new(cx, |cx| {
            if filter {
                use HenshynScFilterSlopeParam::*;
                use HenshynScFilterTypeParam::*;
                VStack::new(cx, |cx| {
                    build_enum_dropdown(
                        cx,
                        DataModel::params,
                        panel.params.clone(),
                        panel.gui.clone(),
                        |p| &p.sc_flt_type,
                        &[("HP", Hp), ("BP", Bp), ("LP", Lp)],
                    )
                    .id("henshyn-filter-type")
                    .width(Stretch(1.))
                    .height(Pixels(CONTROL_H));
                    build_enum_dropdown(
                        cx,
                        DataModel::params,
                        panel.params.clone(),
                        panel.gui.clone(),
                        |p| &p.sc_flt_slope,
                        &[
                            ("12 dB", Db12),
                            ("24 dB", Db24),
                            ("36 dB", Db36),
                            ("48 dB", Db48),
                        ],
                    )
                    .id("henshyn-filter-slope")
                    .width(Stretch(1.))
                    .height(Pixels(CONTROL_H));
                })
                .width(Pixels(64.))
                .row_between(Pixels(SPACE_LG))
                .child_top(Stretch(1.))
                .child_bottom(Stretch(1.));
            }
            for &(name, pick, bipolar) in items {
                VStack::new(cx, |cx| {
                    bold_label(cx, name, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    let knob = RotaryKnob::new(cx, DataModel::params, pick, bipolar)
                        .width(Pixels(HENSHYN_KNOB))
                        .height(Pixels(HENSHYN_KNOB))
                        .left(Stretch(1.))
                        .right(Stretch(1.));
                    if name == "FRMNT" {
                        knob.bind(
                            DataModel::params.map(|p| p.formant_snap.value()),
                            |knob, snap| {
                                let enabled = snap.get(&knob);
                                knob.snap_steps(if enabled { 48 } else { 0 });
                            },
                        );
                    }
                })
                .width(Stretch(1.))
                .row_between(Pixels(SPACE_MD))
                .child_top(Stretch(1.))
                .child_bottom(Stretch(1.));
            }
        })
        .height(Stretch(1.));
    })
    .width(Stretch(items.len() as f32 + if filter { 1.15 } else { 0. }))
    .row_between(Pixels(SPACE_SM));
}
fn dna(cx: &mut Context, panel: &Panel) {
    use HenshynModeParam::*;
    let host = panel.clone();
    build_segmented_tab_bar(
        cx,
        &[Cepstral, Geometric, Weave, Carve],
        DataModel::params.map(|p| p.mode.value()),
        |m| match m {
            Cepstral => "CEPSTRAL",
            Geometric => "GEOMETRIC",
            Weave => "WEAVE",
            Carve => "CARVE",
        },
        move |cx, v| host.set(cx, &host.params.mode, v),
    );
    HStack::new(cx, |cx| {
        HenshynMorphPad::new(panel)
            .build(cx, |_| {})
            .width(Stretch(1.))
            .height(Stretch(1.));
        HenshynPulseFader::new(panel)
            .build(cx, |_| {})
            .width(Pixels(42.))
            .height(Stretch(1.));
    })
    .height(Pixels(216.))
    .col_between(Pixels(SPACE_LG));
    HStack::new(cx, |cx| {
        let items: [(&str, Picker); 3] = [
            ("BODY", |p| &p.body),
            ("GRAIN", |p| &p.grain),
            ("PULSE", |p| &p.pulse),
        ];
        for (label, pick) in items {
            HStack::new(cx, |cx| {
                bold_label(cx, label, "mini-label")
                    .width(Auto)
                    .height(Stretch(1.))
                    .child_space(Stretch(1.));
                Scrub {
                    panel: panel.clone(),
                    pick,
                    drag: None,
                }
                .build(cx, move |cx| {
                    build_param_readout_box(cx, DataModel::params, pick)
                        .width(Stretch(1.))
                        .height(Stretch(1.))
                        .hoverable(false);
                })
                .cursor(CursorIcon::NsResize)
                .width(Stretch(1.))
                .height(Pixels(READOUT_H));
            })
            .col_between(Pixels(SPACE_SM))
            .width(Stretch(1.));
        }
    })
    .height(Pixels(PILL_H))
    .col_between(Pixels(SPACE_MD));
}
struct Scrub {
    panel: Panel,
    pick: Picker,
    drag: Option<(f32, f32)>,
}
impl Scrub {
    fn cancel(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter((self.pick)(&self.panel.params));
            release(cx);
        }
    }
}
fn release(cx: &mut EventContext) {
    cx.release();
    cx.unlock_cursor_icon();
    cx.set_active(false);
    cx.emit(UiKitEvent::HideTooltip);
    cx.needs_redraw();
}
impl View for Scrub {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let param = (self.pick)(&self.panel.params);
            match e {
                WindowEvent::MouseDown(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.drag = Some((cx.mouse().cursory, param.unmodulated_plain_value()));
                    ParamSetter::new(self.panel.gui.as_ref()).begin_set_parameter(param);
                    capture_parameter_drag(cx, Self::cancel);
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.panel.set(cx, param, param.default_plain_value())
                }
                WindowEvent::MouseMove(_, y) if self.drag.is_some() => {
                    let (last, value) = self.drag.unwrap();
                    let sensitivity = if cx.modifiers().shift() { 0.12 } else { 1. };
                    let v = (value + (last - *y) * sensitivity / (150. * cx.scale_factor()))
                        .clamp(0., 1.);
                    self.drag = Some((*y, v));
                    ParamSetter::new(self.panel.gui.as_ref()).set_parameter(param, v);
                    cx.emit(UiKitEvent::ModValChanged);
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => self.cancel(cx),
                _ => return,
            }
            meta.consume();
        });
    }
}
fn routing(cx: &mut Context, panel: &Panel) {
    HStack::new(cx, |cx| {
        bold_label(cx, "SPECTRUM", "mini-label")
            .width(Stretch(1.))
            .height(Stretch(1.))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.));
        let theme = &cx.data::<UiShellState>().unwrap().active_theme;
        let (a, b, out) = theme.dual_spectrum_colors();
        let colors = [a, b, out].map(theme::hex_to_rgb);
        for (i, label) in ["A", "SC", "OUT"].into_iter().enumerate() {
            let traces = panel.traces.clone();
            let active = traces.clone();
            Button::new(
                cx,
                move |cx| {
                    traces[i].fetch_xor(true, Relaxed);
                    cx.emit(UiKitEvent::ModValChanged);
                    cx.needs_redraw();
                },
                move |cx| {
                    bold_label(cx, label, "mini-label")
                        .color(Color::rgb(colors[i].0, colors[i].1, colors[i].2))
                        .hoverable(false)
                },
            )
            .id(["trace-a", "trace-sc", "trace-out"][i])
            .class("fx-mb-side-btn")
            .opacity(
                DataModel::val_rev.map(move |_| if active[i].load(Relaxed) { 1.0 } else { 0.38 }),
            )
            .left(Pixels(SPACE_SM))
            .width(Pixels(38.))
            .height(Pixels(PILL_H));
        }
    })
    .height(Pixels(PILL_H));
    HenshynSpectrumScope {
        drag: None,
        hover: false,
        panel: panel.clone(),
        bold_font: Font::default(),
    }
    .build(cx, |_| {})
    .height(Pixels(148.));
    HenshynMetersView {
        meters: panel.meters.clone(),
        bold_font: Font::default(),
    }
    .build(cx, |_| {})
    .height(Pixels(56.));
    HStack::new(cx, |cx| {
        for bypass in [false, true] {
            let host = panel.clone();
            Button::new(
                cx,
                move |cx| {
                    let param = if bypass {
                        &host.params.enabled
                    } else {
                        &host.params.sc_listen
                    };
                    host.set(cx, param, !param.value());
                },
                move |cx| {
                    bold_label(
                        cx,
                        if bypass { "BYPASS" } else { "SC LISTEN" },
                        "mini-label",
                    )
                    .hoverable(false)
                },
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                DataModel::params.map(move |p| {
                    if bypass {
                        !p.enabled.value()
                    } else {
                        p.sc_listen.value()
                    }
                }),
            )
            .width(Stretch(1.))
            .height(Pixels(CONTROL_H));
        }
    })
    .height(Pixels(CONTROL_H))
    .col_between(Pixels(SPACE_MD));
}

fn text(canvas: &mut Canvas, font: &Font, x: f32, y: f32, s: &str, size: f32, color: &str) {
    if let Some(id) = ensure_canvas_bold_font(canvas, font) {
        let mut paint = vg::Paint::color(vg_color(color, 255));
        paint.set_font(&[id]);
        paint.set_font_size(size);
        paint.set_text_align(vg::Align::Center);
        paint.set_text_baseline(vg::Baseline::Middle);
        let _ = canvas.fill_text(x, y, s, &paint);
    }
}
fn line(canvas: &mut Canvas, x: f32, y: f32, x2: f32, y2: f32, color: &str, alpha: u8, width: f32) {
    let mut path = vg::Path::new();
    path.move_to(x, y);
    path.line_to(x2, y2);
    let mut paint = vg::Paint::color(vg_color(color, alpha));
    paint.set_line_width(width);
    canvas.stroke_path(&path, &paint);
}
fn dot(canvas: &mut Canvas, x: f32, y: f32, r: f32, color: &str, alpha: u8) {
    let mut path = vg::Path::new();
    path.circle(x, y, r);
    canvas.fill_path(&path, &vg::Paint::color(vg_color(color, alpha)));
}

// Both controls share a gesture lifetime. Only the pad writes the horizontal axis.
struct Gesture<const PAD: bool> {
    panel: Panel,
    bold_font: Font,
    drag: Option<(f32, f32)>,
}
type HenshynMorphPad = Gesture<true>;
type HenshynPulseFader = Gesture<false>;
impl<const PAD: bool> Gesture<PAD> {
    fn new(panel: &Panel) -> Self {
        Self {
            panel: panel.clone(),
            bold_font: Font::default(),
            drag: None,
        }
    }
    fn axes(&self) -> (Option<&FloatParam>, &FloatParam) {
        let p = &self.panel.params;
        if PAD {
            (Some(&p.body), &p.grain)
        } else {
            (None, &p.pulse)
        }
    }
    fn cancel_active_drag(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_none() {
            return;
        }
        cx.release();
        cx.unlock_cursor_icon();
        cx.set_active(false);
        let setter = ParamSetter::new(self.panel.gui.as_ref());
        let (x, y) = self.axes();
        if let Some(p) = x {
            setter.end_set_parameter(p);
        }
        setter.end_set_parameter(y);
        cx.emit(UiKitEvent::HideTooltip);
        cx.needs_redraw();
    }
    fn position(cx: &EventContext) -> (f32, f32) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let pad = if PAD { 12. } else { 28. } * d;
        (
            (cx.mouse().cursorx - b.x - 12. * d) / (b.w - 24. * d).max(1.),
            1. - (cx.mouse().cursory - b.y - pad) / (b.h - 2. * pad).max(1.),
        )
    }
    fn update(&mut self, cx: &mut EventContext, reset: bool) {
        let (x, y) = Self::position(cx);
        let (old_x, old_y) = self.drag.replace((x, y)).unwrap_or((x, y));
        let setter = ParamSetter::new(self.panel.gui.as_ref());
        let (horizontal, vertical) = self.axes();
        let set = |param: &FloatParam, v: f32, old: f32| {
            let value = if reset {
                // Double-click centers both pad axes for an even blend. PULSE restores its default.
                if PAD {
                    0.5
                } else {
                    param.default_plain_value()
                }
            } else if cx.modifiers().shift() {
                param.value() + (v - old) * 0.1
            } else {
                v
            };
            setter.set_parameter(param, value.clamp(0., 1.));
        };
        if let Some(p) = horizontal {
            set(p, x, old_x);
        }
        set(vertical, y, old_y);
        cx.emit(UiKitEvent::ModValChanged);
    }
}
impl<const PAD: bool> View for Gesture<PAD> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            match e {
                WindowEvent::MouseDown(MouseButton::Left)
                | WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                    if !pointer_inside_control(cx) {
                        return;
                    }
                    if self.drag.is_none() {
                        let setter = ParamSetter::new(self.panel.gui.as_ref());
                        let (x, y) = self.axes();
                        if let Some(p) = x {
                            setter.begin_set_parameter(p);
                        }
                        setter.begin_set_parameter(y);
                        capture_parameter_drag(cx, Self::cancel_active_drag);
                    }
                    self.update(cx, matches!(e, WindowEvent::MouseDoubleClick(_)));
                }
                WindowEvent::MouseMove(..) if self.drag.is_some() => self.update(cx, false),
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => {
                    self.cancel_active_drag(cx);
                }
                _ => return,
            }
            meta.consume();
        });
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        let f = ScopeFrame::begin(
            canvas,
            b,
            d,
            12.,
            if PAD { 12. } else { 28. },
            self.panel.params.enabled.value(),
            &p,
        );
        let (horizontal, v) = self.axes();
        let x = f.ix + f.iw * horizontal.map_or(0.5, |h| h.value());
        let y = f.bottom - f.ih * v.value();
        let mid = b.x + b.w / 2.;
        let (source_a, source_b, _) = p.dual_spectrum_colors();
        if PAD {
            for i in 0..=8 {
                let dx = f.ix + i as f32 * f.iw / 8.;
                let dy = f.iy + i as f32 * f.ih / 8.;
                let alpha = if i == 4 { 135 } else { 42 };
                line(canvas, dx, f.iy, dx, f.bottom, &p.text_dim, alpha, d);
                line(canvas, f.ix, dy, f.ix + f.iw, dy, &p.text_dim, alpha, d);
            }
            line(canvas, x, f.iy, x, f.bottom, &p.accent_primary, 130, d);
            line(canvas, f.ix, y, f.ix + f.iw, y, &p.accent_primary, 130, d);
            for (s, a, b, c) in [
                ("A", f.ix + 8. * d, f.bottom - 9. * d, source_a),
                ("B", f.ix + f.iw - 8. * d, f.iy + 9. * d, source_b),
                ("BODY", mid, f.bottom - 9. * d, &p.text_muted),
                (
                    "GRAIN",
                    f.ix + 22. * d,
                    f.iy + f.ih / 2. - 9. * d,
                    &p.text_muted,
                ),
            ] {
                text(canvas, &self.bold_font, a, b, s, 10. * d, c);
            }
        } else {
            line(canvas, x, f.iy, x, f.bottom, &p.border_light, 210, 4. * d);
            line(canvas, x, y, x, f.bottom, &p.accent_primary, 215, 3. * d);
            for (s, dy, c) in [
                ("B", 14., source_b),
                ("A", b.h / d - 19., source_a),
                ("PULSE", b.h / d - 7., &p.text_primary),
            ] {
                text(canvas, &self.bold_font, x, b.y + dy * d, s, 9. * d, c);
            }
        }
        for (r, a) in [(12., 30), (9., 70), (6., 255)] {
            dot(canvas, x, y, r * d, &p.accent_primary, a);
        }
        dot(canvas, x, y, 2.5 * d, &p.text_bright, 255);
        f.end(canvas, &p);
    }
}

struct SidechainBadgeView {
    meters: Arc<HenshynTelemetry>,
    bold_font: Font,
}
impl View for SidechainBadgeView {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        let active = self.meters.sc_active.load(Relaxed);
        let color = if active { &p.mod_env } else { &p.text_dim };
        let y = b.y + b.h / 2.;
        let mut pill = vg::Path::new();
        pill.rounded_rect(b.x, b.y, b.w, b.h, b.h / 2.);
        canvas.fill_path(&pill, &vg::Paint::color(vg_color(&p.surface_dark, 255)));
        dot(canvas, b.x + 11. * d, y, 3. * d, color, 255);
        if !active {
            dot(canvas, b.x + 11. * d, y, 2. * d, &p.surface_dark, 255);
        }
        text(
            canvas,
            &self.bold_font,
            b.x + b.w * 0.56,
            y,
            if active { "SC ACTIVE" } else { "NO SC" },
            10. * d,
            color,
        );
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Lo,
    Hi,
}
impl Edge {
    fn param(self, p: &HenshynParams) -> &FloatParam {
        match self {
            Self::Lo => &p.lo_split,
            Self::Hi => &p.hi_split,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Lo => "LO",
            Self::Hi => "HI",
        }
    }
    fn hz(self, p: &HenshynParams) -> f32 {
        let hi = henshyn_hi_split_hz(p.hi_split.value());
        match self {
            Self::Lo => {
                let lo = henshyn_lo_split_hz(p.lo_split.value());
                if hi > 0. { lo.min(hi) } else { lo }
            }
            Self::Hi => hi,
        }
    }
    fn position(self, p: &HenshynParams) -> f32 {
        self.position_for_hz(self.hz(p))
    }
    fn position_for_hz(self, hz: f32) -> f32 {
        if hz == 0. {
            if self == Self::Lo { 0. } else { 1. }
        } else {
            (hz / 20.).ln() / 1000_f32.ln()
        }
    }
    fn drag_value(self, pos: f32, p: &HenshynParams) -> (f32, f32) {
        let hz = 20. * 1000_f32.powf(pos);
        let (value, effective_hz) = match self {
            Self::Lo => {
                let hi = Self::Hi.hz(p);
                let v = henshyn_lo_split_norm(if hi > 0. { hz.min(hi) } else { hz });
                (v, henshyn_lo_split_hz(v))
            }
            Self::Hi => {
                let v = if pos >= 1. {
                    1.
                } else {
                    henshyn_hi_split_norm(hz.max(henshyn_lo_split_hz(p.lo_split.value())))
                };
                (v, henshyn_hi_split_hz(v))
            }
        };
        // Anchor the next delta at the limit even if the host applies edits later.
        // Keep sub-threshold movement so small drags can leave LO's OFF range.
        let anchor = if effective_hz == 0. {
            pos
        } else {
            self.position_for_hz(effective_hz)
        };
        (value, anchor)
    }
}
struct HenshynSpectrumScope {
    drag: Option<(Edge, f32, f32)>,
    hover: bool,
    panel: Panel,
    bold_font: Font,
}
impl HenshynSpectrumScope {
    fn hit(&self, cx: &EventContext) -> Option<Edge> {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let offset = cx.mouse().cursorx - b.x - 7. * d;
        let distance =
            |edge: Edge| (offset - edge.position(&self.panel.params) * (b.w - 14. * d)).abs();
        let lo = distance(Edge::Lo);
        let hi = distance(Edge::Hi);
        if lo.min(hi) > 12. * d {
            return None;
        }
        let top = cx.mouse().cursory < b.y + b.h * 0.5;
        Some(if (lo - hi).abs() < 2. * d {
            if top { Edge::Lo } else { Edge::Hi }
        } else if lo < hi {
            Edge::Lo
        } else {
            Edge::Hi
        })
    }
    fn cursor(&mut self, cx: &mut EventContext, on: bool) {
        if self.hover != on {
            self.hover = on;
            cx.emit(WindowEvent::SetCursor(if on {
                CursorIcon::EwResize
            } else {
                CursorIcon::Default
            }));
        }
    }
    fn cancel(&mut self, cx: &mut EventContext) {
        if let Some((edge, ..)) = self.drag.take() {
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter(edge.param(&self.panel.params));
            release(cx);
            self.cursor(cx, false);
        }
    }
    fn tooltip(&self, cx: &mut EventContext, edge: Edge, value: f32) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let param = edge.param(&self.panel.params);
        cx.emit(UiKitEvent::ShowTooltip(TooltipState {
            visible: true,
            text: format!(
                "{}  {}",
                edge.name(),
                param.normalized_value_to_string(value, true)
            ),
            center_x: cx.mouse().cursorx / d,
            anchor_top: b.y / d,
            anchor_bottom: b.bottom() / d,
        }));
    }
}
impl View for HenshynSpectrumScope {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            match e {
                WindowEvent::MouseDown(MouseButton::Left)
                | WindowEvent::MouseDoubleClick(MouseButton::Left)
                    if pointer_inside_control(cx) =>
                {
                    let Some(edge) = self.hit(cx) else {
                        return;
                    };
                    let param = edge.param(&self.panel.params);
                    if matches!(e, WindowEvent::MouseDoubleClick(_)) {
                        self.panel.set(cx, param, param.default_plain_value());
                        self.cursor(cx, false);
                    } else {
                        ParamSetter::new(self.panel.gui.as_ref()).begin_set_parameter(param);
                        self.drag = Some((
                            edge,
                            cx.mouse().cursorx,
                            if edge == Edge::Lo && edge.hz(&self.panel.params) == 0. {
                                let pad = 7. * cx.scale_factor();
                                ((cx.mouse().cursorx - cx.bounds().x - pad)
                                    / (cx.bounds().w - 2. * pad).max(1.))
                                .clamp(0., 1.)
                            } else {
                                edge.position(&self.panel.params)
                            },
                        ));
                        self.tooltip(cx, edge, param.value());
                        self.cursor(cx, true);
                        capture_parameter_drag(cx, Self::cancel);
                    }
                }
                WindowEvent::MouseMove(x, _) => {
                    if let Some((edge, last, pos)) = self.drag {
                        let sensitivity = if cx.modifiers().shift() { 0.1 } else { 1. };
                        let pos = (pos
                            + (*x - last) * sensitivity
                                / (cx.bounds().w - 14. * cx.scale_factor()).max(1.))
                        .clamp(0., 1.);
                        let (v, anchor) = edge.drag_value(pos, &self.panel.params);
                        self.drag = Some((edge, *x, anchor));
                        ParamSetter::new(self.panel.gui.as_ref())
                            .set_parameter(edge.param(&self.panel.params), v);
                        self.tooltip(cx, edge, v);
                        cx.emit(UiKitEvent::ModValChanged);
                        cx.needs_redraw();
                    } else {
                        let on = self.hit(cx).is_some();
                        self.cursor(cx, on);
                        return;
                    }
                }
                WindowEvent::MouseOut if self.drag.is_none() => {
                    self.cursor(cx, false);
                    return;
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => self.cancel(cx),
                _ => return,
            }
            meta.consume();
        });
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let d = cx.scale_factor();
        let f = ScopeFrame::begin(
            canvas,
            cx.bounds(),
            d,
            7.,
            6.,
            self.panel.params.enabled.value(),
            &p,
        );
        let bottom = f.bottom - 14. * d;
        let x = |hz: f32| f.ix + f.iw * (hz / 20.).ln() / 1000_f32.ln();
        let label_min = f.ix + 8. * d;
        let label_max = (f.ix + f.iw - 10. * d).max(label_min);
        for (hz, label) in [
            (60., "60"),
            (200., "200"),
            (1000., "1k"),
            (4000., "4k"),
            (16000., "16k"),
        ] {
            line(canvas, x(hz), f.iy, x(hz), bottom, &p.text_dim, 75, d);
            text(
                canvas,
                &self.bold_font,
                x(hz).clamp(label_min, label_max),
                0.5 * (bottom + f.bounds.bottom()),
                label,
                9. * d,
                &p.text_muted,
            );
        }
        for i in 0..=4 {
            let y = f.iy + (bottom - f.iy) * i as f32 / 4.;
            line(canvas, f.ix, y, f.ix + f.iw, y, &p.text_dim, 55, d);
        }
        let meters = &self.panel.meters;
        let (source_a, source_b, output) = p.dual_spectrum_colors();
        for (i, (values, color)) in [
            (&meters.spec_a, source_a),
            (&meters.spec_b, source_b),
            (&meters.spec_out, output),
        ]
        .into_iter()
        .enumerate()
        {
            if !self.panel.traces[i].load(Relaxed) {
                continue;
            }
            jishyn_ui::scopes::spectrum::draw(canvas, &f, bottom, color, true, |k| {
                f32::from_bits(values[k].load(Relaxed))
            });
        }
        for edge in [Edge::Lo, Edge::Hi] {
            let low = edge == Edge::Lo;
            let active = edge.hz(&self.panel.params) > 0.;
            let center = f.ix + edge.position(&self.panel.params) * f.iw;
            let color = if active { &p.text_bright } else { &p.text_dim };
            if active {
                let mut zone = vg::Path::new();
                let (left, right) = if low {
                    (f.ix, center)
                } else {
                    (center, f.ix + f.iw)
                };
                zone.rect(left, f.iy, right - left, bottom - f.iy);
                canvas.fill_path(&zone, &vg::Paint::color(vg_color(&p.surface_mid, 135)));
                let mut y = f.iy;
                while y < bottom {
                    line(
                        canvas,
                        center,
                        y,
                        center,
                        (y + 4. * d).min(bottom),
                        color,
                        200,
                        d,
                    );
                    y += 7. * d;
                }
            }
            let tab_x = center.clamp(f.ix + 6. * d, (f.ix + f.iw - 6. * d).max(f.ix + 6. * d));
            let tab_y = if low { f.iy + 6. * d } else { bottom - 6. * d };
            let mut tab = vg::Path::new();
            tab.rounded_rect(tab_x - 11. * d, tab_y - 6. * d, 22. * d, 12. * d, 2. * d);
            canvas.fill_path(&tab, &vg::Paint::color(vg_color(&p.surface_hover, 245)));
            text(
                canvas,
                &self.bold_font,
                tab_x,
                tab_y,
                edge.name(),
                9. * d,
                color,
            );
        }
        f.end(canvas, &p);
    }
}
struct HenshynMetersView {
    meters: Arc<HenshynTelemetry>,
    bold_font: Font,
}
impl View for HenshynMetersView {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let p = theme::current_palette(cx);
        let d = cx.scale_factor();
        let m = &self.meters;
        let (source_a, source_b, output) = p.dual_spectrum_colors();
        for (i, (label, peak, color)) in [
            ("IN A", &m.peak_a, source_a),
            ("SC B", &m.peak_b, source_b),
            ("OUT", &m.peak_out, output),
        ]
        .iter()
        .enumerate()
        {
            let db = 20. * f32::from_bits(peak.load(Relaxed)).max(1e-5).log10();
            let y = b.y + b.h * (i as f32 + 0.5) / 3.;
            let start = b.x + 38. * d;
            let width = b.w - 96. * d;
            text(
                canvas,
                &self.bold_font,
                b.x + 16. * d,
                y,
                label,
                10. * d,
                color,
            );
            line(
                canvas,
                start,
                y,
                start + width,
                y,
                &p.surface_dark,
                255,
                6. * d,
            );
            line(
                canvas,
                start,
                y,
                start + width * ((db + 60.) / 60.).clamp(0., 1.),
                y,
                color,
                255,
                6. * d,
            );
            let value = if db < -90. {
                "-inf dB".into()
            } else {
                format!("{db:.1} dB")
            };
            text(
                canvas,
                &self.bold_font,
                b.x + b.w - 26. * d,
                y,
                &value,
                10. * d,
                &p.text_primary,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_drag_reverses_immediately_after_overshoot() {
        let p = HenshynParams::default();
        let (lo, anchor) = Edge::Lo.drag_value(0.95, &p);
        assert_eq!(lo, 1.);
        assert!(Edge::Lo.drag_value(anchor - 0.001, &p).0 < lo);

        let (hi, anchor) = Edge::Hi.drag_value(0.05, &p);
        assert_eq!(hi, 0.);
        assert!(Edge::Hi.drag_value(anchor + 0.001, &p).0 > hi);
    }

    #[test]
    fn low_split_can_leave_off_in_fine_steps() {
        let p = HenshynParams::default();
        let mut anchor = 0.;
        // 40 Hz lies just beyond 10% of the 20 Hz–20 kHz axis.
        for _ in 0..11 {
            anchor = Edge::Lo.drag_value(anchor + 0.01, &p).1;
        }
        assert!(Edge::Lo.drag_value(anchor, &p).0 > 0.);
    }
}
