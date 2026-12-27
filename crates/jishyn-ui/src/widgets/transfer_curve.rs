use std::{cell::Cell, sync::Arc};

use jishyn_dsp::{
    CurveBandTelemetry, CurveDynamicsMode, CurveFloorDb, CurvePolarityMode, TransferCurve,
    TransferCurvePreset,
    modseq::{
        MAX_MSEG_NODES, MsegCurve, MsegNode, evaluate_mseg_curve, evaluate_mseg_segment,
        mseg_tension_for_midpoint,
    },
};
use nih_plug_vizia::{
    vizia::{prelude::*, vg},
    widgets::util::ModifiersExt,
};

use crate::{
    controls::{ScrollDropdown, bold_label, build_dropdown_trigger_labels},
    scopes::ScopeFrame,
    theme::{self, ThemePalette},
    tokens,
};

const PRESETS: [&str; 9] = [
    "1:1", "2:1", "4:1", "Brick", "Up+Dn", "Gate", "Expand", "1-Bit", "Sat",
];

fn button<'a>(
    cx: &'a mut Context,
    label: &'static str,
    action: impl Fn(&mut EventContext) + 'static,
) -> Handle<'a, Button> {
    Button::new(cx, action, |cx| {
        bold_label(cx, label, "snap-btn-label").child_space(Stretch(1.))
    })
    .class("snap-btn")
    .height(Pixels(tokens::CONTROL_H))
}

pub fn build_curve_floor_picker<L: Lens<Target = CurveFloorDb>>(
    cx: &mut Context,
    selected: L,
    set: impl Fn(&mut EventContext, CurveFloorDb) + Copy + 'static,
) {
    HStack::new(cx, |cx| {
        for (floor, label) in [
            (CurveFloorDb::Db60, "-60 dB"),
            (CurveFloorDb::Db72, "-72 dB"),
            (CurveFloorDb::Db96, "-96 dB"),
        ] {
            button(cx, label, move |cx| set(cx, floor))
                .checked(selected.map(move |v| *v == floor))
                .width(Stretch(1.));
        }
    })
    .height(Pixels(tokens::CONTROL_H))
    .col_between(Pixels(tokens::SPACE_XS));
}

enum Action {
    Preset(usize),
    Floor(CurveFloorDb),
    Snap,
    Mirror,
}

pub enum TransferCurveEvent<'a> {
    Changed(&'a TransferCurve),
    OpenPopout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Node(usize),
    Mid(usize),
}

type Point = (f32, f32);

#[derive(Clone, Copy)]
struct Plot {
    b: BoundingBox,
    dual: bool,
}

impl Plot {
    fn negative(self, x: f32) -> bool {
        self.dual && x < self.b.x + self.b.w * 0.5
    }

    fn axis(self, neg: bool) -> (f32, f32) {
        let b = self.b;
        if self.dual {
            (b.x + b.w * 0.5, b.w * if neg { -0.5 } else { 0.5 })
        } else {
            (b.x, b.w)
        }
    }

    fn pixel(self, neg: bool, (x, y): Point) -> Point {
        let (origin, width) = self.axis(neg);
        (origin + width * x, self.b.y + self.b.h * (1. - y))
    }

    fn norm(self, neg: bool, (x, y): Point) -> Point {
        let (origin, width) = self.axis(neg);
        ((x - origin) / width, 1. - (y - self.b.y) / self.b.h)
    }

