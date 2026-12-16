//! Time-based and modulation FX scope painters (`Chorus`, `Phaser`, `Delay`, `Reverb`, `Flanger`).

use jishyn_dsp::{
    CONV_WAVEFORM_BINS, FxType, conv_decay_pct, conv_predelay_ms, evaluate_flanger_scope_response,
    flanger_rate_hz,
};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::theme::{self, ThemePalette};

use super::super::{
    ScopeFrame, paint_filled_waveform_trace, paint_filter_freq_grid, paint_scope_bg,
    paint_scope_border, paint_vertical_gradient_fill, scope_trace_rgb,
};
use super::{FxSlotScopeSnapshot, fx_accent_rgb, scope_elapsed_secs};

pub fn paint_time_fx_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
) {
    let enabled = snap.enabled;
    let radius = 3.5 * dpx;
    paint_scope_bg(canvas, bounds, radius, pal, enabled);

    let (ar, ag, ab) = scope_trace_rgb(fx_accent_rgb(snap.fx_type), pal, enabled);
    let pad_x = 5.0 * dpx;
    let pad_y = 4.0 * dpx;
    let ix = bounds.x + pad_x;
    let iy = bounds.y + pad_y;
    let iw = (bounds.w - 2.0 * pad_x).max(1.0);
    let ih = (bounds.h - 2.0 * pad_y).max(1.0);
    let bottom = iy + ih;

    let p2 = snap.eff_p[1].clamp(0.0, 1.0);
    let p3 = snap.eff_p[2].clamp(0.0, 1.0);

    if snap.fx_type == FxType::Phaser {
        let poles = jishyn_dsp::phaser_pole_count(snap.phaser_poles_idx);
        let notches = (poles / 2).max(1) as f32;
        let fb_mag = jishyn_dsp::phaser_feedback(snap.eff_eq[0]).abs();
        let mid_y = iy + ih * 0.38;
        let amp = (0.24 + p2 * 0.22 + fb_mag * 0.26) * ih;
        let sharpness = 3.0 + fb_mag * 5.0;
        let center_shift = (p3 - 0.5) * 0.7;
        let mut notch_curve = vg::Path::new();
        let mut notch_fill = vg::Path::new();
        notch_fill.move_to(ix, bottom);
        let steps = 72usize;
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let phase = ((t - center_shift) * notches + 0.25) * std::f32::consts::PI;
            let wave = if snap.phaser_invert { phase.cos() } else { phase.sin() };
            let dip = 1.0 - wave.abs().powf(sharpness);
            let y = (mid_y + (0.65 - dip) * amp).clamp(iy, bottom);
            let x = ix + t * iw;
            notch_fill.line_to(x, y);
            if i == 0 {
                notch_curve.move_to(x, y);
            } else {
                notch_curve.line_to(x, y);
            }
        }
        notch_fill.line_to(ix + iw, bottom);
        notch_fill.close();
        paint_vertical_gradient_fill(
            canvas,
            &notch_fill,
            ix,
            iy,
            bottom,
            (ar, ag, ab),
            if enabled { 30 } else { 10 },
            if enabled { 4 } else { 2 },
        );
        let mut np =
            vg::Paint::color(vg::Color::rgba(ar, ag, ab, if enabled { 130 } else { 55 }));
        np.set_line_width(1.25 * dpx);
        canvas.stroke_path(&notch_curve, &np);
    }

    paint_filled_waveform_trace(
        canvas,
        &snap.post,
        ix,
        iy,
        iw,
        ih,
        1.25,
        (ar, ag, ab),
        if enabled { 92 } else { 24 },
        if enabled { 12 } else { 4 },
        if enabled { 225 } else { 105 },
        1.4 * dpx,
    );

    paint_scope_border(canvas, bounds, dpx, radius, pal, enabled);
}

