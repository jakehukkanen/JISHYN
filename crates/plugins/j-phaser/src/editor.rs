//! Standalone `J-Phaser` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use jishyn_dsp::mod_matrix::{FxScopeRing, FX_SCOPE_LEN};
use jishyn_dsp::FxType;
use jishyn_ui::fx_units::{
    build_phaser_fx_unit_body, build_standalone_fx_shell, create_standalone_fx_editor,
    standalone_default_state, FxSubTabHost, PhaserPolesParam, PhaserUnitParams,
    StandaloneFxHeaderSpec, StandaloneFxUiData,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, EnumParam, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::ViziaState;

use crate::JPhaserParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-PHASER",
    card_title: "PHASER",
    fx_type: FxType::Phaser,
};

pub fn phaser_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Phaser)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Phaser)
}

struct StandalonePhaserTabHost {
    subtab: AtomicBool,
}

impl FxSubTabHost for StandalonePhaserTabHost {
    fn is_subtab(&self) -> bool {
        self.subtab.load(Ordering::Relaxed)
    }
    fn set_subtab(&self, subtab: bool) {
        self.subtab.store(subtab, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
struct StandalonePhaserParams;

impl PhaserUnitParams<JPhaserParams> for StandalonePhaserParams {
    fn enabled<'a>(&self, p: &'a JPhaserParams) -> &'a BoolParam {
        &p.enabled
    }
    fn invert<'a>(&self, p: &'a JPhaserParams) -> &'a BoolParam {
        &p.invert
    }
    fn poles<'a>(&self, p: &'a JPhaserParams) -> &'a EnumParam<PhaserPolesParam> {
        &p.poles
    }
    fn param<'a>(&self, p: &'a JPhaserParams, idx: usize) -> &'a FloatParam {
        match idx {
            0 => &p.rate,
            1 => &p.depth,
            2 => &p.freq,
            3 => &p.mix,
            4 => &p.feedback,
            5 => &p.phase,
            6 => &p.low_cut,
            _ => &p.high_cut,
        }
    }
}

pub fn build_phaser_ui(
    cx: &mut Context,
    params: Arc<JPhaserParams>,
    gui_context: Arc<dyn GuiContext>,
    scope_ring: Arc<FxScopeRing>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    let p_body = params.clone();
    let tab_host = Arc::new(StandalonePhaserTabHost {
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
            build_phaser_fx_unit_body(
                cx,
                StandaloneFxUiData::<JPhaserParams>::params,
                StandaloneFxUiData::<JPhaserParams>::ui_rev,
                p_body.clone(),
                gui_context.clone(),
                StandalonePhaserParams,
                tab_host.clone(),
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::Phaser,
                        eff_p: [
                            p_scope.rate.value(),
                            p_scope.depth.value(),
                            p_scope.freq.value(),
                            p_scope.mix.value(),
                        ],
                        eff_eq: [
                            p_scope.feedback.value(),
                            p_scope.phase.value(),
                            p_scope.low_cut.value(),
                            p_scope.high_cut.value(),
                        ],
                        phaser_invert: p_scope.invert.value(),
                        phaser_poles_idx: p_scope.poles.value().to_index() as usize,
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
    params: Arc<JPhaserParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_phaser_ui(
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