    fn hit(self, curve: &MsegCurve, neg: bool, pos: Point, radius: f32) -> Option<Hit> {
        handles(curve)
            .filter_map(|(hit, p)| {
                let (x, y) = self.pixel(neg, p);
                let dist = (pos.0 - x).hypot(pos.1 - y);
                (dist <= radius).then_some((hit, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(hit, _)| hit)
    }
}

fn handles(curve: &MsegCurve) -> impl Iterator<Item = (Hit, Point)> + '_ {
    let nodes = &curve.nodes[..curve.num_nodes];
    nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (Hit::Node(i), (n.time_x, n.level_y)))
        .chain(nodes.windows(2).enumerate().map(|(i, p)| {
            (
                Hit::Mid(i),
                (
                    (p[0].time_x + p[1].time_x) * 0.5,
                    evaluate_mseg_segment(p[0], p[1], 0.5),
                ),
            )
        }))
}

fn move_handle(curve: &mut MsegCurve, hit: Hit, (x, y): Point) {
    let n = curve.num_nodes;
    let nodes = &mut curve.nodes;
    match hit {
        Hit::Node(i) => {
            nodes[i].time_x = if i == 0 {
                0.
            } else if i + 1 == n {
                1.
            } else {
                let (lo, hi) = (nodes[i - 1].time_x, nodes[i + 1].time_x);
                let gap = ((hi - lo) * 0.25).min(0.0001);
                x.clamp(lo + gap, hi - gap)
            };
            nodes[i].level_y = y.clamp(0., 1.);
        }
        Hit::Mid(i) => {
            let span = nodes[i + 1].level_y - nodes[i].level_y;
            if span.abs() > f32::EPSILON {
                nodes[i].tension = mseg_tension_for_midpoint((y - nodes[i].level_y) / span);
            }
        }
    }
}

fn edit(curve: &mut MsegCurve, hit: Option<Hit>, (x, y): Point, right: bool) {
    let n = curve.num_nodes;
    match hit {
        Some(Hit::Node(i)) if i > 0 && i + 1 < n => {
            curve.nodes.copy_within(i + 1..n, i);
            curve.nodes[n - 1] = MsegNode::default();
            curve.num_nodes -= 1;
        }
        Some(Hit::Mid(i)) if right => curve.nodes[i].tension = 0.,
        Some(Hit::Node(i)) if right => curve.nodes[i.min(n - 2)].tension = 0.,
        None | Some(Hit::Mid(_)) if !right && n < MAX_MSEG_NODES && x > 0. && x < 1. => {
            let i = curve.nodes[..n].partition_point(|node| node.time_x < x);
            if curve.nodes[i].time_x == x {
                return;
            }
            curve.nodes.copy_within(i..n, i + 1);
            curve.nodes[i] = MsegNode {
                time_x: x,
                level_y: y.clamp(0., 1.),
                tension: 0.,
            };
            curve.num_nodes += 1;
        }
        _ => {}
    }
}

struct Drag {
    hit: Hit,
    neg: bool,
    last: Point,
    value: Point,
}

/// Keep this view mounted while publishing Changed values. Only toolbar labels
/// and checked states observe the edits, so a drag retains pointer capture.
/// Send a TransferCurve directly to the preview entity with emit_to to follow
/// edits in a pop-out without echoing the change back to the caller.
#[derive(Lens)]
pub struct TransferCurveEditor {
    curve: TransferCurve,
    snap: bool,
    interactive: bool,
    dual: bool,
    #[lens(ignore)]
    telemetry: Arc<CurveBandTelemetry>,
    #[lens(ignore)]
    callback: Box<dyn Fn(&mut EventContext, TransferCurveEvent)>,
    #[lens(ignore)]
    drag: Option<Drag>,
    #[lens(ignore)]
    bold_font: Cell<Option<vg::FontId>>,
}

impl TransferCurveEditor {
    pub fn new(
        cx: &mut Context,
        curve: TransferCurve,
        mode: CurveDynamicsMode,
        polarity: CurvePolarityMode,
        interactive: bool,
        telemetry: Arc<CurveBandTelemetry>,
        callback: impl Fn(&mut EventContext, TransferCurveEvent) + 'static,
    ) -> Handle<'_, Self> {
        let dual = mode == CurveDynamicsMode::Shape && polarity == CurvePolarityMode::Asym;
        let editor = Self {
            curve,
            snap: false,
            interactive,
            dual,
            telemetry,
            callback: Box::new(callback),
            drag: None,
            bold_font: Cell::new(None),
        }
        .build(cx, |cx| {
            if interactive {
                Self::toolbar(cx, dual);
            }
        })
        .class("curve-editor-frame")
        .width(Stretch(1.));
        if interactive {
            editor.height(Stretch(1.))
        } else {
            editor.height(Pixels(tokens::CURVE_PREVIEW_H))
        }
    }

