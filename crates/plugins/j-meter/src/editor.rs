//! Fixed two-column dashboard. All plots consume the latest published frame.
use super::*;
use jishyn_ui::{
    controls::{bold_label, build_enum_dropdown, build_param_readout_box},
    fx_units::{
        ExpandedStandaloneHeaderSpec, StandaloneFxUiData, build_expanded_standalone_shell,
        create_standalone_fx_editor, expanded_standalone_default_state,
    },
    shell::{UiKitEvent, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{capture_parameter_drag, pointer_inside_control},
};
use nih_plug_vizia::vizia::{prelude::*, vg};
use std::{cell::Cell, sync::atomic::Ordering::Release};
type Ui = StandaloneFxUiData<JMeterParams>;
type Pick<T> = fn(&Arc<JMeterParams>) -> &T;
#[derive(Clone)]
struct Panel {
    p: Arc<JMeterParams>,
    gui: Arc<dyn GuiContext>,
    meter: Arc<MeterTelemetry>,
}
pub fn create(p: Arc<JMeterParams>, meter: Arc<MeterTelemetry>) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(
        expanded_standalone_default_state(METER_WINDOW_W, METER_WINDOW_H),
        move |cx, gui, pal, scale| {
            let panel = Panel {
                p: p.clone(),
                gui,
                meter: meter.clone(),
            };
            let body = panel.clone();
            build_expanded_standalone_shell(
                cx,
                ExpandedStandaloneHeaderSpec {
                    header_title: "J-METER",
                    width: METER_WINDOW_W,
                    height: METER_WINDOW_H,
                },
                p.clone(),
                pal,
                scale,
                true,
                |cx| {
                    panel.toggle(cx, "freeze", "FREEZE", 60., |p| &p.freeze);
                    panel.toggle(cx, "ext_overlay", "EXT", 42., |p| &p.ext_overlay);
                    panel.reset(cx, "reset");
                },
                move |cx| body.dashboard(cx),
            );
        },
    )
}
struct Scrub {
    panel: Panel,
    pick: Pick<FloatParam>,
    drag: Option<(f32, f32)>,
}
impl Scrub {
    fn end(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            ParamSetter::new(self.panel.gui.as_ref()).end_set_parameter((self.pick)(&self.panel.p));
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }
}
impl View for Scrub {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let param = (self.pick)(&self.panel.p);
            let setter = ParamSetter::new(self.panel.gui.as_ref());
            match e {
                WindowEvent::MouseDown(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.drag = Some((cx.mouse().cursory, param.unmodulated_normalized_value()));
                    setter.begin_set_parameter(param);
                    capture_parameter_drag(cx, Self::end);
                }
                WindowEvent::MouseMove(_, y) if self.drag.is_some() => {
                    let (last, v) = self.drag.unwrap();
                    setter.set_parameter_normalized(
                        param,
                        (v + (last - *y) / (180. * cx.scale_factor())).clamp(0., 1.),
                    );
                    cx.emit(UiKitEvent::ModValChanged);
                }
                WindowEvent::MouseUp(MouseButton::Left) => self.end(cx),
                _ => return,
            }
            meta.consume();
        })
    }
}
fn strip(cx: &mut Context, title: &'static str, content: impl FnOnce(&mut Context)) {
    HStack::new(cx, |cx| {
        if !title.is_empty() {
            bold_label(cx, title, "module-title")
                .width(Auto)
                .height(Pixels(CONTROL_H))
                .child_space(Stretch(1.));
        }
        content(cx);
    })
    .height(Pixels(CONTROL_H))
    .col_between(Pixels(SPACE_SM));
}
fn card(cx: &mut Context, h: Units, body: impl FnOnce(&mut Context)) {
    VStack::new(cx, body)
        .class("hardware-module")
        .height(h)
        .child_space(Pixels(SPACE_MD))
        .row_between(Pixels(SPACE_SM));
}
use Plot::*;
impl Panel {
    fn toggle(
        &self,
        cx: &mut Context,
        id: &'static str,
        label: &'static str,
        w: f32,
        pick: Pick<BoolParam>,
    ) {
        let panel = self.clone();
        Button::new(
            cx,
            move |cx| {
                let v = pick(&panel.p);
                let setter = ParamSetter::new(panel.gui.as_ref());
                setter.begin_set_parameter(v);
                setter.set_parameter(v, !v.value());
                setter.end_set_parameter(v);
                cx.emit(UiKitEvent::ModValChanged);
            },
            |cx| bold_label(cx, label, "fx-subtab-lbl").hoverable(false),
        )
        .name(id)
        .class("fx-mb-side-btn")
        .toggle_class("fx-subtab-active", Ui::params.map(move |p| pick(p).value()))
        .opacity(1.)
        .width(Pixels(w))
        .height(Pixels(CONTROL_H))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
    }
    fn reset(&self, cx: &mut Context, id: &'static str) {
        let meter = self.meter.clone();
        Button::new(
            cx,
            move |_| meter.reset(),
            |cx| bold_label(cx, "RESET", "fx-subtab-lbl").hoverable(false),
        )
        .name(id)
        .class("fx-mb-side-btn")
        .width(Pixels(54.))
        .height(Pixels(CONTROL_H))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
    }
    fn scrub(&self, cx: &mut Context, id: &'static str, pick: Pick<FloatParam>, w: f32) {
        Scrub {
            panel: self.clone(),
            pick,
            drag: None,
        }
        .build(cx, |cx| {
            build_param_readout_box(cx, Ui::params, pick)
                .hoverable(false)
                .height(Stretch(1.));
        })
        .name(id)
        .width(Pixels(w))
        .height(Pixels(CONTROL_H))
        .cursor(CursorIcon::NsResize);
    }
    fn plot(&self, cx: &mut Context, kind: Plot) {
        let w = match kind {
            LoudnessBarsCanvas => Pixels(METER_LOUDNESS_BARS_W),
            CorrelationValue => Pixels(50.),
            _ => Stretch(1.),
        };
        let h = if matches!(kind, CorrelationBar) {
            Pixels(METER_CORR_BAR_H)
        } else {
            Stretch(1.)
        };
        Display {
            panel: self.clone(),
            kind,
            bold_font: Cell::new(None),
            hover: None,
        }
        .build(cx, |_| {})
        .width(w)
        .height(h);
    }
    fn dashboard(&self, cx: &mut Context) {
        macro_rules! menu {
            ($cx:expr,$field:ident,$ty:ident,$w:expr) => {
                build_enum_dropdown(
                    $cx,
                    Ui::params,
                    self.p.clone(),
                    self.gui.clone(),
                    |p| &p.$field,
                    $ty::ITEMS,
                )
                .name(stringify!($field))
                .width(Pixels($w))
                .height(Pixels(CONTROL_H))
            };
        }
        HStack::new(cx, |cx| {
            VStack::new(cx, |cx| {
                card(cx, Pixels(METER_SPEC_CARD_H), |cx| {
                    strip(cx, "SPECTRUM", |cx| {
                        menu!(cx, spec_ch, SpecChannelParam, 80.);
                        menu!(cx, spec_fft, SpecFftSizeParam, 74.);
                        bold_label(cx, "AVG", "mini-label")
                            .width(Auto)
                            .child_space(Stretch(1.));
                        self.scrub(cx, "spec_avg_ms", |p| &p.spec_avg_ms, 74.);
                        menu!(cx, spec_smooth, SpecSmoothParam, 70.);
                        menu!(cx, spec_tilt, SpecTiltParam, 82.);
                        Element::new(cx).width(Stretch(1.));
                        self.toggle(cx, "spec_peak", "PK", 36., |p| &p.spec_peak);
                    });
                    self.plot(cx, SpectrumCanvas);
                });
                card(cx, Stretch(1.), |cx| {
                    strip(cx, "SCOPE", |cx| {
                        menu!(cx, scope_ch, ScopeChannelParam, 80.);
                        menu!(cx, scope_trig, ScopeTriggerParam, 74.);
                        self.toggle(cx, "scope_sync", "SYNC", 50., |p| &p.scope_sync);
                        let panel = self.clone();
                        Binding::new(
                            cx,
                            Ui::params.map(|p| p.scope_sync.value()),
                            move |cx, sync| {
                                if sync.get(cx) {
                                    build_enum_dropdown(
                                        cx,
                                        Ui::params,
                                        panel.p.clone(),
                                        panel.gui.clone(),
                                        |p| &p.scope_time_div,
                                        ScopeSyncDivParam::ITEMS,
                                    )
                                    .name("scope_time_div")
                                    .width(Pixels(82.))
                                    .height(Pixels(CONTROL_H));
                                } else {
                                    panel.scrub(cx, "scope_time_ms", |p| &p.scope_time_ms, 82.)
                                }
                            },
                        );
                        menu!(cx, scope_amp, ScopeAmpParam, 78.);
                        Element::new(cx).width(Stretch(1.));
                        self.toggle(cx, "scope_peak", "PK", 36., |p| &p.scope_peak);
                    });
                    self.plot(cx, ScopeCanvas);
                });
            })
            .width(Stretch(1.))
            .row_between(Pixels(SPACE_MD));
            VStack::new(cx, |cx| {
                card(cx, Pixels(METER_VECTORSCOPE_CARD_H), |cx| {
                    strip(cx, "STEREO", |cx| {
                        menu!(cx, vec_mode, VectorscopeModeParam, 108.);
                        Element::new(cx).width(Stretch(1.));
                        self.plot(cx, CorrelationValue);
                    });
                    self.plot(cx, VectorscopeCanvas);
                    self.plot(cx, CorrelationBar);
                });
                card(cx, Stretch(1.), |cx| {
                    strip(cx, "LOUDNESS", |cx| {
                        menu!(cx, loud_target, LoudnessTargetParam, 96.);
                        self.scrub(cx, "loud_custom", |p| &p.loud_custom, 79.);
                    });
                    strip(cx, "", |cx| {
                        self.toggle(cx, "loud_auto_rst", "AUTO RST", 78., |p| &p.loud_auto_rst);
                        Element::new(cx).width(Stretch(1.));
                        self.reset(cx, "loud_reset");
                    });
                    HStack::new(cx, |cx| {
                        self.plot(cx, LoudnessBarsCanvas);
                        VStack::new(cx, |cx| {
                            for row in 0..6 {
                                self.plot(cx, Readout(row));
                            }
                        })
                        .width(Stretch(1.));
                    })
                    .col_between(Pixels(SPACE_MD))
                    .height(Stretch(1.));
                });
            })
            .width(Pixels(METER_RIGHT_COL_W))
            .row_between(Pixels(SPACE_MD));
        })
        .col_between(Pixels(SPACE_MD))
        .width(Stretch(1.))
        .height(Stretch(1.));
    }
}

