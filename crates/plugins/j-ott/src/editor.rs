//! Standalone `J-OTT` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, FxScopeRing};
use jishyn_ui::fx_units::{
    FxSubTabHost, OttUnitParams, StandaloneFxHeaderSpec, StandaloneFxUiData,
    build_ott_fx_unit_body, build_standalone_fx_shell, create_standalone_fx_editor,
    standalone_default_state,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::ViziaState;
use nih_plug_vizia::vizia::prelude::*;

use crate::JOttParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-OTT",
    card_title: "OTT",
    fx_type: FxType::Ott,
};

pub fn ott_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Ott)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Ott)
}

#[derive(Clone, Copy)]
struct StandaloneOttParams;

impl OttUnitParams<JOttParams> for StandaloneOttParams {
    fn enabled<'a>(&self, p: &'a JOttParams) -> &'a BoolParam {
        &p.enabled
    }
    fn param<'a>(&self, p: &'a JOttParams, idx: usize) -> &'a FloatParam {
        match idx {
            0 => &p.depth,
            1 => &p.time,
            2 => &p.in_gain,
            3 => &p.out_gain,
            4 => &p.upwd,
            5 => &p.dnwd,
            6 => &p.low_gain,
            7 => &p.mid_gain,
            8 => &p.high_gain,
            9 => &p.lookahead,
            _ => unreachable!("invalid OTT parameter index"),
        }
    }
}

struct StandaloneOttTabHost {
    subtab: AtomicBool,
}

impl FxSubTabHost for StandaloneOttTabHost {
    fn is_subtab(&self) -> bool {
        self.subtab.load(Ordering::Relaxed)
    }
    fn set_subtab(&self, subtab: bool) {
        self.subtab.store(subtab, Ordering::Relaxed);
    }
}

pub fn build_ott_ui(
    cx: &mut Context,
    params: Arc<JOttParams>,
    _gui_context: Arc<dyn GuiContext>,
    scope_ring: Arc<FxScopeRing>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    let p_body = params.clone();
    let tab_host = Arc::new(StandaloneOttTabHost {
        subtab: AtomicBool::new(false),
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
            build_ott_fx_unit_body(
                cx,
                StandaloneFxUiData::<JOttParams>::params,
                StandaloneFxUiData::<JOttParams>::ui_rev,
                p_body.clone(),
                StandaloneOttParams,
                tab_host.clone(),
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::Ott,
                        stack: p_scope.stack.value().clamp(1, 4) as u8,
                        eff_p: [
                            p_scope.depth.value(),
                            p_scope.time.value(),
                            p_scope.in_gain.value(),
                            p_scope.out_gain.value(),
                        ],
                        eff_eq: [
                            p_scope.upwd.value(),
                            p_scope.dnwd.value(),
                            p_scope.low_gain.value(),
                            p_scope.mid_gain.value(),
                        ],
                        pre,
                        post,
                        activity: act,
                        ott_band_deltas: ring.read_band_deltas(),
                        ..FxSlotScopeSnapshot::default()
                    }
                },
                tokens::KNOB_FX_UNIT_2X2,
            );
        },
    );
}

pub fn create(
    params: Arc<JOttParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_ott_ui(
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
