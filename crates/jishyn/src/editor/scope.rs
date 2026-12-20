//! Live single-cycle wavetable preview canvas (`WavetableScope`) plus re-exports
//! of shared scope primitives and `MasterMeter` from `jishyn-ui`.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::{EngineMode, OscPitchMode, WarpMode, Wavetable, WavetableBank};
use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::RawParamEvent;

pub(crate) use jishyn_ui::scopes::{
    MasterMeter, filter_db_to_raw_y, filter_freq_to_norm, paint_filter_freq_grid,
    paint_filter_response_curve, paint_scope_bg, paint_scope_border, scope_trace_rgb,
};

use super::UiData;
use super::mod_bar::ModUiState;
use super::theme;
use crate::{JishynPluginParams, OscPluginParams};

pub(crate) const PREVIEW_PTS: usize = 128;

/// Live single-cycle wavetable preview canvas per oscillator,
/// applying `Phase` and sequential 4-oscillator `WARP1 -> WARP2` simulation
/// (accurately reflecting self-FM, chained FM, and closed feedback loops).
pub struct WavetableScope {
    osc_idx: usize,
    bank: Arc<WavetableBank>,
    params: Arc<JishynPluginParams>,
    mod_ui: Arc<ModUiState>,
}

#[inline]
fn osc_preview_signature(osc: &OscPluginParams) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    mix(osc.enabled.value() as u64);
    mix(osc.wt_pos.modulated_normalized_value().to_bits() as u64);
    mix(osc.level.value().to_bits() as u64);
    mix(osc.wt_select.value() as u64);
    mix(osc.phase.value().to_bits() as u64);
    mix(osc.warp1_mode.value() as u64);
    mix(osc.warp1_amount.value().to_bits() as u64);
    mix(osc.warp2_mode.value() as u64);
    mix(osc.warp2_amount.value().to_bits() as u64);
    mix(osc.pitch.value().to_bits() as u64);
    mix(osc.coarse.value().to_bits() as u64);
    mix(osc.pitch_mode.value() as u64);
    mix(osc.ratio.value().to_bits() as u64);
    mix(osc.hz_offset.value().to_bits() as u64);
    h
}

pub(crate) struct ScopeOscSnapshot<'a> {
    pub wt: &'a Wavetable,
    pub wt_pos: f32,
    pub phase_offset: f32,
    pub freq_ratio: f32,
    pub warp1_mode: WarpMode,
    pub warp1_amount: f32,
    pub warp2_mode: WarpMode,
    pub warp2_amount: f32,
    pub enabled: bool,
}