    pub(crate) fn sync_curve(&mut self, curve: TransferCurve) {
        if self.drag.is_none() {
            self.curve = curve;
        }
    }

    fn preset(curve: &TransferCurve) -> Option<usize> {
        TransferCurvePreset::ALL
            .iter()
            .position(|p| p.to_curve(curve.floor) == *curve)
    }

    fn toolbar(cx: &mut Context, dual: bool) {
        HStack::new(cx, |cx| {
            ScrollDropdown::new(
                cx,
                |cx, step| {
                    let current = Self::preset(&Self::curve.get(cx)).unwrap_or(0);
                    cx.emit(Action::Preset(
                        (current as isize + step).clamp(0, PRESETS.len() as isize - 1) as usize,
                    ));
                },
                |cx| {
                    Dropdown::new(
                        cx,
                        |cx| {
                            HStack::new(cx, |cx| {
                                build_dropdown_trigger_labels(
                                    cx,
                                    Self::curve.map(|c| {
                                        Self::preset(c).map_or("Custom", |i| PRESETS[i]).to_owned()
                                    }),
                                );
                            })
                            .height(Stretch(1.))
                        },
                        |cx| {
                            VStack::new(cx, |cx| {
                                for (i, label) in PRESETS.into_iter().enumerate() {
                                    bold_label(cx, label, "dropdown-item").on_press(move |cx| {
                                        cx.emit(Action::Preset(i));
                                        cx.emit(PopupEvent::Close);
                                    });
                                }
                            })
                            .height(Auto);
                        },
                    )
                },
            )
            .width(Pixels(92.))
            .height(Pixels(tokens::CONTROL_H));
            build_curve_floor_picker(cx, Self::curve.map(|c| c.floor), |cx, f| {
                cx.emit(Action::Floor(f))
            });
            button(cx, "SNAP", |cx| cx.emit(Action::Snap))
                .checked(Self::snap)
                .width(Pixels(52.));
            if dual {
                button(cx, "MIRROR", |cx| cx.emit(Action::Mirror)).width(Pixels(64.));
            }
            button(cx, "RESET", |cx| cx.emit(Action::Preset(0))).width(Pixels(54.));
        })
        .class("curve-toolbar")
        .height(Pixels(tokens::CURVE_EDITOR_TOOLBAR_H))
        .col_between(Pixels(tokens::SPACE_SM));
    }

    fn layout(&self, mut b: BoundingBox, d: f32) -> (BoundingBox, Plot) {
        let header = if self.interactive {
            tokens::CURVE_EDITOR_TOOLBAR_H + tokens::SPACE_SM
        } else {
            0.
        };
        b.y += header * d;
        b.h -= header * d;
        let pad = if self.interactive { 7. } else { 3. } * d;
        let top = if self.interactive {
            tokens::CONTROL_H * d
        } else {
            pad
        };
        (
            b,
            Plot {
                dual: self.dual,
                b: BoundingBox {
                    x: b.x + pad,
                    y: b.y + top,
                    w: (b.w - 2. * pad).max(1.),
                    h: (b.h - top - pad).max(1.),
                },
            },
        )
    }

    fn divisions(&self) -> f32 {
        match self.curve.floor {
            CurveFloorDb::Db60 => 5.,
            CurveFloorDb::Db72 | CurveFloorDb::Db96 => 4.,
        }
    }

    fn quantize(&self, p: Point, fine: bool) -> Point {
        let n = self.divisions();
        if self.snap && !fine {
            ((p.0 * n).round() / n, (p.1 * n).round() / n)
        } else {
            p
        }
    }

    fn side(&mut self, neg: bool) -> &mut MsegCurve {
        if neg {
            &mut self.curve.neg
        } else {
            &mut self.curve.pos
        }
    }

