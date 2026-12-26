//! Interactive response graph and spectrum rendering.
use super::*;

struct Plot {
    bounds: BoundingBox,
    range: f32,
    d: f32,
}
impl Plot {
    fn x(&self, hz: f32) -> f32 {
        self.bounds.x + self.bounds.w * (hz / 20.).log(1000.)
    }
    fn y(&self, db: f32) -> f32 {
        self.bounds.y + self.bounds.h * (0.5 - 0.5 * (db / self.range).clamp(-4., 4.))
    }
    fn new_band(&self, x: f32, y: f32, focus: EqChannelView) -> EqBandParams {
        let freq_hz = 20. * 1000f32.powf((x - self.bounds.x) / self.bounds.w);
        let shape = default_shape(freq_hz);
        let gain = self.range * (1. - 2. * (y - self.bounds.y) / self.bounds.h);
        EqBandParams {
            used: true,
            shape,
            placement: focus.placement(),
            freq_hz,
            gain_db: if shape.has_gain() {
                gain.clamp(EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB)
            } else {
                0.
            },
            ..Default::default()
        }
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
    fn hit(&self, params: &EqProcessParams, focus: EqChannelView, x: f32, y: f32) -> Option<usize> {
        node_draw_order(params, focus).rev().find(|&i| {
            let (u, v) = self.node(params.bands[i]);
            (u - x).hypot(v - y) < 12. * self.d
        })
    }
}

fn node_draw_order(
    params: &EqProcessParams,
    focus: EqChannelView,
) -> impl DoubleEndedIterator<Item = usize> + '_ {
    [false, true].into_iter().flat_map(move |focused| {
        (0..EQ_MAX_BANDS).filter(move |&i| {
            let band = params.bands[i];
            band.used && focus.includes(band.placement) == focused
        })
    })
}