/// Renders Flanger's animated L/R comb-filter frequency response and stereo LFO phase dial.
pub fn paint_flanger_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
) {
    let enabled = snap.enabled;
    let f = ScopeFrame::begin(canvas, bounds, dpx, 4.0, 3.0, enabled, pal);

    paint_filter_freq_grid(
        canvas,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        dpx,
        pal,
        enabled,
        &[],
        0.0,
        1.0,
    );

    let accent = scope_trace_rgb(fx_accent_rgb(FxType::Flanger), pal, enabled);
    paint_filled_waveform_trace(
        canvas,
        &snap.post,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        1.25,
        accent,
        if enabled {
            34 + (snap.activity * 24.0) as u8
        } else {
            10
        },
        if enabled { 4 } else { 2 },
        if enabled { 85 } else { 32 },
        1.0 * dpx,
    );

    let rate_hz = flanger_rate_hz(snap.eff_p[0]);
    let lfo_phase = (scope_elapsed_secs() * rate_hz).fract();

    let mut path_l = vg::Path::new();
    let mut path_r = vg::Path::new();
    let mut fill_l = vg::Path::new();
    fill_l.move_to(f.ix, f.bottom);

    const PTS: usize = 96;
    for i in 0..PTS {
        let t = i as f32 / (PTS - 1) as f32;
        let freq_hz = 20.0 * 1000.0_f32.powf(t);
        let (mag_l, mag_r, _, _) =
            evaluate_flanger_scope_response(snap.eff_p, snap.eff_eq, lfo_phase, freq_hz);
        let x = f.ix + t * f.iw;
        let y_l =
            (f.bottom - (mag_l * 0.42).clamp(0.0, 0.96) * f.ih).clamp(f.iy + 2.0 * dpx, f.bottom);
        let y_r =
            (f.bottom - (mag_r * 0.42).clamp(0.0, 0.96) * f.ih).clamp(f.iy + 2.0 * dpx, f.bottom);
        fill_l.line_to(x, y_l);
        if i == 0 {
            path_l.move_to(x, y_l);
            path_r.move_to(x, y_r);
        } else {
            path_l.line_to(x, y_l);
            path_r.line_to(x, y_r);
        }
    }
    fill_l.line_to(f.ix + f.iw, f.bottom);
    fill_l.close();

    paint_vertical_gradient_fill(
        canvas,
        &fill_l,
        f.ix,
        f.iy,
        f.bottom,
        accent,
        if enabled { 56 } else { 16 },
        if enabled { 6 } else { 2 },
    );

    let r_rgb = scope_trace_rgb(theme::hex_to_rgb(&pal.accent_gold), pal, enabled);
    let mut rp = vg::Paint::color(vg::Color::rgba(
        r_rgb.0,
        r_rgb.1,
        r_rgb.2,
        if enabled { 155 } else { 65 },
    ));
    rp.set_line_width(1.1 * dpx);
    canvas.stroke_path(&path_r, &rp);

    let mut lp = vg::Paint::color(vg::Color::rgba(
        accent.0,
        accent.1,
        accent.2,
        if enabled { 225 } else { 95 },
    ));
    lp.set_line_width(1.4 * dpx);
    canvas.stroke_path(&path_l, &lp);

    let rad = 7.0 * dpx;
    let cx_o = f.ix + f.iw - rad - 3.0 * dpx;
    let cy_o = f.bottom - rad - 3.0 * dpx;
    let mut ring = vg::Path::new();
    ring.circle(cx_o, cy_o, rad);
    let mut ring_p = vg::Paint::color(theme::vg_color(
        &pal.scope_grid,
        if enabled { 140 } else { 55 },
    ));
    ring_p.set_line_width(1.0 * dpx);
    canvas.stroke_path(&ring, &ring_p);

    let ang_l = lfo_phase * std::f32::consts::TAU;
    let ang_r = ang_l + snap.eff_eq[1] * std::f32::consts::PI;
    for (ang, col) in [(ang_r, r_rgb), (ang_l, accent)] {
        let mut dot = vg::Path::new();
        dot.circle(
            cx_o + ang.cos() * rad * 0.72,
            cy_o + ang.sin() * rad * 0.72,
            1.8 * dpx,
        );
        let dp = vg::Paint::color(vg::Color::rgba(
            col.0,
            col.1,
            col.2,
            if enabled { 235 } else { 100 },
        ));
        canvas.fill_path(&dot, &dp);
    }

    f.end(canvas, pal);
}