/// Simulates all 4 oscillators sequentially (`OSC 0 -> 1 -> 2 -> 3`) over 1 warm-up cycle
/// plus 1 captured cycle (`PREVIEW_PTS` points), mirroring `voice/routing.rs`'s zero-latency
/// forward taps (`b < a`) and 1-step damped feedback taps (`b >= a`).
pub(crate) fn simulate_osc_cycle(
    snaps: &[ScopeOscSnapshot<'_>; 4],
    target_idx: usize,
) -> [f32; PREVIEW_PTS] {
    let mut pts = [0.0_f32; PREVIEW_PTS];
    let mut osc_out = [0.0_f32; 4];
    let mut prev_osc_out = [0.0_f32; 4];
    let mut fb_lp = [[0.0_f32; 2]; 4];

    // Use one repeatable, shared noise sample per preview point.
    let mut seed = 12345u32;
    for step in 0..(2 * PREVIEW_PTS) {
        let noise = jishyn_dsp::oscillator::xorshift32_next(&mut seed) * 2. - 1.;
        let base_p = step as f32 / PREVIEW_PTS as f32;
        for a in 0..4 {
            let s = &snaps[a];
            if !s.enabled && a != target_idx {
                osc_out[a] = 0.0;
                fb_lp[a] = [0.0; 2];
                continue;
            }
            let modes = [s.warp1_mode, s.warp2_mode];
            let mut cond_mods = [0.0_f32; 2];
            for slot in 0..2 {
                if modes[slot].uses_noise() {
                    cond_mods[slot] = noise;
                } else if let Some(b) = modes[slot].mod_source_osc_index() {
                    if b < a {
                        fb_lp[a][slot] = 0.0;
                        cond_mods[slot] = osc_out[b];
                    } else {
                        fb_lp[a][slot] += 0.5 * (prev_osc_out[b] - fb_lp[a][slot]);
                        if !fb_lp[a][slot].is_finite() {
                            fb_lp[a][slot] = 0.0;
                        }
                        cond_mods[slot] = fb_lp[a][slot].clamp(-2.0, 2.0);
                    }
                } else {
                    fb_lp[a][slot] = 0.0;
                }
            }

            let fm1 = if s.warp1_mode.is_fm() {
                cond_mods[0] * s.warp1_amount
            } else {
                0.0
            };
            let fm2 = if s.warp2_mode.is_fm() {
                cond_mods[1] * s.warp2_amount
            } else {
                0.0
            };

            let p = (base_p * s.freq_ratio + s.phase_offset).rem_euclid(1.0);
            let mut sig = jishyn_dsp::sample_with_dual_warp(
                s.wt,
                s.wt_pos,
                p,
                0.0,
                s.warp1_mode,
                s.warp1_amount,
                fm1,
                s.warp2_mode,
                s.warp2_amount,
                fm2,
                EngineMode::Vintage2007,
            );
            for (mode, amt, mod_sig) in [
                (s.warp1_mode, s.warp1_amount, cond_mods[0]),
                (s.warp2_mode, s.warp2_amount, cond_mods[1]),
            ] {
                if mode.is_rm() {
                    sig *= (1.0 - amt) + amt * mod_sig;
                } else if mode.is_shape() {
                    sig = jishyn_dsp::evaluate_osc_shape(mode, sig, amt);
                }
            }
            osc_out[a] = if sig.is_finite() { sig } else { 0.0 };
        }
        prev_osc_out = osc_out;
        if step >= PREVIEW_PTS {
            pts[step - PREVIEW_PTS] = osc_out[target_idx];
        }
    }
    pts
}

impl WavetableScope {
    pub fn new(
        cx: &mut Context,
        osc_idx: usize,
        bank: Arc<WavetableBank>,
        params: Arc<JishynPluginParams>,
        mod_ui: Arc<ModUiState>,
    ) -> Handle<'_, Self> {
        Self {
            osc_idx,
            bank,
            params,
            mod_ui,
        }
        .build(cx, move |cx| {
            // Hash all 4 oscillators so upstream edits in arbitrary multi-hop chains
            // (e.g. OSC 1 <- OSC 4 <- OSC 2) always trigger a redraw of this WT scope.
            let scope_lens = UiData::params.map(|p| {
                (
                    osc_preview_signature(&p.oscs[0]),
                    osc_preview_signature(&p.oscs[1]),
                    osc_preview_signature(&p.oscs[2]),
                    osc_preview_signature(&p.oscs[3]),
                    p.noise.enabled.value(),
                )
            });
            Binding::new(cx, scope_lens, |cx, _| {
                cx.needs_redraw();
                Element::new(cx).hoverable(false);
            });
        })
    }

    #[cfg(feature = "ui-inspector")]
    #[inline]
    pub(crate) fn inspector_osc_idx(&self) -> usize {
        self.osc_idx
    }
}

impl View for WavetableScope {
    fn element(&self) -> Option<&'static str> {
        Some("wavetable-scope")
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
        let radius = 4.0 * dpx;
        let enabled = self.params.oscs[self.osc_idx].enabled.value();

        let pal = theme::current_palette(cx);
        paint_scope_bg(canvas, bounds, radius, &pal, enabled);

