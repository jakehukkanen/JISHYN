//! Standalone `J-FreqShift` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, FxScopeRing};
use jishyn_ui::fx_units::{
    FreqShifterUnitParams, StandaloneFxHeaderSpec, StandaloneFxUiData,
    build_freq_shifter_fx_unit_body, build_standalone_fx_shell, create_standalone_fx_editor,
    standalone_default_state,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::ViziaState;
use nih_plug_vizia::vizia::prelude::*;

use crate::JFreqShiftParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-FREQSHIFT",
    card_title: "FREQ SHIFT",
    fx_type: FxType::FreqShifter,
};

pub fn freqshift_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::FreqShifter)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::FreqShifter)
}

#[derive(Clone, Copy)]
struct StandaloneFreqShiftParams;

impl FreqShifterUnitParams<JFreqShiftParams> for StandaloneFreqShiftParams {
    fn enabled<'a>(&self, p: &'a JFreqShiftParams) -> &'a BoolParam {
        &p.enabled
    }
    fn coarse<'a>(&self, p: &'a JFreqShiftParams) -> &'a FloatParam {
        &p.coarse
    }
    fn fine<'a>(&self, p: &'a JFreqShiftParams) -> &'a FloatParam {
        &p.fine
    }
    fn mix<'a>(&self, p: &'a JFreqShiftParams) -> &'a FloatParam {
        &p.mix
    }
    fn low_xover<'a>(&self, p: &'a JFreqShiftParams) -> &'a FloatParam {
        &p.low_xover
    }
    fn high_xover<'a>(&self, p: &'a JFreqShiftParams) -> &'a FloatParam {
        &p.high_xover
    }
    fn keytrack<'a>(&self, p: &'a JFreqShiftParams) -> &'a BoolParam {
        &p.keytrack
    }
    fn band_enabled<'a>(&self, p: &'a JFreqShiftParams, band: usize) -> &'a BoolParam {
        match band {
            0 => &p.band_low,
            1 => &p.band_mid,
            _ => &p.band_high,
        }
    }
}

pub fn build_freqshift_ui(
    cx: &mut Context,
    params: Arc<JFreqShiftParams>,
    gui_context: Arc<dyn GuiContext>,
    scope_ring: Arc<FxScopeRing>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    let p_body = params.clone();
    build_standalone_fx_shell(
        cx,
        HEADER_SPEC,
        params,
        |p| &p.enabled,
        Some(|p| &p.stack),
        initial_theme,
        initial_scale_pct,
        persist_settings,
        move |cx| {
            let p_scope = p_body.clone();
            let ring = scope_ring.clone();
            build_freq_shifter_fx_unit_body(
                cx,
                StandaloneFxUiData::<JFreqShiftParams>::params,
                p_body.clone(),
                gui_context.clone(),
                StandaloneFreqShiftParams,
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::FreqShifter,
                        eff_p: [
                            p_scope.coarse.value(),
                            p_scope.fine.value(),
                            p_scope.mix.value(),
                            p_scope.low_xover.value(),
                        ],
                        eff_eq: [p_scope.high_xover.value(), 0.0, 0.0, 0.0],
                        freq_shift_keytrack: p_scope.keytrack.value(),
                        freq_shift_bands: [
                            p_scope.band_low.value(),
                            p_scope.band_mid.value(),
                            p_scope.band_high.value(),
                        ],
                        pre,
                        post,
                        activity: act,
                        stack: p_scope.stack.value().clamp(1, 4) as u8,
                        ..FxSlotScopeSnapshot::default()
                    }
                },
                tokens::KNOB_FX_UNIT_2X2,
            );
        },
    );
}

pub fn create(
    params: Arc<JFreqShiftParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_freqshift_ui(
            cx,
            params.clone(),
            gui_context,
            scope_ring.clone(),
            pal,
            scale_pct,
            true,
        );
    })
}
