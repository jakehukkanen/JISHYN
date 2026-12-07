//! Standalone `J-Delay` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_ui::fx_units::{
    build_standalone_fx_shell, build_tabbed_fx_unit_body, create_standalone_fx_editor,
    standalone_default_state, EightKnobUnitParams, FxSubTabHost, StandaloneFxHeaderSpec,
    StandaloneFxUiData,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::ViziaState;

use crate::JDelayParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-DELAY",
    card_title: "DELAY",
    fx_type: FxType::Delay,
};

pub fn delay_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Delay)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Delay)
}

struct StandaloneSubTabHost {
    subtab: AtomicBool,
}

impl FxSubTabHost for StandaloneSubTabHost {
    fn is_subtab(&self) -> bool {
        self.subtab.load(Ordering::Relaxed)
    }
    fn set_subtab(&self, subtab: bool) {
        self.subtab.store(subtab, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
struct StandaloneDelayParams;

impl EightKnobUnitParams<JDelayParams> for StandaloneDelayParams {
    fn enabled<'a>(&self, p: &'a JDelayParams) -> &'a BoolParam {
        &p.enabled
    }
    fn param<'a>(&self, p: &'a JDelayParams, idx: usize) -> &'a FloatParam {
        match idx {
            0 => &p.time,
            1 => &p.feedback,
            2 => &p.mod_amt,
            3 => &p.mix,
            4 => &p.low_cut,
            5 => &p.high_cut,
            6 => &p.ping_pong,
            _ => &p.width,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_delay_ui(
    cx: &mut Context,
    params: Arc<JDelayParams>,
    _gui_context: Arc<dyn GuiContext>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    initial_tab: u8,
    persist_settings: bool,
) {
    let p_body = params.clone();
    let tab_host = Arc::new(StandaloneSubTabHost {
        subtab: AtomicBool::new(initial_tab > 0),
    });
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
            build_tabbed_fx_unit_body(
                cx,
                FxType::Delay,
                "EQ",
                [false; 4],
                StandaloneFxUiData::<JDelayParams>::params,
                StandaloneFxUiData::<JDelayParams>::ui_rev,
                p_body.clone(),
                StandaloneDelayParams,
                tab_host.clone(),
                None,
                FxSlotScopeSnapshot::default,
                tokens::KNOB_FX_UNIT_2X2,
            );
        },
    );
}

pub fn create(
    params: Arc<JDelayParams>,
    editor_state: Arc<ViziaState>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_delay_ui(
            cx,
            params.clone(),
            gui_context,
            pal,
            scale_pct,
            0,
            true,
        );
    })
}