        let mid_y = bounds.y + bounds.h * 0.5;
        let mut zero_line = vg::Path::new();
        zero_line.move_to(bounds.x + 3.0 * dpx, mid_y);
        zero_line.line_to(bounds.x + bounds.w - 3.0 * dpx, mid_y);
        let mut zero_paint = vg::Paint::color(if enabled {
            theme::vg_color(&pal.scope_grid, 180)
        } else {
            theme::vg_color(&pal.scope_grid, 90)
        });
        zero_paint.set_line_width(1.0 * dpx);
        canvas.stroke_path(&zero_line, &zero_paint);

        const C3_HZ: f32 = 261.625_58;
        let tel = &self.mod_ui.telemetry;
        let osc_hz: [f32; 4] = std::array::from_fn(|k| {
            let o = &self.params.oscs[k];
            match OscPitchMode::from(o.pitch_mode.value()) {
                OscPitchMode::Semitones => {
                    let st = o.pitch.value()
                        + tel.dest_offset(ModDestination::osc_pitch(k)) * 96.0
                        + o.coarse.value()
                        + tel.dest_offset(ModDestination::osc_coarse(k)) * 128.0;
                    C3_HZ * 2.0_f32.powf(st.clamp(-160.0, 160.0) / 12.0)
                }
                OscPitchMode::Ratio => {
                    let r = (o.ratio.value()
                        + tel.dest_offset(ModDestination::osc_ratio(k)) * 32.0)
                        .max(0.0);
                    (C3_HZ * r + o.hz_offset.value()).max(0.0)
                }
            }
        });
        let target_hz = osc_hz[self.osc_idx].max(1.0);

        let presets: [Option<jishyn_dsp::FactoryWavetable>; 4] =
            std::array::from_fn(|k| self.params.oscs[k].wt_select.value().factory_preset());
        let custom_guards: [Option<arc_swap::Guard<Arc<Wavetable>>>; 4] =
            std::array::from_fn(|k| {
                if presets[k].is_none() {
                    Some(self.bank.osc_tables[k].load())
                } else {
                    None
                }
            });