#[derive(Clone, Copy)]
enum Plot {
    SpectrumCanvas,
    ScopeCanvas,
    VectorscopeCanvas,
    CorrelationBar,
    CorrelationValue,
    LoudnessBarsCanvas,
    Readout(usize),
}
struct Display {
    panel: Panel,
    kind: Plot,
    bold_font: Cell<Option<vg::FontId>>,
    hover: Option<(f32, f32)>,
}
impl View for Display {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, _| match e {
            WindowEvent::MouseMove(x, y) => {
                self.hover = Some((*x, *y));
                cx.needs_redraw();
            }
            WindowEvent::MouseOut => {
                self.hover = None;
                cx.needs_redraw();
            }
            WindowEvent::MouseDoubleClick(MouseButton::Left)
                if matches!(self.kind, SpectrumCanvas | ScopeCanvas) =>
            {
                self.panel.meter.reset_peaks.store(true, Release)
            }
            WindowEvent::MouseDown(MouseButton::Left)
                if matches!(self.kind, LoudnessBarsCanvas) =>
            {
                self.panel.meter.reset_clips.store(true, Release)
            }
            _ => {}
        })
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let pal = theme::current_palette(cx);
        canvas.save();
        canvas.intersect_scissor(b.x, b.y, b.w, b.h);
        canvas.translate(b.x, b.y);
        canvas.scale(d, d);
        self.panel.meter.read(|s| {
            let mut g = Graph {
                canvas,
                w: b.w / d,
                h: b.h / d,
                font: &self.bold_font,
            };
            g.rect(0., 0., g.w, g.h, &pal.scope_bg, 255);
            self.paint(
                &mut g,
                &pal,
                s,
                self.hover.map(|(x, y)| ((x - b.x) / d, (y - b.y) / d)),
            );
        });
        canvas.restore();
    }
}
struct Graph<'a> {
    canvas: &'a mut Canvas,
    w: f32,
    h: f32,
    font: &'a Cell<Option<vg::FontId>>,
}
impl Graph<'_> {
    fn text(&mut self, x: f32, y: f32, s: &str, size: f32, color: &str) {
        if let Some(id) = ensure_canvas_bold_font(self.canvas, self.font) {
            let mut paint = vg::Paint::color(vg_color(color, 255));
            paint.set_font(&[id]);
            paint.set_font_size(size);
            paint.set_text_align(vg::Align::Center);
            paint.set_text_baseline(vg::Baseline::Middle);
            let _ = self.canvas.fill_text(x, y, s, &paint);
        }
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: &str, alpha: u8) {
        let mut path = vg::Path::new();
        path.rect(x, y, w, h);
        self.canvas
            .fill_path(&path, &vg::Paint::color(vg_color(color, alpha)));
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: &str) {
        let mut path = vg::Path::new();
        path.move_to(a.0, a.1);
        path.line_to(b.0, b.1);
        self.stroke(&path, color, 1., 255);
    }
    fn stroke(&mut self, path: &vg::Path, color: &str, width: f32, alpha: u8) {
        let mut paint = vg::Paint::color(vg_color(color, alpha));
        paint.set_line_width(width);
        self.canvas.stroke_path(path, &paint);
    }
}
impl Display {
    fn paint(
        &self,
        g: &mut Graph,
        p: &theme::ThemePalette,
        s: &MeterSnapshot,
        hover: Option<(f32, f32)>,
    ) {
        let (w, h) = (g.w, g.h);
        let a = &p.accent_primary;
        let b = &p.accent_secondary;
        let ext = &p.mod_midi;
        let grid = &p.scope_grid;
        let muted = &p.text_muted;
        let params = &self.panel.p;
        let overlay = params.ext_overlay.value();
        let amp = [2., 1., 0.5, 0.25][params.scope_amp.value() as usize];
        let split = params.scope_ch.value() != ScopeChannelParam::Stereo;
        match self.kind {
            SpectrumCanvas => {
                let y = |v: f32| (6. - v) * h / 96.;
                for db in (0..=84).step_by(12) {
                    let yy = y(-(db as f32));
                    g.line((0., yy), (w, yy), grid);
                    g.text(15., yy - 6., &format!("{}", -db), 9., muted);
                }
                for f in [30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000] {
                    let x = w * (f as f32 / 20.).log10() / 3.;
                    g.line((x, 0.), (x, h), grid);
                    let label = if f >= 1000 {
                        format!("{}k", f / 1000)
                    } else {
                        f.to_string()
                    };
                    g.text(x.min(w - 12.), h - 9., &label, 10., muted);
                }
                for (c, color) in [a, b, ext].into_iter().enumerate() {
                    if c == 1 && params.spec_ch.value() == SpecChannelParam::Stereo
                        || c == 2 && !overlay
                    {
                        continue;
                    }
                    for peak in [false, true] {
                        if peak && (c == 2 || !params.spec_peak.value()) {
                            continue;
                        }
                        let v = if peak { &s.peaks[c] } else { &s.spectrum[c] };
                        let point = |i: usize| (w * i as f32 / 319., y(v[i]).clamp(0., h));
                        let mut stroke = vg::Path::new();
                        let (mut px, mut py) = point(0);
                        stroke.move_to(px, py);
                        let mut area = (!peak && c != 2).then(|| {
                            let mut p = vg::Path::new();
                            p.move_to(0., h);
                            p.line_to(px, py);
                            p
                        });
                        // Join adjacent midpoints through the bin center without overshoot.
                        for i in 1..v.len() {
                            let next = point(i);
                            let (mx, my) = ((px + next.0) * 0.5, (py + next.1) * 0.5);
                            stroke.quad_to(px, py, mx, my);
                            if let Some(p) = &mut area {
                                p.quad_to(px, py, mx, my);
                            }
                            (px, py) = next;
                        }
                        stroke.line_to(px, py);
                        if let Some(mut p) = area {
                            p.line_to(px, py);
                            p.line_to(w, h);
                            p.close();
                            g.canvas
                                .fill_path(&p, &vg::Paint::color(vg_color(color, 36)));
                        }
                        g.canvas.save();
                        g.canvas.intersect_scissor(0., 0., w, (h - 1.).max(0.));
                        g.stroke(
                            &stroke,
                            color,
                            if peak { 1. } else { 1.4 },
                            if peak { 130 } else { 250 },
                        );
                        g.canvas.restore();
                    }
                }
            }
            ScopeCanvas => {
                for i in 1..10 {
                    let x = w * i as f32 / 10.;
                    g.line((x, 0.), (x, h), grid)
                }
                for i in 1..4 {
                    let y = h * i as f32 / 4.;
                    g.line((0., y), (w, y), grid)
                }
                let n = s.samples.min(640);
                let half = if split { h / 4. } else { h / 2. };
                for (c, color) in [a, b, ext, &p.mod_macro].into_iter().enumerate() {
                    if c >= 2 && !overlay {
                        break;
                    }
                    let center = if split {
                        half * (1. + 2. * (c % 2) as f32)
                    } else {
                        half
                    };
                    for hold in [false, true] {
                        if hold && (c >= 2 || !params.scope_peak.value()) {
                            continue;
                        }
                        let env = if hold { &s.hold[c] } else { &s.wave[c] };
                        let mut path = vg::Path::new();
                        let point = |i: usize, j: usize| {
                            (
                                w * i as f32 / (n - 1) as f32,
                                center - half * (env[i][j] / amp).clamp(-1., 1.),
                            )
                        };
                        path.move_to(0., point(0, 1).1);
                        for i in 1..n {
                            let (x, y) = point(i, 1);
                            path.line_to(x, y);
                        }
                        if s.samples > 640 || hold {
                            for i in (0..n).rev() {
                                let (x, y) = point(i, 0);
                                path.line_to(x, y);
                            }
                            if !hold {
                                g.canvas
                                    .fill_path(&path, &vg::Paint::color(vg_color(color, 76)));
                            }
                        }
                        g.stroke(
                            &path,
                            color,
                            if s.samples > 640 { 1. } else { 1.25 },
                            if hold { 110 } else { 235 },
                        );
                    }
                }
            }
            VectorscopeCanvas => {
                let (x, y, r) = (w / 2., h / 2., h.min(w) * 0.46);
                for (dx, dy, label) in [
                    (0., -1., "M"),
                    (1., 0., "S"),
                    (-0.707, -0.707, "L"),
                    (0.707, -0.707, "R"),
                ] {
                    g.line((x - dx * r, y - dy * r), (x + dx * r, y + dy * r), grid);
                    g.text(x + dx * r, y + dy * r, label, 10., muted);
                }
                for (c, color) in [a, ext].into_iter().enumerate() {
                    if c == 1 && !overlay {
                        break;
                    }
                    for (j, chunk) in s.points[c].chunks(32).enumerate() {
                        let mut path = vg::Path::new();
                        for &[l, rgt] in chunk {
                            let (mut side, mut mid) = ((rgt - l) * 0.5, (l + rgt) * 0.5);
                            if params.vec_mode.value() == VectorscopeModeParam::Polar {
                                let mag = side.hypot(mid);
                                let angle = side.atan2(mid) * 2.;
                                side = mag * angle.sin();
                                mid = mag * angle.cos();
                            }
                            let (xx, yy) = (x + side * r, y - mid * r);
                            path.rect(xx, yy, 1.5, 1.5);
                        }
                        g.canvas.fill_path(
                            &path,
                            &vg::Paint::color(vg_color(color, 30 + j as u8 * 15)),
                        );
                    }
                }
            }
            CorrelationBar => {
                let v = s.correlation;
                g.rect(
                    w / 2. + v.min(0.) * w / 2.,
                    3.,
                    v.abs() * w / 2.,
                    h - 6.,
                    if v < 0. { ext } else { a },
                    220,
                );
                for (x, label) in [(10., "-1"), (w / 2., "0"), (w - 10., "+1")] {
                    g.text(x, h / 2., label, 9., &p.text_primary);
                }
            }
            CorrelationValue => g.text(w / 2., h / 2., &format!("{:+.2}", s.correlation), 12., a),
            LoudnessBarsCanvas => {
                let l = s.levels;
                let target = [-14., -16., -23., -9., params.loud_custom.value()]
                    [params.loud_target.value() as usize];
                let y = |db: f32| 18. + (h - 34.) * (-db / 48.).clamp(0., 1.);
                for i in (0..=48).step_by(6) {
                    let yy = y(-i as f32);
                    g.line((20., yy), (w, yy), grid);
                    g.text(10., yy, &(-i).to_string(), 9., muted);
                }
                for (i, db) in [l.momentary, l.short, l.peak[0], l.peak[1]]
                    .into_iter()
                    .enumerate()
                {
                    let x = 22. + i as f32 * 13.;
                    let color = if i < 2 { a } else { b };
                    g.rect(x, y(db), 10., y(-48.) - y(db), color, 220);
                    g.text(x + 5., h - 8., ["M", "S", "L", "R"][i], 9., muted);
                    if i >= 2 {
                        for j in 1..=2 {
                            g.rect(
                                x,
                                15. - 7. * j as f32,
                                10.,
                                5.,
                                if l.clips[i - 2] >= j {
                                    if j == 2 { ext } else { a }
                                } else {
                                    grid
                                },
                                255,
                            );
                        }
                    }
                }
                g.line((19., y(target)), (47., y(target)), &p.text_primary);
            }
            Readout(i) => {
                let l = s.levels;
                let (label, v, unit) = [
                    ("MOMENTARY", l.momentary, "LUFS"),
                    ("SHORT-TERM", l.short, "LUFS"),
                    ("INTEGRATED", l.integrated, "LUFS"),
                    ("LRA", l.lra, "LU"),
                    ("TRUE PEAK", l.max[0].max(l.max[1]), "dBTP"),
                    ("PLR", l.plr().unwrap_or(f32::NAN), "LU"),
                ][i];
                g.line((0., 0.), (w, 0.), &p.border_mid);
                g.text(40., h / 2., label, 10., muted);
                let value = if v.is_finite() {
                    format!("{v:.1}")
                } else {
                    "—".into()
                };
                g.text(
                    w - 59.,
                    h / 2.,
                    &value,
                    16.,
                    if i == 2 { a } else { &p.text_primary },
                );
                g.text(w - 19., h / 2., unit, 10., muted);
            }
        }
        if let Some((x, y)) = hover.filter(|_| matches!(self.kind, SpectrumCanvas | ScopeCanvas)) {
            let text = if matches!(self.kind, SpectrumCanvas) {
                let f = 20. * 1000f32.powf(x / w);
                let note = 69. + 12. * (f / 440.).log2();
                let k = note.round() as i32;
                let name = [
                    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
                ][k.rem_euclid(12) as usize];
                format!(
                    "{f:.1} Hz   {name}{} {:+.0}c   {:.1} dB",
                    k / 12 - 1,
                    (note - k as f32) * 100.,
                    6. - 96. * y / h
                )
            } else {
                let v = amp * (1. - 2. * if split { (y * 2. / h).fract() } else { y / h });
                format!(
                    "{:.2} ms   {v:+.3}   {:.1} dBFS",
                    x * s.span_ms / w,
                    20. * v.abs().max(1e-8).log10()
                )
            };
            g.line((x, 0.), (x, h), muted);
            g.line((0., y), (w, y), muted);
            let tx = x.clamp(110., w - 110.);
            let ty = if y < 32. { y + 16. } else { y - 16. };
            g.rect(tx - 108., ty - 10., 216., 20., &p.surface_dark, 245);
            g.text(tx, ty, &text, 11., &p.text_primary);
        }
    }
}