    fn release(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
        }
    }

    fn pointer(&mut self, cx: &mut EventContext, event: &WindowEvent) -> bool {
        if !self.interactive {
            if matches!(event, WindowEvent::MouseDoubleClick(MouseButton::Left)) {
                (self.callback)(cx, TransferCurveEvent::OpenPopout);
                return true;
            }
            return false;
        }
        let d = cx.scale_factor();
        let (_, plot) = self.layout(cx.bounds(), d);
        let pos = (cx.mouse().cursorx, cx.mouse().cursory);
        let fine = cx.modifiers().shift();
        match event {
            WindowEvent::MouseMove(x, y) => {
                let Some(drag) = self.drag.as_mut() else {
                    return false;
                };
                let p = plot.norm(drag.neg, (*x, *y));
                let speed = if fine { 0.1 } else { 1. };
                drag.value.0 += speed * (p.0 - drag.last.0);
                drag.value.1 += speed * (p.1 - drag.last.1);
                drag.last = p;
                let (neg, hit, value) = (drag.neg, drag.hit, drag.value);
                let value = self.quantize(value, fine);
                move_handle(self.side(neg), hit, value);
            }
            WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => self.release(cx),
            WindowEvent::MouseDown(MouseButton::Left | MouseButton::Right)
            | WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                let neg = plot.negative(pos.0);
                let p = plot.norm(neg, pos);
                let hit = plot.hit(self.side(neg), neg, pos, 7. * d);
                if matches!(event, WindowEvent::MouseDown(MouseButton::Left)) {
                    let Some(hit) = hit else {
                        return false;
                    };
                    let value = handles(self.side(neg)).find(|(h, _)| *h == hit).unwrap().1;
                    self.drag = Some(Drag {
                        hit,
                        neg,
                        last: p,
                        value,
                    });
                    super::capture_parameter_drag(cx, Self::release);
                } else {
                    self.release(cx);
                    let right = matches!(event, WindowEvent::MouseDown(MouseButton::Right));
                    if hit.is_none() && !(0.0..=1.0).contains(&p.1) {
                        return false;
                    }
                    let value = self.quantize(p, fine);
                    edit(self.side(neg), hit, value, right);
                }
            }
            _ => return false,
        }
        true
    }

    fn label(&self, canvas: &mut Canvas, (x, y): Point, d: f32, text: &str, color: &str) {
        if let Some(font) = crate::shell::ensure_canvas_bold_font(canvas, &self.bold_font) {
            let mut paint = vg::Paint::color(theme::vg_color(color, 255));
            paint.set_font(&[font]);
            paint.set_font_size(11. * d);
            let _ = canvas.fill_text(x, y, text, &paint);
        }
    }

    fn draw_side(
        &self,
        canvas: &mut Canvas,
        plot: Plot,
        neg: bool,
        db: f32,
        d: f32,
        pal: &ThemePalette,
    ) {
        let (curve, accent) = if neg {
            (&self.curve.neg, &pal.accent_secondary)
        } else {
            (&self.curve.pos, &pal.accent_primary)
        };
        let pixel = |x, y| plot.pixel(neg, (x, y));
        let stroke = |canvas: &mut Canvas, path: &vg::Path, color: &str, alpha, width: f32| {
            let mut paint = vg::Paint::color(theme::vg_color(color, alpha));
            paint.set_line_width(width * d);
            canvas.stroke_path(path, &paint);
        };
        let mut grid = vg::Path::new();
        let (left, bottom) = pixel(0., 0.);
        let (right, top) = pixel(1., 1.);
        if self.interactive {
            for i in 0..=self.divisions() as usize {
                let t = i as f32 / self.divisions();
                let (x, y) = pixel(t, t);
                grid.move_to(x, top);
                grid.line_to(x, bottom);
                grid.move_to(left, y);
                grid.line_to(right, y);
            }
            stroke(canvas, &grid, &pal.scope_grid, 190, 1.);
        }
        let mut unity = vg::Path::new();
        unity.move_to(left, bottom);
        unity.line_to(right, top);
        stroke(canvas, &unity, &pal.text_muted, 155, 1.);
        let mut line = vg::Path::new();
        let mut boost = vg::Path::new();
        let mut cut = vg::Path::new();
        boost.move_to(left, bottom);
        cut.move_to(left, bottom);
        let count = (right - left).abs().ceil().max(1.) as usize;
        for i in 0..=count {
            let t = i as f32 / count as f32;
            let (x, y) = pixel(t, evaluate_mseg_curve(curve, t));
            let unity_y = pixel(t, t).1;
            boost.line_to(x, y.min(unity_y));
            cut.line_to(x, y.max(unity_y));
            if i == 0 {
                line.move_to(x, y);
            } else {
                line.line_to(x, y);
            }
        }
        for (mut path, color) in [(boost, &pal.mod_env), (cut, &pal.mod_midi)] {
            path.line_to(right, top);
            path.close();
            canvas.fill_path(&path, &vg::Paint::color(theme::vg_color(color, 65)));
        }
        stroke(canvas, &line, accent, 255, 1.8);
        let dot = |canvas: &mut Canvas, (x, y), r: f32, color: &str, alpha| {
            let mut path = vg::Path::new();
            path.circle(x, y, r * d);
            canvas.fill_path(&path, &vg::Paint::color(theme::vg_color(color, alpha)));
        };
        if self.interactive {
            for (hit, p) in handles(curve) {
                let r = if matches!(hit, Hit::Node(_)) { 4. } else { 2.5 };
                let xy = plot.pixel(neg, p);
                dot(canvas, xy, r + 1., &pal.scope_bg, 255);
                dot(canvas, xy, r, accent, 255);
            }
        }
        let floor = self.curve.floor.db();
        let input = db.clamp(floor, 0.);
        let t = 1. - input / floor;
        let level = evaluate_mseg_curve(curve, t);
        let output = (1. - level) * floor;
        let (x, y) = pixel(t, level);
        let sign = if neg { "-" } else { "+" };
        if self.interactive {
            let mut cursor = vg::Path::new();
            cursor.move_to(left, y);
            cursor.line_to(x, y);
            cursor.line_to(x, bottom);
            stroke(canvas, &cursor, accent, 145, 1.);
            let prefix = if self.dual { sign } else { "" };
            self.label(
                canvas,
                (left.min(right), top - 6. * d),
                d,
                &format!(
                    "{prefix}IN {input:.1} dB → OUT {output:.1} dB ({:+.1} dB)",
                    output - input
                ),
                accent,
            );
        }
        dot(canvas, (x, y), 8., accent, 50);
        dot(canvas, (x, y), 5., accent, 130);
        dot(canvas, (x, y), 3., &pal.text_bright, 255);
        if self.dual {
            let dx = if x > left.max(right) - 16. * d {
                -13.
            } else {
                6.
            };
            self.label(
                canvas,
                (x + dx * d, (y + 4. * d).max(top + 10. * d).min(bottom)),
                d,
                sign,
                accent,
            );
        }
    }
}