        let snaps: [ScopeOscSnapshot<'_>; 4] = std::array::from_fn(|k| {
            let o = &self.params.oscs[k];
            let wt: &Wavetable = match (presets[k], custom_guards[k].as_deref()) {
                (Some(preset), _) => self.bank.factory_table(preset),
                (None, Some(custom)) => custom,
                (None, None) => self
                    .bank
                    .factory_table(jishyn_dsp::FactoryWavetable::BasicShapes),
            };
            let wt_pos =
                (o.wt_pos.value() + tel.dest_offset(ModDestination::osc_wt_pos(k))).clamp(0.0, 1.0);
            let phase_offset = ((o.phase.value() / 360.0)
                + tel.dest_offset(ModDestination::osc_phase(k)))
            .rem_euclid(1.0);
            let preview_mode = |mode: WarpMode| {
                if mode.uses_noise() && !self.params.noise.enabled.value() {
                    WarpMode::None
                } else {
                    mode
                }
            };
            let warp1_mode = preview_mode(o.warp1_mode.value().into());
            let warp1_amount = (o.warp1_amount.value()
                + tel.dest_offset(ModDestination::osc_warp(k)))
            .clamp(0.0, 1.0);
            let warp2_mode = preview_mode(o.warp2_mode.value().into());
            let warp2_amount = (o.warp2_amount.value()
                + tel.dest_offset(ModDestination::osc_mod_depth(k)))
            .clamp(0.0, 1.0);
            let freq_ratio = if k == self.osc_idx {
                1.0
            } else {
                (osc_hz[k] / target_hz).clamp(0.0625, 16.0)
            };
            ScopeOscSnapshot {
                wt,
                wt_pos,
                phase_offset,
                freq_ratio,
                warp1_mode,
                warp1_amount,
                warp2_mode,
                warp2_amount,
                enabled: o.enabled.value(),
            }
        });

        let pts = simulate_osc_cycle(&snaps, self.osc_idx);

        let pad_x = 4.0 * dpx;
        let pad_y = 4.0 * dpx;
        let inner_w = (bounds.w - 2.0 * pad_x).max(1.0);
        let half_h = ((bounds.h - 2.0 * pad_y) * 0.45).max(1.0);

        let mut wave = vg::Path::new();
        for (i, &s) in pts.iter().enumerate() {
            let x = bounds.x + pad_x + (i as f32 / (PREVIEW_PTS - 1) as f32) * inner_w;
            let y = mid_y - s.clamp(-1.05, 1.05) * half_h;
            if i == 0 {
                wave.move_to(x, y);
            } else {
                wave.line_to(x, y);
            }
        }

        let mut wave_paint = vg::Paint::color(if enabled {
            theme::vg_color(&pal.scope_trace, 240)
        } else {
            theme::vg_color(&pal.text_dim, 95)
        });
        wave_paint.set_line_width(1.6 * dpx);
        canvas.stroke_path(&wave, &wave_paint);

        paint_scope_border(canvas, bounds, dpx, radius, &pal, enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jishyn_dsp::FactoryWavetable;

    fn sine_snap<'a>(wt: &'a Wavetable) -> ScopeOscSnapshot<'a> {
        ScopeOscSnapshot {
            wt,
            wt_pos: 0.33,
            phase_offset: 0.0,
            freq_ratio: 1.0,
            warp1_mode: WarpMode::None,
            warp1_amount: 0.0,
            warp2_mode: WarpMode::None,
            warp2_amount: 0.0,
            enabled: true,
        }
    }

    #[test]
    fn scope_sim_handles_self_fm_and_multihop_feedback_chains() {
        let bank = WavetableBank::new();
        let wt = bank.factory_table(FactoryWavetable::BasicShapes);

        let dry = [sine_snap(wt), sine_snap(wt), sine_snap(wt), sine_snap(wt)];
        let dry_pts = simulate_osc_cycle(&dry, 0);

        // Self-FM: OSC 1 -> OSC 1
        let mut self_fm = [sine_snap(wt), sine_snap(wt), sine_snap(wt), sine_snap(wt)];
        self_fm[0].warp1_mode = WarpMode::Fm1;
        self_fm[0].warp1_amount = 0.8;
        let self_fm_pts = simulate_osc_cycle(&self_fm, 0);

        let mut self_diff = 0.0_f32;
        for (a, b) in dry_pts.iter().zip(self_fm_pts.iter()) {
            assert!(b.is_finite());
            self_diff = self_diff.max((a - b).abs());
        }
        assert!(self_diff > 0.1, "self-FM must alter the preview waveform");

        // Multi-hop backward + forward chain: OSC 1 <- OSC 4 <- OSC 2
        let mut chain_base = [sine_snap(wt), sine_snap(wt), sine_snap(wt), sine_snap(wt)];
        chain_base[0].warp1_mode = WarpMode::Fm4;
        chain_base[0].warp1_amount = 0.6;
        let base_pts = simulate_osc_cycle(&chain_base, 0);

        let mut chain_full = [sine_snap(wt), sine_snap(wt), sine_snap(wt), sine_snap(wt)];
        chain_full[0].warp1_mode = WarpMode::Fm4;
        chain_full[0].warp1_amount = 0.6;
        chain_full[3].warp1_mode = WarpMode::Fm2;
        chain_full[3].warp1_amount = 0.7;
        chain_full[1].freq_ratio = 2.0;
        let full_pts = simulate_osc_cycle(&chain_full, 0);

        let mut chain_diff = 0.0_f32;
        for (a, b) in base_pts.iter().zip(full_pts.iter()) {
            assert!(b.is_finite());
            chain_diff = chain_diff.max((a - b).abs());
        }
        assert!(
            chain_diff > 0.05,
            "upstream OSC 2 -> OSC 4 FM must propagate into OSC 1 preview"
        );
    }
}
