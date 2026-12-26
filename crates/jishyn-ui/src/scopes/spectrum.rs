//! Smooth display traces with a shared log-frequency axis.
use super::*;
use crate::theme::vg_color;
use jishyn_dsp::spectrum::SPECTRUM_DISPLAY_BINS;

pub fn draw(
    canvas: &mut Canvas,
    frame: &ScopeFrame,
    bottom: f32,
    color: &str,
    fill: bool,
    level: impl Fn(usize) -> f32,
) {
    let point = |i| {
        (
            frame.ix + frame.iw * i as f32 / (SPECTRUM_DISPLAY_BINS - 1) as f32,
            bottom - level(i).clamp(0., 1.) * (bottom - frame.iy),
        )
    };
    let mut path = vg::Path::new();
    let (mut x, mut y) = point(0);
    path.move_to(x, y);
    // Join adjacent midpoints through the bin center without overshoot.
    for i in 1..SPECTRUM_DISPLAY_BINS {
        let next = point(i);
        path.quad_to(x, y, (x + next.0) * 0.5, (y + next.1) * 0.5);
        (x, y) = next;
    }
    path.line_to(x, y);
    let mut paint = vg::Paint::color(vg_color(color, 220));
    paint.set_line_width(1.5 * frame.dpx);
    // Keep silent traces from painting a line across the floor.
    canvas.save();
    canvas.intersect_scissor(
        frame.ix,
        frame.iy,
        frame.iw,
        (bottom - frame.iy - frame.dpx).max(0.),
    );
    canvas.stroke_path(&path, &paint);
    canvas.restore();
    if fill {
        path.line_to(x, bottom);
        path.line_to(frame.ix, bottom);
        path.close();
        canvas.fill_path(&path, &vg::Paint::color(vg_color(color, 34)));
    }
}
