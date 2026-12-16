//! JISHYN adapter for `jishyn_ui::scopes` FX visualizers plus JISHYN-specific
//! `InsertTransferScope` and `MasterScope` views.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, FxScopeRing, ModDestination, ModUiTelemetry};
use jishyn_dsp::{InsertMode, evaluate_insert_curve};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::RawParamEvent;

pub(crate) use jishyn_ui::scopes::{FxSlotScopeSnapshot, MbBandScopeSnapshot};

use super::mod_bar::ModUiState;
use super::scope::{paint_scope_bg, paint_scope_border};
use super::theme;
use crate::JishynPluginParams;

/// Builds a snapshot of a JISHYN FX rack slot for `jishyn_ui::scopes::FxSlotVisualizer`.
pub(crate) fn slot_scope_snapshot(
    bus_idx: usize,
    slot_idx: usize,
    params: &JishynPluginParams,
    mod_ui: &ModUiState,
) -> FxSlotScopeSnapshot {
    let slot = &params.fx_bus_slots(bus_idx)[slot_idx];
    let tel = &mod_ui.telemetry;
    let mut pre = [0.0_f32; FX_SCOPE_LEN];
    let mut post = [0.0_f32; FX_SCOPE_LEN];
    let activity = tel
        .fx_scope(bus_idx, slot_idx)
        .read_snapshot(&mut pre, &mut post);

    let fx_type: jishyn_dsp::FxType = slot.fx_type.value().into();
    let eff_p = [
        (slot.p1.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 0)))
        .clamp(0.0, 1.0),
        (slot.p2.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 1)))
        .clamp(0.0, 1.0),
        if fx_type.is_lookahead_param(2) {
            slot.p3.value()
        } else {
            (slot.p3.value()
                + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 2)))
            .clamp(0.0, 1.0)
        },
        (slot.p4.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 3)))
        .clamp(0.0, 1.0),
    ];
    let eff_eq = [
        (slot.p5.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 4)))
        .clamp(0.0, 1.0),
        (slot.p6.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 5)))
        .clamp(0.0, 1.0),
        (slot.p7.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 6)))
        .clamp(0.0, 1.0),
        (slot.p8.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 7)))
        .clamp(0.0, 1.0),
    ];

    let (conv_has_ir, conv_ir_secs, conv_waveform) = if fx_type == jishyn_dsp::FxType::Convolution {
        let info = mod_ui
            .conv_bank
            .ui_info(bus_idx * jishyn_dsp::NUM_FX_SLOTS + slot_idx);
        (info.has_ir, info.duration_secs, info.waveform_env)
    } else {
        (false, 0.0, [0.0; jishyn_dsp::CONV_WAVEFORM_BINS])
    };

    FxSlotScopeSnapshot {
        enabled: slot.enabled.value(),
        fx_type,
        stack: slot.stack.value().clamp(1, 4) as u8,
        eff_p,
        eff_eq,
        filter_mode: slot.filter_mode.value().into(),
        filter_slope: slot.filter_slope.value().into(),
        diopser_stages_idx: slot.diopser_stages.value().to_index() as usize,
        sample_rate: params.scope_rate.get(),
        phaser_invert: slot.phaser_invert.value(),
        phaser_poles_idx: slot.phaser_poles.value().to_index() as usize,
        tube_res_filter_enabled: slot.tube_res_filter_enabled.value(),
        distortion_mode: slot.distortion_mode.value().into(),
        dirty_lfo: slot.tube_res_dirty_lfo.value(),
        mb_xover_p1: slot.p1.value(),
        mb_xover_p2: slot.p2.value(),
        mb_tab: mod_ui.fx_mb_tab(bus_idx, slot_idx),
        mb_bands: std::array::from_fn(|b| {
            let mb = &slot.mb_bands[b];
            let base = 4 + b * 4;
            let drv_off =
                tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, base));
            let lvl_off = tel.dest_offset(ModDestination::fx_bus_slot_param(
                bus_idx,
                slot_idx,
                base + 2,
            ));
            MbBandScopeSnapshot {
                enabled: mb.enabled.value(),
                solo: mb.solo.value(),
                drive: (mb.drive.value() + drv_off).clamp(0.0, 1.0),
                level: (mb.level.value() + lvl_off).clamp(0.0, 1.0),
            }
        }),
        pre,
        post,
        activity,
        ott_band_deltas: tel.fx_scope(bus_idx, slot_idx).read_band_deltas(),
        talk_wah_bright: slot.talk_wah_bright.value(),
        freq_shift_keytrack: slot.freq_shift_keytrack.value(),
        freq_shift_bands: [
            slot.freq_shift_low.value(),
            slot.freq_shift_mid.value(),
            slot.freq_shift_high.value(),
        ],
        conv_has_ir,
        conv_ir_secs,
        conv_waveform,
    }
}

