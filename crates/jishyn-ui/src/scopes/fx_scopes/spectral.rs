//! Spectral, resonant, and utility FX scope painters (`Filter`, `Dispersion`, `TubeResonator`, `Utility`).

use jishyn_dsp::{
    FxRackState, FxType, evaluate_diopser_ripple, evaluate_tube_res_scope_response,
    tube_res_lfo_rate_hz,
};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::theme::ThemePalette;

use super::super::{
    ScopeFrame, paint_filled_waveform_trace, paint_filter_freq_grid,
    paint_filter_response_curve_with_eval, paint_vertical_gradient_fill, scope_trace_rgb,
};
use super::{FxSlotScopeSnapshot, fx_accent_rgb, scope_elapsed_secs};

pub fn paint_talk_wah_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
) {
    let enabled = snap.enabled;
    let f = ScopeFrame::begin(canvas, bounds, dpx, 4., 3., enabled, pal);
    let [mouth, size, p2, p3] = snap.eff_p;
    let (shift, peak, bright, mix, stack) = if snap.fx_type == FxType::Filter {
        (0., 0.5, p2, p3, 1)
    } else {
        (
            jishyn_dsp::talk_wah_shift_st(p3),
            snap.eff_eq[0],
            u8::from(snap.talk_wah_bright) as f32,
            p2,
            snap.stack,
        )
    };
    let freqs = jishyn_dsp::talk_wah_freqs_hz(mouth, size, shift, 48000.);
    paint_filter_freq_grid(
        canvas,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        dpx,
        pal,
        enabled,
        &[(0., 165, 75)],
        -24.,
        18.,
    );
    paint_filter_response_curve_with_eval(
        canvas,
        enabled,
        &freqs,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        -24.,
        18.,
        512,
        dpx,
        1.6 * dpx,
        fx_accent_rgb(snap.fx_type),
        pal,
        |hz| jishyn_dsp::evaluate_talk_wah_response_db(hz, freqs, peak, bright, mix, stack),
    );
    f.end(canvas, pal);
}

pub fn paint_filter_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
) {
    if snap.filter_mode == jishyn_dsp::FilterMode::TalkWah {
        return paint_talk_wah_scope(canvas, bounds, dpx, snap, pal);
    }
    let enabled = snap.enabled;
    let f = ScopeFrame::begin(canvas, bounds, dpx, 4.0, 3.0, enabled, pal);
    let fp = FxRackState::filter_params_from_fx(
        snap.filter_mode,
        snap.filter_slope,
        snap.eff_p,
        snap.eff_eq[0],
    );

    const DB_MIN: f32 = -24.0;
    const DB_MAX: f32 = 18.0;
    paint_filter_freq_grid(
        canvas,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        dpx,
        pal,
        enabled,
        &[(0.0, 165, 75)],
        DB_MIN,
        DB_MAX,
    );
    paint_filter_response_curve_with_eval(
        canvas,
        enabled,
        &[fp.cutoff_hz],
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        DB_MIN,
        DB_MAX,
        if snap.filter_mode.is_phaser() {
            512
        } else {
            72
        },
        dpx,
        1.6 * dpx,
        fx_accent_rgb(FxType::Filter),
        pal,
        |freq_hz| {
            jishyn_dsp::fx::filter_response_db_from_slot_at_rate(
                snap.filter_mode,
                snap.filter_slope,
                snap.eff_p,
                snap.eff_eq[0],
                freq_hz,
                snap.sample_rate,
            )
        },
    );

    f.end(canvas, pal);
}

pub fn paint_diopser_scope(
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

    let accent = scope_trace_rgb(fx_accent_rgb(FxType::Diopser), pal, enabled);
    paint_filled_waveform_trace(
        canvas,
        &snap.post,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        1.25,
        accent,
        if enabled { 34 } else { 10 },
        if enabled { 4 } else { 2 },
        if enabled { 85 } else { 35 },
        1.0 * dpx,
    );

    let mut curve = vg::Path::new();
    let mut fill = vg::Path::new();
    fill.move_to(f.ix, f.bottom);
    const PTS: usize = 64;
    for i in 0..PTS {
        let t = i as f32 / (PTS - 1) as f32;
        let freq_hz = 20.0 * 1000.0_f32.powf(t);
        let disp =
            evaluate_diopser_ripple(snap.eff_p, snap.diopser_stages_idx, snap.stack, freq_hz);
        let x = f.ix + t * f.iw;
        let y = (f.bottom - disp * f.ih * 0.92).clamp(f.iy + 2.0 * dpx, f.bottom);
        fill.line_to(x, y);
        if i == 0 {
            curve.move_to(x, y);
        } else {
            curve.line_to(x, y);
        }
    }
    fill.line_to(f.ix + f.iw, f.bottom);
    fill.close();

    paint_vertical_gradient_fill(
        canvas,
        &fill,
        f.ix,
        f.iy,
        f.bottom,
        accent,
        if enabled { 88 } else { 22 },
        if enabled { 10 } else { 4 },
    );
    let mut paint = vg::Paint::color(vg::Color::rgba(
        accent.0,
        accent.1,
        accent.2,
        if enabled { 235 } else { 105 },
    ));
    paint.set_line_width(1.6 * dpx);
    canvas.stroke_path(&curve, &paint);

    f.end(canvas, pal);
}

