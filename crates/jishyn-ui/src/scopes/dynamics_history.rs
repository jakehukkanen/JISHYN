use std::{cell::Cell, sync::Arc};

use jishyn_dsp::{CurveBandTelemetry, CurveFloorDb, CurveHistoryRing};
use nih_plug_vizia::vizia::{prelude::*, vg};

use super::ScopeFrame;
use crate::{theme, tokens};

enum Source {
    Ring(Arc<CurveHistoryRing>),
    Band(Arc<CurveBandTelemetry>),
}

/// The host's frame draw pass samples the ring directly, newest frame at right.
pub struct DynamicsHistoryScope {
    source: Source,
    floor: CurveFloorDb,
    bold_font: Cell<Option<vg::FontId>>,
}

impl DynamicsHistoryScope {
    pub fn new(
        cx: &mut Context,
        ring: Arc<CurveHistoryRing>,
        floor: CurveFloorDb,
    ) -> Handle<'_, Self> {
        Self::mount(cx, Source::Ring(ring), floor)
    }

    /// Keep ownership of the live band since its ring is stored inline.
    pub fn for_band(
        cx: &mut Context,
        band: Arc<CurveBandTelemetry>,
        floor: CurveFloorDb,
    ) -> Handle<'_, Self> {
        Self::mount(cx, Source::Band(band), floor)
    }

    fn mount(cx: &mut Context, source: Source, floor: CurveFloorDb) -> Handle<'_, Self> {
        Self {
            source,
            floor,
            bold_font: Cell::new(None),
        }
        .build(cx, |_| {})
        .class("dynamics-history-frame")
        .height(Pixels(tokens::DYNAMICS_HISTORY_H))
    }
}

impl View for DynamicsHistoryScope {
    fn element(&self) -> Option<&'static str> {
        Some("dynamics-history")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        if b.w < 48. * d || b.h < 20. * d {
            return;
        }
        let pal = theme::current_palette(cx);
        let ring = match &self.source {
            Source::Ring(r) => r.as_ref(),
            Source::Band(t) => &t.history,
        };
        canvas.save();
        canvas.intersect_scissor(b.x, b.y, b.w, b.h);
        let f = ScopeFrame::begin(canvas, b, d, 4., 7., true, &pal);
        let right = f.ix + f.iw - 26. * d;
        let y = |db: f32| f.iy + (db / self.floor.db()).clamp(0., 1.) * f.ih;
        let mut input = vg::Path::new();
        let mut output = vg::Path::new();
        let mut reduction = vg::Path::new();
        let mut peak = 0_f32;
        let mut x = right;
        input.move_to(x, f.bottom);
        output.move_to(x, f.bottom);
        // Match the DSP's 256-frame history, including empty space during startup.
        for age in 0..256 {
            let Some((pre, post, gr)) = ring.frame(age) else {
                break;
            };
            x = right - (right - f.ix) * age as f32 / 255.;
            peak = peak.max(gr);
            let gy = y(-gr);
            if age == 0 {
                reduction.move_to(x, gy);
            } else {
                reduction.line_to(x, gy);
            }
            input.line_to(x, y(pre));
            output.line_to(x, y(post));
        }
        for (mut path, color, alpha) in [
            (input, &pal.text_muted, 110),
            (output, &pal.accent_primary, 175),
        ] {
            path.line_to(x, f.bottom);
            path.close();
            canvas.fill_path(&path, &vg::Paint::color(theme::vg_color(color, alpha)));
        }
        let mut warning = vg::Paint::color(theme::vg_color(&pal.accent_gold, 255));
        warning.set_line_width(1.5 * d);
        canvas.stroke_path(&reduction, &warning);
        let label = |canvas: &mut Canvas, x, y, text: &str, mut paint: vg::Paint| {
            if let Some(font) = crate::shell::ensure_canvas_bold_font(canvas, &self.bold_font) {
                paint.set_font(&[font]);
                paint.set_font_size(10. * d);
                let _ = canvas.fill_text(x, y, text, &paint);
            }
        };
        for i in 0..=4 {
            let db = if i == 0 {
                0.
            } else {
                self.floor.db() * i as f32 / 4.
            };
            label(
                canvas,
                right + 4. * d,
                y(db) + 3. * d,
                &format!("{db:.0}"),
                vg::Paint::color(theme::vg_color(&pal.text_muted, 255)),
            );
        }
        label(
            canvas,
            f.ix + 3. * d,
            f.iy + 12. * d,
            &format!("GR {peak:.1} dB"),
            warning,
        );
        f.end(canvas, &pal);
        canvas.restore();
    }
}