#[inline]
fn read_ring_snapshot(ring: &FxScopeRing) -> ([f32; FX_SCOPE_LEN], [f32; FX_SCOPE_LEN], f32) {
    let mut pre = [0.0_f32; FX_SCOPE_LEN];
    let mut post = [0.0_f32; FX_SCOPE_LEN];
    let act = ring.read_snapshot(&mut pre, &mut post);
    (pre, post, act)
}

fn freq_shifter_scope_layout(drive: f32, mix: f32) -> (f32, f32, f32) {
    let shift_u = (drive.clamp(0.0, 1.0) - 0.5) * 2.0;
    let wet = mix.clamp(0.0, 1.0);
    (shift_u, wet, 1.0 - wet)
}

// Compress the displayed level count so the steps remain visible at scope size.
fn evaluate_bitcrush_scope_y(x_in: f32, drive: f32, mix: f32) -> f32 {
    let d = drive.clamp(0.0, 1.0);
    let m = mix.clamp(0.0, 1.0);
    let vis_levels = 2.0_f32.powf(4.2 - d * 3.2);
    let q = (x_in * vis_levels).round() / vis_levels;
    let amt = (d * 20.0).clamp(0.0, 1.0);
    let wet = x_in + (q - x_in) * amt;
    (x_in + (wet - x_in) * m).clamp(-1.0, 1.0)
}

/// Compact transfer-curve visualizer for each per-voice Insert Shaper card (`INS 1` / `INS 2`).
pub(super) struct InsertTransferScope {
    slot_idx: usize,
    params: Arc<JishynPluginParams>,
    accent_rgb: (u8, u8, u8),
}

impl InsertTransferScope {
    pub(super) fn new<'a>(
        cx: &'a mut Context,
        slot_idx: usize,
        params: Arc<JishynPluginParams>,
        accent_rgb: (u8, u8, u8),
    ) -> Handle<'a, Self> {
        Self {
            slot_idx,
            params,
            accent_rgb,
        }
        .build(cx, |_| {})
    }
}

impl View for InsertTransferScope {
    fn element(&self) -> Option<&'static str> {
        Some("insert-transfer-scope")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|raw_param_event, _| {
            if let RawParamEvent::ParametersChanged = raw_param_event {
                cx.needs_redraw();
            }
        });
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w <= 4.0 || bounds.h <= 4.0 {
            return;
        }
        let dpx = cx.scale_factor();
        let pal = theme::current_palette(cx);
        let ins = &self.params.routing.inserts[self.slot_idx];
        let enabled = ins.enabled.value();
        let radius = 3.5 * dpx;
        paint_scope_bg(canvas, bounds, radius, &pal, enabled);

        let pad_x = 5.0 * dpx;
        let pad_y = 4.0 * dpx;
        let ix = bounds.x + pad_x;
        let iy = bounds.y + pad_y;
        let iw = (bounds.w - 2.0 * pad_x).max(2.0);
        let ih = (bounds.h - 2.0 * pad_y).max(2.0);

        let mode: InsertMode = ins.mode.value().into();
        let mut ref_path = vg::Path::new();
        ref_path.move_to(ix, iy + ih * 0.5);
        ref_path.line_to(ix + iw, iy + ih * 0.5);
        ref_path.move_to(ix + iw * 0.5, iy);
        ref_path.line_to(ix + iw * 0.5, iy + ih);
        if mode != InsertMode::FreqShifter {
            ref_path.move_to(ix, iy + ih);
            ref_path.line_to(ix + iw, iy);
        }
        let mut ref_paint = vg::Paint::color(theme::vg_color(
            &pal.scope_grid,
            if enabled { 130 } else { 55 },
        ));
        ref_paint.set_line_width(1.0 * dpx);
        canvas.stroke_path(&ref_path, &ref_paint);

        let drive = ins.drive.value().clamp(0.0, 1.0);
        let mix = ins.mix.value().clamp(0.0, 1.0);
        let (cr, cg, cb) = jishyn_ui::scopes::scope_trace_rgb(self.accent_rgb, &pal, enabled);

        if mode == InsertMode::FreqShifter {
            let (shift_u, wet, dry) = freq_shifter_scope_layout(drive, mix);
            let cx = ix + iw * 0.5;
            let cy = iy + ih * 0.5;
            let marker = |canvas: &mut Canvas, x: f32, h: f32, color: vg::Color| {
                let mut line = vg::Path::new();
                line.move_to(x, cy - h);
                line.line_to(x, cy + h);
                let mut paint = vg::Paint::color(color);
                paint.set_line_width(1.8 * dpx);
                canvas.stroke_path(&line, &paint);
            };
            if dry > 0.01 {
                let alpha = ((if enabled { 200.0 } else { 85.0 }) * dry).round() as u8;
                marker(
                    canvas,
                    cx,
                    ih * (0.10 + 0.30 * dry),
                    theme::vg_color(&pal.text_muted, alpha),
                );
            }
            if wet > 0.005 {
                let bar_w = shift_u * (iw * 0.46);
                let ex = if bar_w.abs() > 0.5 {
                    let h = ih * (0.06 + 0.24 * wet);
                    let mut bar = vg::Path::new();
                    bar.rounded_rect(cx.min(cx + bar_w), cy - h, bar_w.abs(), 2.0 * h, 2.0 * dpx);
                    let alpha = ((if enabled { 115.0 } else { 40.0 }) * wet).round() as u8;
                    canvas.fill_path(&bar, &vg::Paint::color(vg::Color::rgba(cr, cg, cb, alpha)));
                    cx + bar_w
                } else {
                    cx
                };
                let alpha = ((if enabled { 240.0 } else { 100.0 }) * wet).round() as u8;
                marker(
                    canvas,
                    ex,
                    ih * (0.12 + 0.28 * wet),
                    vg::Color::rgba(cr, cg, cb, alpha),
                );
            }
            paint_scope_border(canvas, bounds, dpx, radius, &pal, enabled);
            return;
        }

        let mut xfer = vg::Path::new();
        const PTS: usize = 64;
        const CRUSH_PTS: usize = 256;
        let crush = mode == InsertMode::Bitcrush;
        let points = if crush { CRUSH_PTS } else { PTS };
        for i in 0..points {
            let t = i as f32 / (points - 1) as f32;
            let x_in = t * 2.0 - 1.0;
            let y_out = if crush {
                evaluate_bitcrush_scope_y(x_in, drive, mix)
            } else {
                let wet = evaluate_insert_curve(mode, x_in, drive);
                (x_in + (wet - x_in) * mix).clamp(-1.0, 1.0)
            };
            let px = ix + t * iw;
            let py = iy + (1.0 - (y_out * 0.5 + 0.5)) * ih;
            if i == 0 {
                xfer.move_to(px, py);
            } else {
                xfer.line_to(px, py);
            }
        }
        let mut xfer_paint =
            vg::Paint::color(vg::Color::rgba(cr, cg, cb, if enabled { 235 } else { 100 }));
        if crush {
            xfer_paint.set_line_join(vg::LineJoin::Miter);
        }
        xfer_paint.set_line_width(1.6 * dpx);
        canvas.stroke_path(&xfer, &xfer_paint);

        paint_scope_border(canvas, bounds, dpx, radius, &pal, enabled);
    }
}

