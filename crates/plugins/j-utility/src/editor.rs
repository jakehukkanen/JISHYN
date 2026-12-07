//! Standalone `J-Utility` Vizia editor built directly on `jishyn-ui` primitives and shared `Utility` FX Unit view.

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_ui::fx_units::{
    build_standalone_fx_shell, build_utility_fx_unit_body, create_standalone_fx_editor,
    standalone_default_state, StandaloneFxHeaderSpec, StandaloneFxUiData, UtilityUnitParams,
};
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::ViziaState;

use crate::JUtilityParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-UTILITY",
    card_title: "UTILITY",
    fx_type: FxType::Utility,
};

pub fn utility_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Utility)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Utility)
}

#[derive(Clone, Copy)]
struct StandaloneUtilityParams;

impl UtilityUnitParams<JUtilityParams> for StandaloneUtilityParams {
    fn enabled<'a>(&self, p: &'a JUtilityParams) -> &'a BoolParam {
        &p.enabled
    }
    fn width<'a>(&self, p: &'a JUtilityParams) -> &'a FloatParam {
        &p.width
    }
    fn pan<'a>(&self, p: &'a JUtilityParams) -> &'a FloatParam {
        &p.pan
    }
    fn gain<'a>(&self, p: &'a JUtilityParams) -> &'a FloatParam {
        &p.gain
    }
    fn mix<'a>(&self, p: &'a JUtilityParams) -> &'a FloatParam {
        &p.mix
    }
    fn inv_l<'a>(&self, p: &'a JUtilityParams) -> &'a BoolParam {
        &p.inv_l
    }
    fn inv_r<'a>(&self, p: &'a JUtilityParams) -> &'a BoolParam {
        &p.inv_r
    }
}

/// Builds the full `J-Utility` editor view tree on `cx` (shared between live DAW window and PNG preview harness).
pub fn build_utility_ui(
    cx: &mut Context,
    params: Arc<JUtilityParams>,
    gui_context: Arc<dyn GuiContext>,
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
            build_utility_fx_unit_body(
                cx,
                StandaloneFxUiData::<JUtilityParams>::params,
                p_body.clone(),
                gui_context.clone(),
                StandaloneUtilityParams,
                None,
                tokens::KNOB_FX_UNIT_2X2,
            );
        },
    );
}

pub fn create(
    params: Arc<JUtilityParams>,
    editor_state: Arc<ViziaState>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_utility_ui(
            cx,
            params.clone(),
            gui_context,
            pal,
            scale_pct,
            true,
        );
    })
}