impl View for TransferCurveEditor {
    fn element(&self) -> Option<&'static str> {
        Some("transfer-curve-editor")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|curve: &TransferCurve, meta| {
            if meta.target == cx.current() && self.drag.is_none() {
                self.curve = *curve;
                cx.needs_redraw();
                meta.consume();
            }
        });
        let previous = self.curve;
        event.map(|action, meta| {
            match action {
                Action::Preset(i) => {
                    self.curve = TransferCurvePreset::ALL[*i].to_curve(self.curve.floor)
                }
                Action::Floor(floor) => self.curve.floor = *floor,
                Action::Snap => self.snap = !self.snap,
                Action::Mirror => self.curve.neg = self.curve.pos,
            }
            meta.consume();
            cx.needs_redraw();
        });
        event.map(|window, meta| {
            if meta.target == cx.current() && self.pointer(cx, window) {
                meta.consume();
            }
        });
        if self.curve != previous {
            (self.callback)(cx, TransferCurveEvent::Changed(&self.curve));
            cx.needs_redraw();
        }
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let d = cx.scale_factor();
        let (b, plot) = self.layout(cx.bounds(), d);
        if b.w <= 0. || b.h <= 0. {
            return;
        }
        let pal = theme::current_palette(cx);
        canvas.save();
        canvas.intersect_scissor(b.x, b.y, b.w, b.h);
        let f = ScopeFrame::begin(canvas, b, d, 0., 0., true, &pal);
        let [pos, neg, _, gr] = self.telemetry.levels_db();
        if self.dual {
            self.draw_side(canvas, plot, true, neg, d, &pal);
        }
        self.draw_side(canvas, plot, false, pos, d, &pal);
        if !self.interactive {
            let mut bar = vg::Path::new();
            bar.rect(
                b.x + b.w - 4. * d,
                b.y,
                4. * d,
                b.h * (gr / 36.).clamp(0., 1.),
            );
            canvas.fill_path(
                &bar,
                &vg::Paint::color(theme::vg_color(&pal.accent_gold, 255)),
            );
        }
        f.end(canvas, &pal);
        canvas.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot(dual: bool) -> Plot {
        Plot {
            b: BoundingBox {
                x: 10.,
                y: 20.,
                w: 200.,
                h: 100.,
            },
            dual,
        }
    }

    #[test]
    fn symmetric_and_mirrored_coordinates() {
        for (dual, neg, x) in [(false, false, 60.), (true, false, 135.), (true, true, 85.)] {
            let p = plot(dual);
            let xy = p.pixel(neg, (0.25, 0.75));
            assert_eq!(xy, (x, 45.));
            assert_eq!(p.negative(x), neg);
            assert_eq!(p.norm(neg, xy), (0.25, 0.75));
        }
        assert_eq!(plot(true).pixel(true, (0., 0.)), (110., 120.));
        assert_eq!(plot(true).pixel(false, (0., 0.)), (110., 120.));
    }

    #[test]
    fn hit_nodes_and_midpoints_on_both_sides() {
        let c = TransferCurve::default().pos;
        let p = plot(true);
        assert_eq!(p.hit(&c, true, (12., 21.), 6.), Some(Hit::Node(1)));
        assert_eq!(p.hit(&c, false, (210., 20.), 6.), Some(Hit::Node(1)));
        assert_eq!(p.hit(&c, true, (60., 70.), 6.), Some(Hit::Mid(0)));
        assert_eq!(p.hit(&c, false, (60., 70.), 6.), None);
    }

    #[test]
    fn monotonic_drag_and_pinned_ends() {
        let mut c = TransferCurvePreset::UpwardDownward
            .to_curve(CurveFloorDb::Db96)
            .pos;
        move_handle(&mut c, Hit::Node(2), (-1., 2.));
        assert!(c.nodes[2].time_x > c.nodes[1].time_x);
        assert_eq!(c.nodes[2].level_y, 1.);
        move_handle(&mut c, Hit::Node(2), (2., -1.));
        assert!(c.nodes[2].time_x < c.nodes[3].time_x);
        assert_eq!(c.nodes[2].level_y, 0.);
        for i in [0, 4] {
            move_handle(&mut c, Hit::Node(i), (0.5, 0.4));
            assert_eq!(c.nodes[i].time_x, if i == 0 { 0. } else { 1. });
            assert_eq!(c.nodes[i].level_y, 0.4);
        }
    }

    #[test]
    fn midpoint_inverts_rising_and_falling_tension() {
        let mut c = TransferCurve::default().pos;
        for start in [0., 1.] {
            c.nodes[0].level_y = start;
            c.nodes[1].level_y = 1. - start;
            for y in [0.2, 0.5, 0.9] {
                move_handle(&mut c, Hit::Mid(0), (0.5, y));
                assert!((evaluate_mseg_curve(&c, 0.5) - y).abs() < 1e-5);
                assert!(c.nodes[0].tension.abs() <= 1.);
            }
            edit(&mut c, Some(Hit::Mid(0)), (0., 0.), true);
            assert_eq!(c.nodes[0].tension, 0.);
        }
    }

    #[test]
    fn insertion_stops_at_capacity_and_deletion_protects_endpoints() {
        let mut c = TransferCurve::default().pos;
        for i in 1..MAX_MSEG_NODES {
            edit(&mut c, None, (i as f32 / MAX_MSEG_NODES as f32, 0.5), false);
        }
        assert_eq!(c.num_nodes, MAX_MSEG_NODES);
        edit(&mut c, Some(Hit::Node(0)), (0., 0.), false);
        assert_eq!(c.num_nodes, MAX_MSEG_NODES);
        edit(&mut c, Some(Hit::Node(1)), (0., 0.), false);
        assert_eq!(c.num_nodes, MAX_MSEG_NODES - 1);
        assert_eq!(c.nodes[c.num_nodes - 1].time_x, 1.);
    }
}