/// Compact output/limiter scope in the header bar between `MASTER` and `MasterMeter`.
pub(super) struct MasterScope {
    params: Arc<JishynPluginParams>,
    telemetry: Arc<ModUiTelemetry>,
}

impl MasterScope {
    pub(super) fn new<'a>(
        cx: &'a mut Context,
        params: Arc<JishynPluginParams>,
        telemetry: Arc<ModUiTelemetry>,
    ) -> Handle<'a, Self> {
        Self { params, telemetry }.build(cx, |_| {})
    }
}

impl View for MasterScope {
    fn element(&self) -> Option<&'static str> {
        Some("master-scope")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|raw_param_event, _| {
            if let RawParamEvent::ParametersChanged = raw_param_event {
                cx.needs_redraw();
            }
        });
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w <= 4.0 || bounds.h <= 4.0 {
            return;
        }
        let dpx = cx.scale_factor();
        let pal = theme::current_palette(cx);
        let ceil_lin = if self.params.master_limiter.value() {
            0.988_553_1
        } else {
            1.0
        };
        let (pre, post, gr_act) = read_ring_snapshot(&self.telemetry.master_scope);
        jishyn_ui::scopes::paint_clipper_waveform(
            canvas, bounds, dpx, &pre, &post, gr_act, ceil_lin, 1.25, true, &pal,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freq_shifter_scope_layout_keeps_shift_and_mix_orthogonal() {
        for mix in [0.0, 0.5, 1.0] {
            assert_eq!(freq_shifter_scope_layout(0.75, mix), (0.5, mix, 1.0 - mix));
        }
        assert_eq!(freq_shifter_scope_layout(0.5, 1.0), (0.0, 1.0, 0.0));
    }

    #[test]
    fn bitcrush_scope_y_has_visible_steps_and_respects_mix() {
        for drive in [0.5, 1.0] {
            let mut levels = Vec::new();
            for i in 0..256 {
                let x = i as f32 / 255.0 * 2.0 - 1.0;
                assert_eq!(evaluate_bitcrush_scope_y(x, 0.0, 1.0), x);
                assert_eq!(evaluate_bitcrush_scope_y(x, 1.0, 0.0), x);
                levels.push(evaluate_bitcrush_scope_y(x, drive, 1.0));
            }
            levels.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            assert!((4..=16).contains(&levels.len()));
        }
    }
}
