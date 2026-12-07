//! Standalone `J-Chorus` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use jishyn_dsp::mod_matrix::{FxScopeRing, FX_SCOPE_LEN};
use jishyn_dsp::FxType;
use jishyn_ui::fx_units::{
    build_chorus_fx_unit_body, build_standalone_fx_shell, create_standalone_fx_editor,
    standalone_default_state, ChorusUnitParams, FxSubTabHost, StandaloneFxHeaderSpec,
    StandaloneFxUiData,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::ViziaState;

use crate::JChorusParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-CHORUS",
    card_title: "CHORUS",
    fx_type: FxType::Chorus,
};

pub fn chorus_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Chorus)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Chorus)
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
struct StandaloneChorusParams;

impl ChorusUnitParams<JChorusParams> for StandaloneChorusParams {
    fn enabled<'a>(&self, p: &'a JChorusParams) -> &'a BoolParam {
        &p.enabled
    }
    fn sync<'a>(&self, p: &'a JChorusParams) -> &'a BoolParam {
        &p.sync
    }
    fn param<'a>(&self, p: &'a JChorusParams, idx: usize) -> &'a FloatParam {
        match idx {
            0 => &p.rate,
            1 => &p.depth,
            2 => &p.delay1,
            3 => &p.mix,
            4 => &p.delay2,
            5 => &p.feedback,
            6 => &p.low_cut,
            _ => &p.high_cut,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_chorus_ui(
    cx: &mut Context,
    params: Arc<JChorusParams>,
    gui_context: Arc<dyn GuiContext>,
    scope_ring: Arc<FxScopeRing>,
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
            let p_scope = p_body.clone();
            let ring = scope_ring.clone();
            build_chorus_fx_unit_body(
                cx,
                StandaloneFxUiData::<JChorusParams>::params,
                StandaloneFxUiData::<JChorusParams>::ui_rev,
                p_body.clone(),
                gui_context.clone(),
                StandaloneChorusParams,
                tab_host.clone(),
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::Chorus,
                        eff_p: [
                            p_scope.rate.value(),
                            p_scope.depth.value(),
                            p_scope.delay1.value(),
                            p_scope.mix.value(),
                        ],
                        eff_eq: [
                            p_scope.delay2.value(),
                            p_scope.feedback.value(),
                            p_scope.low_cut.value(),
                            p_scope.high_cut.value(),
                        ],
                        chorus_sync: p_scope.sync.value(),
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
    params: Arc<JChorusParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_chorus_ui(
            cx,
            params.clone(),
            gui_context,
            scope_ring.clone(),
            pal,
            scale_pct,
            0,
            true,
        );
    })
}
