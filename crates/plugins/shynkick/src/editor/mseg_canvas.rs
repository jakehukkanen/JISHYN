use super::*;
use std::{
    cell::Cell,
    sync::atomic::{AtomicU32, AtomicUsize},
};
const POINTS: usize = 2048;
#[derive(Default)]
pub(crate) struct Wave {
    samples: Vec<AtomicU32>,
    end: AtomicUsize,
    step_ms: AtomicU32,
    stereo_peak: AtomicU32,
}
impl Wave {
    pub(crate) fn new() -> Self {
        Self {
            samples: (0..POINTS).map(|_| AtomicU32::new(0)).collect(),
            ..Default::default()
        }
    }
    pub(crate) fn reset(&self, len: f32, frames: usize) {
        self.step_ms.store(
            (len / frames.clamp(1, POINTS) as f32).to_bits(),
            Ordering::Relaxed,
        );
        self.stereo_peak.store(0, Ordering::Relaxed);
        self.end.store(0, Ordering::Release);
    }
    pub(super) fn peak(&self) -> f32 {
        f32::from_bits(self.stereo_peak.load(Ordering::Relaxed))
    }
    pub(crate) fn push(&self, i: usize, total: usize, [l, r]: [f32; 2]) {
        let peak = l.abs().max(r.abs());
        if peak > self.peak() {
            self.stereo_peak.store(peak.to_bits(), Ordering::Relaxed);
        }
        let value = (l + r) * 0.5;
        let j = i * POINTS.min(total) / total;
        let sample = &self.samples[j];
        if j >= self.end.load(Ordering::Relaxed)
            || value.abs() > f32::from_bits(sample.load(Ordering::Relaxed)).abs()
        {
            sample.store(value.to_bits(), Ordering::Relaxed);
            self.end.store(j + 1, Ordering::Release);
        }
    }
    pub(super) fn points(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        let n = self.end.load(Ordering::Acquire);
        let step = f32::from_bits(self.step_ms.load(Ordering::Relaxed));
        self.samples[..n]
            .iter()
            .enumerate()
            .map(move |(i, s)| (i as f32 * step, f32::from_bits(s.load(Ordering::Relaxed))))
    }
    fn target(&self) -> f32 {
        self.points()
            .take_while(|(t, _)| *t <= 25.)
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .filter(|p| p.1.abs() > 1e-5)
            .map_or(0., |p| p.0)
    }
}
pub fn curve(set: &mut LayerMsegSet, k: usize) -> &mut DrumMsegCurve {
    match k {
        0 => &mut set.pitch,
        1 => &mut set.amp,
        _ => &mut set.cutoff,
    }
}
fn rate(p: &ShynkickParams) -> f32 {
    f32::from_bits(p.rate.load(Ordering::Relaxed)) * (1 << p.os.value().to_index()) as f32
}
fn scrub(c: &DrumMsegCurve, raw: f32, sr: f32, target: f32) -> Option<f32> {
    ((first_zero_crossing_ms(c, raw, sr) - target).abs() <= 1.5)
        .then(|| phase_for_zero_crossing_ms(c, target, sr))
}
struct Phase {
    layer: usize,
    start: Option<(f32, f32)>,
}
impl View for Phase {
    fn event(&mut self, cx: &mut EventContext, e: &mut Event) {
        e.map(|w: &WindowEvent, meta| {
            let p = Ui::params.get(cx);
            let gui = Ui::gui.get(cx);
            let setter = ParamSetter::new(gui.as_ref());
            let param = &p.layers()[self.layer].phase;
            use nih_plug_vizia::widgets::util::ModifiersExt;
            let cursor = -cx.mouse().cursory;
            match w {
                WindowEvent::MouseDown(MouseButton::Left) => {
                    self.start = Some((cursor, param.value()));
                    setter.begin_set_parameter(param);
                    cx.capture();
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                    if self.start.take().is_none() {
                        setter.begin_set_parameter(param);
                    }
                    setter.set_parameter_normalized(param, param.default_normalized_value());
                    setter.end_set_parameter(param);
                    cx.release();
                    cx.emit(Action::Snapped(false));
                }
                WindowEvent::MouseMove(..) if self.start.is_some() => {
                    let (x, v) = self.start.unwrap();
                    let speed = if cx.modifiers().shift() { 0.24 } else { 2. };
                    let raw = (v + (cursor - x) * speed / cx.scale_factor()).clamp(0., 360.);
                    self.start = Some((cursor, raw));
                    let snapped = if self.layer == 0 && p.sub_snap.value() {
                        scrub(
                            &p.mseg_bank.reader.snapshot().layers[0].pitch,
                            raw,
                            rate(&p),
                            Ui::wave.get(cx).target(),
                        )
                    } else {
                        None
                    };
                    setter.set_parameter(param, snapped.unwrap_or(raw));
                    cx.emit(Action::Snapped(snapped.is_some()));
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.start.take().is_some() => {
                    setter.end_set_parameter(param);
                    cx.release();
                    cx.emit(Action::Snapped(false));
                }
                _ => return,
            }
            meta.consume();
        });
    }
}
pub fn phase(cx: &mut Context, i: usize) {
    Phase {
        layer: i,
        start: None,
    }
    .build(cx, |cx| {
        bold_label(
            cx,
            Ui::snapped.map(|s| if *s { "PHASE  [SNAP Ø]" } else { "PHASE" }),
            "knob-title",
        )
        .height(Pixels(KNOB_TITLE_H))
        .hoverable(false);
        build_param_readout_box(cx, Ui::params, move |p| &p.layers()[i].phase)
            .width(Pixels(SHYNKICK_VALUE_W))
            .height(Pixels(CONTROL_H))
            .hoverable(false);
    })
    .layout_type(LayoutType::Column)
    .width(Pixels(SHYNKICK_VALUE_W))
    .height(Auto)
    .row_between(Pixels(SPACE_XS))
    .child_space(Stretch(1.))
    .cursor(CursorIcon::NsResize);
}
pub fn controls(cx: &mut Context) {
    HStack::new(cx, |cx| {
        build_segmented_tab_bar(
            cx,
            &[0, 1, 2],
            Ui::curve,
            |k| ["PITCH", "AMP", "CUTOFF"][k],
            |cx, k| cx.emit(Action::Curve(k)),
        )
        .width(Pixels(156.))
        .height(Pixels(CONTROL_H));
        Element::new(cx);
        Binding::new(cx, Ui::focus, |cx, l| {
            let i = l.get(cx);
            if i > 0 {
                Binding::new(cx, Ui::curve, move |cx, l| {
                    if l.get(cx) == 0 {
                        LedToggleSwitch::new(
                            cx,
                            Ui::params,
                            move |p| &p.layers()[i].pitch_link,
                            "LINK L1",
                            "LINK L1",
                        )
                        .height(Pixels(CONTROL_H))
                        .width(Pixels(CONTROL_H * 3.4));
                    }
                });
            }
        });
        mini(cx, "SNAP");
        build_segmented_tab_bar(
            cx,
            &[0, 1, 2],
            Ui::snap,
            |k| ["OFF", "NOTE", "GRID"][k],
            |cx, k| cx.emit(Action::Snap(k)),
        )
        .width(Pixels(144.))
        .height(Pixels(CONTROL_H));
        Element::new(cx);
        mini(cx, "LEN");
        readout(cx, |p| &p.len_ms, 64.);

        Element::new(cx);
        button(cx, "ZOOM", 54., |cx| cx.emit(Action::Zoom)).checked(Ui::zoom);
        button(cx, "COPY", 50., |cx| cx.emit(Action::Copy));
        button(cx, "PASTE", 52., |cx| cx.emit(Action::Paste));
        button(cx, "SNAP Ø", 68., |cx| {
            let p = Ui::params.get(cx);
            set(Ui::gui.get(cx).as_ref(), &p.sub_snap, !p.sub_snap.value())
        })
        .checked(Ui::params.map(|p| p.sub_snap.value()));
    })
    .height(Pixels(CONTROL_H))
    .col_between(Pixels(SPACE_SM));
}
fn norm(k: usize, v: f32) -> f32 {
    if k == 1 {
        v.clamp(0., 1.)
    } else {
        (v.clamp(20., 20000.) / 20.).log10() / 3.
    }
}
fn value(k: usize, y: f32) -> f32 {
    if k == 1 { y } else { 20. * 10f32.powf(3. * y) }
}
fn tooltip(k: usize, t: f32, v: f32) -> String {
    let value = if k == 1 {
        if v <= 0. {
            "0% (-inf dB)".into()
        } else {
            format!("{:.0}% ({:.1} dB)", 100. * v, 20. * v.log10())
        }
    } else {
        let midi = 69. + 12. * (v.max(1.) / 440.).log2();
        let note = midi.round() as usize;
        let cents = ((midi - midi.round()) * 100.).round() as i32;
        let pitch = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ][note % 12];
        format!(
            "{}   {pitch}{} {}{cents}¢",
            frequency(v),
            note as i32 / 12 - 1,
            if cents > 0 { "+" } else { "" }
        )
    };
    format!("{t:.1} ms   {value}")
}
fn tension(base: f32, delta: f32, height: f32) -> f32 {
    (base + delta * 2. / height).clamp(-1., 1.)
}
#[test]
fn tooltip_units() {
    assert_eq!(tooltip(0, 0., 110.), "0.0 ms   110 Hz   A2 0¢");
    assert!(tooltip(2, 12.4, 1574.).starts_with("12.4 ms   1.57 kHz"));
    assert!(tooltip(2, 0., 14564.).contains("14.6 kHz"));
    assert!(tooltip(1, 0., 0.85).contains("85% (-1.4 dB)"));
    assert!(tooltip(1, 0., 0.).contains("0% (-inf dB)"));
}
#[test]
fn tension_drag_limits() {
    assert_eq!(tension(0., 25., 100.), 0.5);
    assert_eq!(tension(0.5, 50., 100.), 1.);
    assert_eq!(tension(0., -100., 100.), -1.);
}
struct Plot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    len: f32,
    k: usize,
}
impl Plot {
    fn new(b: BoundingBox, d: f32, ui: &Ui) -> Self {
        Self {
            x: b.x + 38. * d,
            y: b.y + 12. * d,
            w: (b.w - 50. * d).max(1.),
            h: (b.h - 24. * d).max(1.),
            len: ui.params.len_ms.value() / if ui.zoom { 4. } else { 1. },
            k: ui.curve,
        }
    }
    fn x(&self, t: f32) -> f32 {
        self.x + t / self.len * self.w
    }
    fn y(&self, v: f32) -> f32 {
        self.y + (1. - norm(self.k, v)) * self.h
    }
    fn point(&self, x: f32, y: f32, snap: usize) -> (f32, f32) {
        let mut t = ((x - self.x) / self.w).clamp(0., 1.);
        if snap == 2 {
            t = (t * 16.).round() / 16.;
        }
        let mut v = value(self.k, (1. - (y - self.y) / self.h).clamp(0., 1.));
        if snap == 1 && self.k != 1 {
            v = (440. * 2f32.powf(((v / 440.).log2() * 12.).round() / 12.)).clamp(20., 20000.);
        }
        (t * self.len, v)
    }
    fn eval(&self, c: &DrumMsegCurve, t: f32) -> f32 {
        match self.k {
            0 => evaluate_pitch_hz(c, t),
            1 => evaluate_amp(c, t),
            _ => evaluate_cutoff_hz(c, t),
        }
    }
}
struct FrameSyncView {
    bold_font: Cell<Option<vg::FontId>>,
    hover_node: Option<usize>,
    drag: Option<(usize, bool, f32, f32, MouseButton)>,
}
pub fn build(cx: &mut Context) {
    FrameSyncView {
        bold_font: Cell::new(None),
        drag: None,
        hover_node: None,
    }
    .build(cx, |_| {})
    .on_drop(ref_bar::drop_file)
    .height(Stretch(1.));
}
impl View for FrameSyncView {
    fn event(&mut self, cx: &mut EventContext, e: &mut Event) {
        e.map(|w: &WindowEvent, meta| {
            let ui = cx.data::<Ui>().unwrap();
            let d = cx.scale_factor();
            let g = Plot::new(cx.bounds(), d, ui);
            let x = cx.mouse().cursorx;
            let y = cx.mouse().cursory;
            let i = ui.focus;
            let k = g.k;
            let bank = &ui.params.mseg_bank;
            let c = *curve(&mut bank.reader.snapshot().layers[i], k);
            let mut nodes = c.nodes().to_vec();
            let hit = nodes
                .iter()
                .position(|n| (g.x(n.time_ms) - x).hypot(g.y(n.value) - y) < 9. * d);
            let (t, v) = g.point(x, y, ui.snap);
            match w {
                WindowEvent::MouseOut => {
                    self.hover_node = None;
                    cx.needs_redraw();
                    return;
                }
                WindowEvent::MouseDown(MouseButton::Right) if self.drag.is_none() => {
                    if let Some(j) = nodes
                        .windows(2)
                        .position(|pair| g.x(pair[0].time_ms) <= x && x < g.x(pair[1].time_ms))
                    {
                        self.drag = Some((j, true, y, nodes[j].tension, MouseButton::Right));
                        self.hover_node = None;
                        cx.capture();
                        meta.consume();
                        cx.needs_redraw();
                    }
                    return;
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                    self.drag = None;
                    cx.release();
                    if let Some(j) = hit {
                        if nodes.len() == 1 {
                            return;
                        }
                        nodes.remove(j);
                        self.hover_node = None;
                    } else {
                        if nodes.len() >= MAX_SHYNKICK_MSEG_NODES {
                            return;
                        }
                        let j = nodes.partition_point(|n| n.time_ms <= t);
                        nodes.insert(
                            j,
                            DrumMsegNode {
                                time_ms: t,
                                value: v,
                                tension: 0.,
                            },
                        );
                        self.hover_node = Some(j);
                    }
                }
                WindowEvent::MouseDown(MouseButton::Left) if self.drag.is_none() => {
                    let mid = nodes.windows(2).position(|pair| {
                        let time = (pair[0].time_ms + pair[1].time_ms) * 0.5;
                        (g.x(time) - x).hypot(g.y(g.eval(&c, time)) - y) < 10. * d
                    });
                    if let Some(j) = hit.or(mid) {
                        self.drag =
                            Some((j, hit.is_none(), y, nodes[j].tension, MouseButton::Left));
                        cx.capture();
                        cx.needs_redraw();
                        meta.consume();
                    }
                    return;
                }
                WindowEvent::MouseMove(..) => {
                    let Some((j, adjust, start, base, _)) = self.drag else {
                        self.hover_node = hit;
                        cx.needs_redraw();
                        return;
                    };
                    if j >= nodes.len() {
                        return;
                    }
                    if adjust {
                        nodes[j].tension = tension(base, start - y, g.h);
                    } else {
                        if !cx.modifiers().contains(Modifiers::SHIFT) {
                            let lo = if j == 0 { 0. } else { nodes[j - 1].time_ms };
                            let hi = nodes.get(j + 1).map_or(4000., |n| n.time_ms);
                            nodes[j].time_ms = t.clamp(lo, hi);
                        }
                        if !cx.modifiers().contains(Modifiers::ALT) {
                            nodes[j].value = v;
                        }
                    }
                }
                WindowEvent::MouseUp(button) if self.drag.is_some_and(|d| d.4 == *button) => {
                    self.hover_node = hit;
                    cx.needs_redraw();
                    meta.consume();
                    self.drag = None;
                    cx.release();
                    return;
                }
                _ => return,
            };
            Ui::params
                .get(cx)
                .mseg_bank
                .edit(|b| *curve(&mut b.layers[i], k) = DrumMsegCurve::new(&nodes, 4000.));
            cx.needs_redraw();
            meta.consume();
        });
    }
    fn draw(&self, cx: &mut DrawContext, c: &mut Canvas) {
        let ui = cx.data::<Ui>().unwrap();
        let p = &ui.params;
        let pal = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        let g = Plot::new(b, d, ui);
        let Some(font) = jishyn_ui::shell::ensure_canvas_bold_font(c, &self.bold_font) else {
            return;
        };
        let text = |c: &mut Canvas, x, y, s: String| {
            let mut paint = vg::Paint::color(theme::vg_color(&pal.text_muted, 255));
            paint.set_font(&[font]);
            paint.set_font_size(10. * d);
            let _ = c.fill_text(x, y, s, &paint);
        };
        let stroke = |c: &mut Canvas, path: &vg::Path, color: &str, a, w: f32| {
            let mut paint = vg::Paint::color(theme::vg_color(color, a));
            paint.set_line_width(w * d);
            c.stroke_path(path, &paint);
        };
        let mut bg = vg::Path::new();
        bg.rect(b.x, b.y, b.w, b.h);
        c.fill_path(&bg, &vg::Paint::color(theme::vg_color(&pal.scope_bg, 255)));
        let mut border = vg::Path::new();
        border.rect(b.x + d * 0.5, b.y + d * 0.5, b.w - d, b.h - d);
        stroke(c, &border, &pal.border_mid, 255, 1.);
        let mut grid = vg::Path::new();
        for i in 0..=16 {
            let t = g.len * i as f32 / 16.;
            let x = g.x(t);
            grid.move_to(x, g.y);
            grid.line_to(x, g.y + g.h);
        }
        for (i, hz) in [20., 60., 250., 1000., 5000., 20000.]
            .into_iter()
            .enumerate()
        {
            let v = if g.k == 1 { i as f32 / 5. } else { hz };
            let tick = if g.k == 1 {
                format!("{v:.1}")
            } else if hz >= 1000. {
                format!("{}k", hz / 1000.)
            } else {
                hz.to_string()
            };
            let y = g.y(v);
            grid.move_to(g.x, y);
            grid.line_to(g.x + g.w, y);
            text(c, b.x + 4. * d, y + 3. * d, tick);
        }
        stroke(c, &grid, &pal.scope_grid, 200, 1.);
        #[cfg(target_os = "linux")]
        {
            let top = b.y - (CONTROL_H + SPACE_SM + SPACE_LG) * d;
            *ui.reference.drop_bounds.lock().unwrap() =
                [b.x as i32, top as i32, b.w as i32, (b.y + b.h - top) as i32];
        }
        let mode = ui.reference.mode.load(Ordering::Relaxed);
        let reference = ui.reference.loaded();
        let split = mode == 1 && reference.is_some();
        let amplitude = if split { 0.225 } else { 0.45 };
        if let Some(r) = reference.filter(|_| mode != 2) {
            let offset = ui.reference.offset();
            let gain = ui.reference.gain();
            let mut path = vg::Path::new();
            let mut started = false;
            let step = r.sample.samples_l.len() as f32 * 1000.
                / (r.sample.sample_rate * r.waveform_bins.len() as f32);
            for (i, &v) in r.waveform_bins.iter().enumerate() {
                let t = i as f32 * step + offset;
                if !(0. ..=g.len).contains(&t) {
                    continue;
                }
                let center = if split { 0.25 } else { 0.5 };
                let y = g.y + g.h * (center - amplitude * (v * gain).clamp(-1., 1.));
                if started {
                    path.line_to(g.x(t), y);
                } else {
                    path.move_to(g.x(t), y);
                    started = true;
                }
            }
            stroke(c, &path, &pal.accent_gold, 150, 1.);
            if g.k == 0 && ui.reference.trace.load(Ordering::Relaxed) {
                let mut dots = vg::Path::new();
                for &(t, hz) in &r.pitch_trace {
                    if (0. ..=g.len).contains(&(t + offset)) {
                        dots.circle(g.x(t + offset), g.y(hz), 1.4 * d);
                    }
                }
                c.fill_path(
                    &dots,
                    &vg::Paint::color(theme::vg_color(&pal.accent_gold, 165)),
                );
            }
        }
        let mut wave = vg::Path::new();
        let center = if split { 0.75 } else { 0.5 };
        wave.move_to(g.x, g.y + g.h * center);
        for (t, v) in ui.wave.points().take_while(|(t, _)| *t <= g.len) {
            wave.line_to(g.x(t), g.y + g.h * (center - amplitude * v.clamp(-1., 1.)));
        }
        stroke(c, &wave, &pal.accent_secondary, 130, 1.);
        let mut bank = p.mseg_bank.reader.snapshot();
        if p.l0.kind.value() == LayerKindParam::Osc {
            let t = first_zero_crossing_ms(&bank.layers[0].pitch, p.l0.phase.value(), rate(p));
            if t <= g.len {
                let mut mark = vg::Path::new();
                mark.move_to(g.x(t), g.y);
                mark.line_to(g.x(t), g.y + g.h);
                stroke(c, &mark, &pal.accent_gold, 255, 2.);
                text(c, g.x + 4. * d, g.y + 15. * d, format!("Ø {t:.2} ms"));
            }
        }
        for i in (0..6)
            .filter(|i| *i != ui.focus && p.layers()[*i].kind.value() != LayerKindParam::Off)
            .chain([ui.focus])
        {
            let active = i == ui.focus;
            let line = curve(&mut bank.layers[i], g.k);
            let mut path = vg::Path::new();
            path.move_to(g.x, g.y(g.eval(line, 0.)));
            for j in 1..=720 {
                let t = g.len * j as f32 / 720.;
                path.line_to(g.x(t), g.y(g.eval(line, t)));
            }
            if active {
                let mut fill = vg::Path::new();
                fill.move_to(g.x, g.y + g.h);
                fill.line_to(g.x, g.y(g.eval(line, 0.)));
                for j in 1..=180 {
                    let t = g.len * j as f32 / 180.;
                    fill.line_to(g.x(t), g.y(g.eval(line, t)));
                }
                fill.line_to(g.x + g.w, g.y + g.h);
                fill.close();
                c.fill_path(
                    &fill,
                    &vg::Paint::linear_gradient(
                        g.x,
                        g.y,
                        g.x,
                        g.y + g.h,
                        theme::vg_color(&pal.accent_primary, 72),
                        theme::vg_color(&pal.accent_primary, 6),
                    ),
                );
            }
            stroke(
                c,
                &path,
                if active {
                    &pal.accent_primary
                } else {
                    &pal.text_muted
                },
                if active { 255 } else { 90 },
                if active { 2. } else { 1. },
            );
            if !active {
                continue;
            }
            for (j, n) in line.nodes().iter().enumerate() {
                if n.time_ms > g.len {
                    break;
                }
                let (x, y) = (g.x(n.time_ms), g.y(n.value));
                let mut dot = vg::Path::new();
                dot.circle(x, y, 4.5 * d);
                if let Some(next) = line.nodes().get(j + 1) {
                    let t = (n.time_ms + next.time_ms) * 0.5;
                    if t <= g.len {
                        dot.circle(g.x(t), g.y(g.eval(line, t)), 3. * d);
                    }
                }
                c.fill_path(
                    &dot,
                    &vg::Paint::color(theme::vg_color(&pal.text_bright, 255)),
                );
            }
            let selected = match self.drag {
                Some((j, false, ..)) => Some(j),
                Some(_) => None,
                None => self.hover_node,
            };
            if let Some(n) = selected
                .and_then(|j| line.nodes().get(j))
                .filter(|n| n.time_ms <= g.len)
            {
                let dragging = self.drag.is_some();
                let (x, y) = (g.x(n.time_ms), g.y(n.value));
                if dragging {
                    let mut guides = vg::Path::new();
                    guides.move_to(g.x, y);
                    guides.line_to(x, y);
                    guides.line_to(x, g.y + g.h);
                    stroke(c, &guides, &pal.accent_primary, 110, 1.);
                }
                let mut halo = vg::Path::new();
                halo.circle(x, y, if dragging { 12. * d } else { 9.5 * d });
                c.fill_path(
                    &halo,
                    &vg::Paint::color(theme::vg_color(&pal.accent_primary, 55)),
                );
                stroke(
                    c,
                    &halo,
                    &pal.accent_primary,
                    if dragging { 255 } else { 180 },
                    1.,
                );
                if dragging {
                    let mut core = vg::Path::new();
                    core.circle(x, y, 6. * d);
                    c.fill_path(
                        &core,
                        &vg::Paint::color(theme::vg_color(&pal.accent_primary, 255)),
                    );
                    let mut center = vg::Path::new();
                    center.circle(x, y, 2.7 * d);
                    c.fill_path(
                        &center,
                        &vg::Paint::color(theme::vg_color(&pal.text_bright, 255)),
                    );
                }
                let caption = tooltip(g.k, n.time_ms, n.value);
                let mut paint = vg::Paint::color(theme::vg_color(&pal.text_bright, 255));
                paint.set_font(&[font]);
                paint.set_font_size(11. * d);
                paint.set_text_baseline(vg::Baseline::Middle);
                let w = c
                    .measure_text(0., 0., &caption, &paint)
                    .map_or(210. * d, |m| m.width() + 16. * d);
                let h = 24. * d;
                let left = (x - w / 2.).clamp(b.x + d, (b.x + b.w - w - d).max(b.x + d));
                let top = if y - h - 16. * d > b.y {
                    y - h - 16. * d
                } else {
                    y + 16. * d
                };
                let top = top.clamp(b.y + d, (b.y + b.h - h - d).max(b.y + d));
                let mut pill = vg::Path::new();
                pill.rounded_rect(left, top, w, h, 7. * d);
                c.fill_path(
                    &pill,
                    &vg::Paint::color(theme::vg_color(&pal.scope_bg, 248)),
                );
                stroke(c, &pill, &pal.accent_primary, 200, 1.);
                let _ = c.fill_text(left + 8. * d, top + h / 2., caption, &paint);
            }
        }
    }
}
#[test]
fn snap_window() {
    let c = LayerMsegSet::default().pitch;
    assert!(scrub(&c, 0., 48000., 1.51).is_none());
    let phase = scrub(&c, 0., 48000., 1.5).unwrap();
    assert!((first_zero_crossing_ms(&c, phase, 48000.) - 1.5).abs() < 0.001);
}

#[test]
fn waveform_tracks_transient_and_discards_previous_hit() {
    let wave = Wave::new();
    wave.reset(420., 20160);
    for i in 0..20160 {
        wave.push(i, 20160, [if i == 96 { -0.9 } else { 0.1 }; 2]);
    }
    assert!((wave.target() - 2.).abs() < 0.21);
    wave.reset(20., 960);
    wave.push(0, 960, [0.8, -0.8]);
    wave.push(1, 960, [0.5; 2]);
    assert_eq!(wave.peak(), 0.8);
    assert_eq!(wave.points().count(), 2);
    assert!((wave.target() - 20. / 960.).abs() < 0.0001);
}
