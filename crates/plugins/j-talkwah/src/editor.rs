//! Standalone `J-TalkWah` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, FxScopeRing};
use jishyn_ui::fx_units::{
    StandaloneFxHeaderSpec, StandaloneFxUiData, TalkWahUnitParams, build_standalone_fx_shell,
    build_talk_wah_fx_unit_body, create_standalone_fx_editor, standalone_default_state,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::ViziaState;
use nih_plug_vizia::vizia::prelude::*;

use crate::JTalkWahParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-TALKWAH",
    card_title: "TALK-WAH",
    fx_type: FxType::TalkWah,
};

pub fn talkwah_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::TalkWah)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::TalkWah)
}

#[derive(Clone, Copy)]
struct StandaloneTalkWahParams;

impl TalkWahUnitParams<JTalkWahParams> for StandaloneTalkWahParams {
    fn enabled<'a>(&self, p: &'a JTalkWahParams) -> &'a BoolParam {
        &p.enabled
    }
    fn param<'a>(&self, p: &'a JTalkWahParams, i: usize) -> &'a FloatParam {
        [&p.mouth, &p.size, &p.mix, &p.shift, &p.peak, &p.drive][i]
    }
    fn bright<'a>(&self, p: &'a JTalkWahParams) -> &'a BoolParam {
        &p.bright
    }
}

pub fn build_talkwah_ui(
    cx: &mut Context,
    params: Arc<JTalkWahParams>,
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
            build_talk_wah_fx_unit_body(
                cx,
                StandaloneFxUiData::<JTalkWahParams>::params,
                p_body.clone(),
                gui_context.clone(),
                StandaloneTalkWahParams,
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let act = ring.read_snapshot(&mut pre, &mut post);
                    FxSlotScopeSnapshot {
                        enabled: p_scope.enabled.value(),
                        fx_type: FxType::TalkWah,
                        eff_p: [
                            p_scope.mouth.value(),
                            p_scope.size.value(),
                            p_scope.mix.value(),
                            p_scope.shift.value(),
                        ],
                        eff_eq: [p_scope.peak.value(), p_scope.drive.value(), 0., 0.],
                        talk_wah_bright: p_scope.bright.value(),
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
    params: Arc<JTalkWahParams>,
    editor_state: Arc<ViziaState>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_talkwah_ui(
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
