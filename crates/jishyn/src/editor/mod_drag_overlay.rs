//! Window-level modulation drag badge, outside the scrollable drop targets.

use super::{mod_bar::ModUiState, theme};
use nih_plug_vizia::vizia::{prelude::*, vg};
use std::{cell::Cell, sync::Arc};

pub(super) struct ModDragOverlay {
    state: Arc<ModUiState>,
    bold_font: Cell<Option<vg::FontId>>,
}

impl ModDragOverlay {
    pub(super) fn new(cx: &mut Context, state: Arc<ModUiState>) -> Handle<'_, Self> {
        Self {
            state,
            bold_font: Cell::new(None),
        }
        .build(cx, |_| {})
        .position_type(PositionType::SelfDirected)
        .left(Pixels(0.0))
        .top(Pixels(0.0))
        .width(Stretch(1.0))
        .height(Stretch(1.0))
        .z_index(380)
        .hoverable(false)
    }
}

impl View for ModDragOverlay {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let Some((mx, my)) = self.state.drag_cursor() else {
            return;
        };
        let source = self.state.dragging_source();
        let target = self.state.has_drop_target();
        let pal = theme::current_palette(cx);
        let (r, g, b) = theme::mod_source_rgb(&pal, source);
        let accent = vg::Color::rgb(r, g, b);
        let bounds = cx.bounds();
        let scale = cx.scale_factor();
        let w = 40.0 * scale;
        let h = 18.0 * scale;
        if bounds.w < w + 2.0 * scale || bounds.h < h + 2.0 * scale {
            return;
        }

        // Leave the pointer hotspot and the destination collar visible.
        let x = (mx + 10.0 * scale)
            .round()
            .clamp(bounds.x + scale, bounds.x + bounds.w - w - scale);
        let y = (my + 10.0 * scale)
            .round()
            .clamp(bounds.y + scale, bounds.y + bounds.h - h - scale);
        let mut badge = vg::Path::new();
        badge.rounded_rect(x, y, w, h, 4.0 * scale);
        canvas.fill_path(
            &badge,
            &vg::Paint::color(theme::vg_color(&pal.surface_mid, 255)),
        );
        let mut border = vg::Paint::color(accent);
        border.set_line_width(if target { 2.0 * scale } else { scale });
        canvas.stroke_path(&badge, &border);

        let mut stripe = vg::Path::new();
        stripe.rounded_rect(
            x + 3.0 * scale,
            y + 3.0 * scale,
            2.0 * scale,
            h - 6.0 * scale,
            scale,
        );
        canvas.fill_path(&stripe, &vg::Paint::color(accent));

        if let Some(font) = jishyn_ui::shell::ensure_canvas_bold_font(canvas, &self.bold_font) {
            let mut text = vg::Paint::color(theme::vg_color(&pal.text_bright, 255));
            text.set_font(&[font]);
            text.set_font_size(11.0 * scale);
            text.set_text_align(vg::Align::Center);
            text.set_text_baseline(vg::Baseline::Middle);
            let _ = canvas.fill_text(x + w * 0.55, y + h * 0.5, source.short_label(), &text);
        }
    }
}
