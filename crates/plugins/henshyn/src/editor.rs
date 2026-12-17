//! Expanded standalone spectral workstation.
use crate::{HenshynModeParam, HenshynParams, HenshynResParam};
use jishyn_dsp::{HenshynTelemetry, henshyn_sub_keep_hz};
use jishyn_ui::{
    controls::{bold_label, build_param_readout_box, build_segmented_tab_bar},
    fx_units::{
        ExpandedStandaloneHeaderSpec, StandaloneFxUiData, build_expanded_standalone_shell,
        create_standalone_fx_editor,
    },
    scopes::ScopeFrame,
    shell::{UiKitEvent, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{RotaryKnob, capture_parameter_drag, pointer_inside_control},
};
use nih_plug::prelude::{Editor, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::{
    cell::Cell,
    sync::{Arc, atomic::Ordering::Relaxed},
};

type DataModel = StandaloneFxUiData<HenshynParams>;
type Picker = fn(&Arc<HenshynParams>) -> &FloatParam;
type Font = Cell<Option<vg::FontId>>;
#[derive(Clone)]
struct Panel {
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
        let panel = Panel {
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
            move |cx| {
                use HenshynResParam::*;
                bold_label(cx, "RES", "mini-label")
                    .width(Auto)
                    .height(Pixels(PILL_H))
                    .top(Stretch(1.))
                    .bottom(Stretch(1.));
                let meters = header.meters.clone();
                build_segmented_tab_bar(
                    cx,
                    &[Tight, Standard, Chord],
                    DataModel::params.map(|p| p.resolution.value()),
                    |r| match r {
                        Tight => "1024",
                        Standard => "2048",
                        Chord => "4096",
                    },
                    move |cx, v| header.set(cx, &header.params.resolution, v),
                )
                .width(Pixels(132.))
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
                    .width(Pixels(334.))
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
                "SCULPT",
                [
                    ("FORMANT", |p| &p.formant, true),
                    ("DETAIL", |p| &p.detail, false),
                    ("SNAP", |p| &p.snap, false),
                    ("SUB KEEP", |p| &p.sub_keep, false),
                ],
            );
            Element::new(cx)
                .class("seg-tab-sep")
                .width(Pixels(1.))
                .height(Stretch(1.));
            bank(
                cx,
                "I/O & MIX",
                [
                    ("A GAIN", |p| &p.a_gain, true),
                    ("SC GAIN", |p| &p.sc_gain, true),
                    ("MIX", |p| &p.mix, false),
                    ("OUT", |p| &p.out_gain, true),
                ],
            );
        })
        .class("hardware-module")
        .toggle_class("module-disabled", disabled)
        .height(Pixels(98.))
        .child_space(Pixels(CARD_PAD))
        .col_between(Pixels(SPACE_LG));
    })
    .row_between(Pixels(SPACE_LG));
}
fn bank(cx: &mut Context, title: &'static str, items: [(&'static str, Picker, bool); 4]) {
    VStack::new(cx, |cx| {
        bold_label(cx, title, "mini-label").height(Pixels(14.));
        HStack::new(cx, |cx| {
            for (name, pick, bipolar) in items {
                VStack::new(cx, |cx| {
                    bold_label(cx, name, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    RotaryKnob::new(cx, DataModel::params, pick, bipolar)
                        .width(Pixels(KNOB_STD))
                        .height(Pixels(KNOB_STD))
                        .left(Stretch(1.))
                        .right(Stretch(1.));
                    build_param_readout_box(cx, DataModel::params, pick)
                        .height(Pixels(READOUT_H))
                        .width(Stretch(1.));
                })
                .width(Stretch(1.))
                .row_between(Pixels(SPACE_XS))
                .child_top(Stretch(1.));
            }
        })
        .col_between(Pixels(SPACE_SM));
    })
    .width(Stretch(1.));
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
                build_param_readout_box(cx, DataModel::params, pick)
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
fn routing(cx: &mut Context, panel: &Panel) {
    HStack::new(cx, |cx| {
        bold_label(cx, "SPECTRUM", "module-title")
            .width(Stretch(1.))
            .height(Stretch(1.))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.));
        Legend {
            bold_font: Font::default(),
        }
        .build(cx, |_| {})
        .width(Pixels(110.));
    })
    .height(Pixels(PILL_H));
    HenshynSpectrumScope {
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
                ("A", f.ix + 8. * d, f.bottom - 9. * d, &p.mod_seq),
                (
                    "B",
                    f.ix + f.iw - 8. * d,
                    f.iy + 9. * d,
                    &p.accent_secondary,
                ),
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
                ("B", 14., &p.accent_secondary),
                ("A", b.h / d - 19., &p.mod_seq),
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
struct Legend {
    bold_font: Font,
}
impl View for Legend {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        for (offset, label, color) in [
            (12., "A", &p.mod_seq),
            (47., "SC", &p.accent_secondary),
            (89., "OUT", &p.accent_primary),
        ] {
            text(
                canvas,
                &self.bold_font,
                b.x + offset * d,
                b.y + b.h / 2.,
                label,
                10. * d,
                color,
            );
        }
    }
}
struct HenshynSpectrumScope {
    panel: Panel,
    bold_font: Font,
}
impl View for HenshynSpectrumScope {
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
        let x = |hz: f32| f.ix + f.iw * (hz / 25.).ln() / 800_f32.ln();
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
                x(hz),
                bottom + 8. * d,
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
        for (values, color) in [
            (&meters.spec_a, &p.mod_seq),
            (&meters.spec_b, &p.accent_secondary),
            (&meters.spec_out, &p.accent_primary),
        ] {
            let mut path = vg::Path::new();
            for (i, v) in values.iter().enumerate() {
                let x = f.ix + f.iw * i as f32 / (values.len() - 1) as f32;
                let y = bottom - f32::from_bits(v.load(Relaxed)) * (bottom - f.iy);
                if i == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            let mut paint = vg::Paint::color(vg_color(color, 220));
            paint.set_line_width(1.5 * d);
            canvas.stroke_path(&path, &paint);
        }
        let hz = henshyn_sub_keep_hz(self.panel.params.sub_keep.value());
        if hz >= 40. {
            let mut y = f.iy;
            while y < bottom {
                line(
                    canvas,
                    x(hz),
                    y,
                    x(hz),
                    (y + 4. * d).min(bottom),
                    &p.text_bright,
                    200,
                    d,
                );
                y += 7. * d;
            }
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
        for (i, (label, peak, color)) in [
            ("IN A", &m.peak_a, &p.mod_seq),
            ("SC B", &m.peak_b, &p.accent_secondary),
            ("OUT", &m.peak_out, &p.accent_primary),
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