pub fn paint_tube_res_scope(
    canvas: &mut Canvas,
    bounds: BoundingBox,
    dpx: f32,
    snap: &FxSlotScopeSnapshot,
    pal: &ThemePalette,
) {
    let elapsed_s = scope_elapsed_secs();
    let enabled = snap.enabled;
    let f = ScopeFrame::begin(canvas, bounds, dpx, 4.0, 4.0, enabled, pal);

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

    let accent = scope_trace_rgb(fx_accent_rgb(FxType::TubeResonator), pal, enabled);
    paint_filled_waveform_trace(
        canvas,
        &snap.post,
        f.ix,
        f.iy,
        f.iw,
        f.ih,
        1.25,
        accent,
        if enabled { 30 } else { 10 },
        if enabled { 4 } else { 2 },
        if enabled { 80 } else { 32 },
        1.0 * dpx,
    );

    let eff_eq = [
        snap.eff_eq[0],
        snap.eff_eq[1],
        snap.eff_eq[2],
        snap.eff_p[3],
    ];
    let flt_on = snap.tube_res_filter_enabled;
    let lfo_hz = tube_res_lfo_rate_hz(eff_eq[1]);
    let mut lfo_phase =
        (elapsed_s * lfo_hz * std::f32::consts::TAU).rem_euclid(std::f32::consts::TAU);
    if snap.dirty_lfo {
        lfo_phase = (lfo_phase * 2.5).floor() / 2.5;
    }

    let mut comb_curve = vg::Path::new();
    let mut comb_fill = vg::Path::new();
    let mut bp_curve = vg::Path::new();
    comb_fill.move_to(f.ix, f.bottom);

    const PTS: usize = 96;
    for i in 0..PTS {
        let t = i as f32 / (PTS - 1) as f32;
        let freq_hz = 20.0 * 1000.0_f32.powf(t);
        let (mag, bp_env) =
            evaluate_tube_res_scope_response(snap.eff_p, eff_eq, flt_on, lfo_phase, freq_hz);
        let x = f.ix + t * f.iw;
        let y = (f.bottom - mag * f.ih * 0.90).clamp(f.iy + 2.0 * dpx, f.bottom);
        let y_bp = (f.bottom - bp_env * f.ih * 0.88).clamp(f.iy + 2.0 * dpx, f.bottom);
        comb_fill.line_to(x, y);
        if i == 0 {
            comb_curve.move_to(x, y);
            bp_curve.move_to(x, y_bp);
        } else {
            comb_curve.line_to(x, y);
            bp_curve.line_to(x, y_bp);
        }
    }
    comb_fill.line_to(f.ix + f.iw, f.bottom);
    comb_fill.close();

    if flt_on {
        let mut bp_paint = vg::Paint::color(vg::Color::rgba(
            accent.0,
            accent.1,
            accent.2,
            if enabled { 105 } else { 45 },
        ));
        bp_paint.set_line_width(1.0 * dpx);
        canvas.stroke_path(&bp_curve, &bp_paint);
    }

    paint_vertical_gradient_fill(
        canvas,
        &comb_fill,
        f.ix,
        f.iy,
        f.bottom,
        accent,
        if enabled { 86 } else { 22 },
        if enabled { 10 } else { 4 },
    );
    let mut paint = vg::Paint::color(vg::Color::rgba(
        accent.0,
        accent.1,
        accent.2,
        if enabled { 225 } else { 100 },
    ));
    paint.set_line_width(1.4 * dpx);
    canvas.stroke_path(&comb_curve, &paint);

    f.end(canvas, pal);
}