/// Renders Convolution's loaded IR waveform envelope, active `DECAY` curve, `PRE-DLY` shaded lead,
/// or a subtle `"NO IR LOADED"` placeholder when empty.
pub fn paint_convolution_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
    bold_font: Option<vg::FontId>,
) {
    let enabled = snap.enabled;
    let f = ScopeFrame::begin(canvas, bounds, dpx, 4.0, 4.0, enabled, pal);
    let accent = scope_trace_rgb(fx_accent_rgb(FxType::Convolution), pal, enabled);

    // Subtle horizontal center axis
    let mid_y = f.iy + f.ih * 0.5;
    let mut axis = vg::Path::new();
    axis.move_to(f.ix, mid_y);
    axis.line_to(f.ix + f.iw, mid_y);
    let mut axis_p = vg::Paint::color(theme::vg_color(
        &pal.scope_grid,
        if enabled { 95 } else { 40 },
    ));
    axis_p.set_line_width(1.0 * dpx);
    canvas.stroke_path(&axis, &axis_p);

    if !snap.conv_has_ir {
        if let Some(font) = bold_font {
            let mut tp = vg::Paint::color(theme::vg_color(
                &pal.text_muted,
                if enabled { 170 } else { 85 },
            ));
            tp.set_font(&[font]);
            tp.set_font_size(9.5 * dpx);
            tp.set_text_align(vg::Align::Center);
            tp.set_text_baseline(vg::Baseline::Middle);
            let _ = canvas.fill_text(f.ix + f.iw * 0.5, mid_y, "NO IR LOADED", &tp);
        }
        f.end(canvas, pal);
        return;
    }

    let pd_ms = conv_predelay_ms(snap.eff_p[2]);
    let ir_ms = (snap.conv_ir_secs * 1000.0).max(1.0);
    let pd_frac = (pd_ms / (pd_ms + ir_ms)).clamp(0.0, 0.45);
    let wf_x = f.ix + pd_frac * f.iw;
    let wf_w = (f.iw - pd_frac * f.iw).max(2.0);

    // Pre-delay shaded lead region + vertical marker
    if pd_frac > 0.005 {
        let mut pd_rect = vg::Path::new();
        pd_rect.rect(f.ix, f.iy, wf_x - f.ix, f.ih);
        let pd_fill = vg::Paint::color(vg::Color::rgba(
            accent.0,
            accent.1,
            accent.2,
            if enabled { 22 } else { 8 },
        ));
        canvas.fill_path(&pd_rect, &pd_fill);

        let mut pd_line = vg::Path::new();
        pd_line.move_to(wf_x, f.iy);
        pd_line.line_to(wf_x, f.bottom);
        let mut pd_stroke = vg::Paint::color(vg::Color::rgba(
            accent.0,
            accent.1,
            accent.2,
            if enabled { 150 } else { 60 },
        ));
        pd_stroke.set_line_width(1.1 * dpx);
        canvas.stroke_path(&pd_line, &pd_stroke);
    }

    // Mirrored IR waveform polygon
    let half_h = f.ih * 0.44;
    let mut fill_path = vg::Path::new();
    let mut top_trace = vg::Path::new();
    let mut bot_trace = vg::Path::new();

    for (i, &w) in snap
        .conv_waveform
        .iter()
        .enumerate()
        .take(CONV_WAVEFORM_BINS)
    {
        let t = i as f32 / (CONV_WAVEFORM_BINS - 1) as f32;
        let x = wf_x + t * wf_w;
        let amp = w.clamp(0.0, 1.0) * half_h;
        let yt = mid_y - amp;
        if i == 0 {
            fill_path.move_to(x, yt);
            top_trace.move_to(x, yt);
        } else {
            fill_path.line_to(x, yt);
            top_trace.line_to(x, yt);
        }
    }
    for i in (0..CONV_WAVEFORM_BINS).rev() {
        let t = i as f32 / (CONV_WAVEFORM_BINS - 1) as f32;
        let x = wf_x + t * wf_w;
        let amp = snap.conv_waveform[i].clamp(0.0, 1.0) * half_h;
        let yb = mid_y + amp;
        fill_path.line_to(x, yb);
        if i == CONV_WAVEFORM_BINS - 1 {
            bot_trace.move_to(x, yb);
        } else {
            bot_trace.line_to(x, yb);
        }
    }
    fill_path.close();

    let act_boost = (snap.activity.clamp(0.0, 1.0) * 45.0) as u8;
    let fill_p = vg::Paint::color(vg::Color::rgba(
        accent.0,
        accent.1,
        accent.2,
        if enabled {
            58u8.saturating_add(act_boost)
        } else {
            20
        },
    ));
    canvas.fill_path(&fill_path, &fill_p);

    let mut stroke_p = vg::Paint::color(vg::Color::rgba(
        accent.0,
        accent.1,
        accent.2,
        if enabled { 220 } else { 95 },
    ));
    stroke_p.set_line_width(1.15 * dpx);
    canvas.stroke_path(&top_trace, &stroke_p);
    canvas.stroke_path(&bot_trace, &stroke_p);

    // Active DECAY envelope curve overlay
    let decay_norm = snap.eff_p[1].clamp(0.0, 1.0);
    if decay_norm < 0.995 {
        let frac = (conv_decay_pct(decay_norm) / 100.0).clamp(0.05, 1.0);
        let k = 6.907_755_4 * (1.0 / frac - 1.0);
        let mut env_path = vg::Path::new();
        let steps = 48usize;
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let x = wf_x + t * wf_w;
            let y = mid_y - (-k * t).exp() * half_h;
            if i == 0 {
                env_path.move_to(x, y);
            } else {
                env_path.line_to(x, y);
            }
        }
        let mut env_p = vg::Paint::color(theme::vg_color(
            &pal.text_primary,
            if enabled { 175 } else { 70 },
        ));
        env_p.set_line_width(1.1 * dpx);
        canvas.stroke_path(&env_path, &env_p);
    }

    f.end(canvas, pal);
}