struct Drag {
    values: [f32; 3],
    has_gain: bool,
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
                (hz, 0.)
            }));
            for band in params.bands.iter().filter(|b| b.used && b.enabled) {
                let f0 = band.freq_hz.min(sr * 0.499);
                let order = band.slope.order() as f32;
                let q = match band.shape {
                    EqShape::LowCut | EqShape::HighCut => band.q * (order * 0.5).max(1.),
                    _ => band.q,
                };
                // Bilinear prewarping narrows the bandwidth near Nyquist.
                let angle = std::f32::consts::TAU * f0 / sr;
                let span = 8. * f0 * (angle.sin() / angle) / q.max(1.);
                for j in -24..=24 {
                    let t = j as f32 / 24.;
                    let hz = f0 + span * t * t.abs();
                    if (EQ_FREQ_MIN_HZ..=EQ_FREQ_MAX_HZ).contains(&hz) {
                        self.points.push((hz, 0.));
                    }
                }
            }
            self.points.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            self.points.dedup_by_key(|p| p.0);
            for (hz, db) in &mut self.points {
                *db = response.db(*hz);
            }
            self.key = Some(key);
        }
        &self.points
    }
}
pub(super) struct Graph<P> {
    pub(super) compact: Option<(usize, usize)>,
    curves: RefCell<[Curve; 4]>,
    selected_curve: RefCell<Curve>,
    panel: Arc<ParametricEqPanel<P>>,
    font: Cell<Option<vg::FontId>>,
    hover: Option<usize>,
    drag: Option<Drag>,
    bins: RefCell<[[f32; EQ_SPECTRUM_BINS]; 3]>,
}
impl<P: ParametricEqUnitParams> Graph<P> {
    pub(super) fn new(panel: Arc<ParametricEqPanel<P>>) -> Self {
        Self {
            compact: None,
            panel,
            font: Cell::default(),
            curves: Default::default(),
            selected_curve: Default::default(),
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
    fn start_drag(&mut self, cx: &mut EventContext, index: usize, b: EqBandParams) {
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
            x: cx.mouse().cursorx,
            y: cx.mouse().cursory,
            values: [b.normalized(0), b.gain_db, b.normalized(2)],
            has_gain: b.shape.has_gain(),
        });
        capture_parameter_drag(cx, Self::cancel);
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
                plot.hit(&snapshot, EqState::focus.get(cx), x, y)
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
                        let band = plot.new_band(x, y, EqState::focus.get(cx));
                        if let Some(index) = self.panel.add(cx, band) {
                            // Host parameter echoes may still describe the previous slot occupant.
                            self.start_drag(cx, index, band);
                        }
                    }
                    cx.focus();
                }
                WindowEvent::MouseDown(MouseButton::Right) if inside => {
                    if let Some(i) = hit() {
                        self.cancel(cx);
                        self.hover = None;
                        self.panel.remove(cx, i);
                    }
                }
                WindowEvent::MouseDown(MouseButton::Left) if inside => {
                    let node = hit();
                    cx.emit(Action::Select(node));
                    cx.focus();
                    if let Some(index) = node {
                        self.start_drag(cx, index, self.panel.params.band_state(index));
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
                        if alt || !drag.has_gain {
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
                WindowEvent::MouseScroll(_, dy) if inside && self.drag.is_none() => {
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
            if !state.traces[3] {
                for k in 0..EQ_SPECTRUM_BINS {
                    bins[i][k] = match i {
                        0 => f32::from_bits(t.pre_bins[k].load(Relaxed)),
                        1 => f32::from_bits(t.post_bins[k].load(Relaxed)),
                        _ if state.traces[2] => bins[2][k].max(bins[1][k]),
                        _ => -120.,
                    };
                }
            }
            if state.traces[i] {
                crate::scopes::spectrum::draw(c, &frame, b.bottom(), color, i < 2, |k| {
                    let db = bins[i][k] + tilt * (eq_bin_hz(k) / 1000.).log2();
                    1. + db / 96.
                });
            }
        }
        c.save();
        c.intersect_scissor(b.x, b.y, b.w, b.h);
        let tabs = EqChannelView::tabs(EqChannelView::split(&params.bands));
        let channels = if tabs.len() == 1 { tabs } else { &tabs[1..] };
        let focus = state.focus;
        let mut curves = self.curves.borrow_mut();
        if let Some(i) = selected.filter(|&i| focus.includes(params.bands[i].placement)) {
            let band = params.bands[i];
            let mut single = EqProcessParams {
                scale: params.scale,
                phase_mode: params.phase_mode,
                ..Default::default()
            };
            single.bands[0] = band;
            let mut fill = vg::Path::new();
            fill.move_to(b.x, plot.y(0.));
            for &(hz, db) in self
                .selected_curve
                .borrow_mut()
                .points(&single, sr, band.placement)
            {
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
        // Draw the focused curve last so coincident responses stay bright.
        let mut order = [0, 1, 2, 3];
        if let Some(index) = channels.iter().position(|&view| view == focus) {
            order.swap(index, channels.len() - 1);
        }
        for &idx in &order[..channels.len()] {
            let ch = channels[idx].placement();
            let color = match channels[idx] {
                EqChannelView::Left => &p.mod_seq,
                EqChannelView::Mid => &p.mod_env,
                EqChannelView::Side => &p.mod_macro,
                _ => &p.accent_primary,
            };
            let mut path = vg::Path::new();
            for (j, &(hz, db)) in curves[idx].points(&params, sr, ch).iter().enumerate() {
                let y = plot.y(db);
                if j == 0 {
                    path.move_to(plot.x(hz), y)
                } else {
                    path.line_to(plot.x(hz), y)
                }
            }
            if focus.includes(ch) {
                stroke(c, &path, color, 255, 2. * d);
            } else {
                stroke(c, &path, &p.text_dim, 120, 1.5 * d);
            }
        }
        c.restore();
        for i in node_draw_order(&params, focus) {
            let band = params.bands[i];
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
                    if !band.enabled || !focus.includes(band.placement) {
                        &p.text_dim
                    } else if band.solo {
                        &p.mod_midi
                    } else {
                        &p.accent_primary
                    },
                    255,
                )),
            );
            if selected == Some(i) && focus.includes(band.placement) {
                stroke(c, &dot, &p.text_bright, 255, 1.5 * d)
            }
            self.text(c, x, y, INDEX[i], 10. * d, &p.scope_bg)
        }
        frame.end(c, &p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_prefers_topmost_focused_node_then_falls_back_to_dimmed_nodes() {
        let plot = Plot {
            bounds: BoundingBox {
                x: 0.,
                y: 0.,
                w: 800.,
                h: 400.,
            },
            range: 30.,
            d: 1.,
        };
        let mut params = EqProcessParams::default();
        params.bands[0] = plot.new_band(400., 200., EqChannelView::Left);
        params.bands[1] = params.bands[0];
        params.bands[2] = plot.new_band(400., 200., EqChannelView::Right);

        assert_eq!(plot.hit(&params, EqChannelView::Left, 400., 200.), Some(1));
        assert_eq!(plot.hit(&params, EqChannelView::All, 400., 200.), Some(2));
        params.bands[0].used = false;
        params.bands[1].freq_hz = 100.;
        assert_eq!(plot.hit(&params, EqChannelView::Left, 400., 200.), Some(2));
    }

    #[test]
    fn new_band_starts_at_pointer_with_focused_placement() {
        let plot = Plot {
            bounds: BoundingBox {
                x: 12.,
                y: 46.,
                w: 856.,
                h: 372.,
            },
            range: 30.,
            d: 1.,
        };
        let band = plot.new_band(497., 160., EqChannelView::Right);
        let (x, y) = plot.node(band);
        assert!((x - 497.).abs() < 0.001 && (y - 160.).abs() < 0.001);
        assert_eq!(band.placement, EqPlacement::Right);
        let cut = plot.new_band(55., 150., EqChannelView::All);
        assert_eq!(cut.shape, EqShape::LowCut);
        assert_eq!(cut.gain_db, 0.);
    }

    #[test]
    fn steep_cuts_include_exact_centers_between_grid_points() {
        let mut curve = Curve::default();
        for hz in [10., 1234.56, 18997., 22000.] {
            let mut params = EqProcessParams::default();
            params.bands[0] = EqBandParams {
                used: true,
                shape: EqShape::HighCut,
                slope: EqSlope::Db96,
                q: 30.,
                freq_hz: hz,
                ..Default::default()
            };
            let points = curve.points(&params, 48000., EqPlacement::Left);
            assert!(points.windows(2).all(|p| p[0].0 < p[1].0));
            assert!(
                points
                    .iter()
                    .any(|&(f, db)| f == hz && (db - 30f32.log10() * 20.).abs() < 0.01)
            );
        }
    }
}
