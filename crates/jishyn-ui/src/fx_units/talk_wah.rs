//! Shared Talk-Wah FX Unit.
use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::bold_label;
use crate::scopes::{FxSlotScopeSnapshot, FxSlotVisualizer};
use crate::shell::ModUiHost;
use crate::tokens;
use crate::widgets::{KnobDimExt, RotaryKnob, ValueFormatter};

use super::{format_fx_slot_param_value, fx_slot_param_label};

pub trait TalkWahUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn param<'a>(&self, p: &'a Params, i: usize) -> &'a FloatParam;
    fn bright<'a>(&self, p: &'a Params) -> &'a BoolParam;
}
pub fn build_talk_wah_fx_unit_body<L, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    mod_targets: Option<([ModDestination; 6], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    Params: Send + Sync + 'static,
    U: TalkWahUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    let scope_h = tokens::fx_unit_scope_height(FxType::TalkWah);
    let defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::TalkWah);
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::TalkWah);

    let lens = params_lens.clone();
    let strip = params.clone();
    VStack::new(cx, move |cx| {
        FxSlotVisualizer::new(cx, scope_provider)
            .hoverable(false)
            .width(Stretch(1.))
            .height(Pixels(scope_h));
        HStack::new(cx, move |cx| {
            super::build_fx_toggle_btn(cx, lens, strip, gui_context, "BRIGHT", move |p| {
                unit_params.bright(p)
            });
        })
        .width(Stretch(1.))
        .height(Pixels(tokens::CONTROL_H));
        VStack::new(cx, move |cx| {
            for row in 0..2 {
                let lens = params_lens.clone();
                let params = params.clone();
                let targets = mod_targets.clone();
                HStack::new(cx, move |cx| {
                    for i in row * 3..row * 3 + 3 {
                        let eq = i >= 4;
                        let idx = i % 4;
                        let title = fx_slot_param_label(FxType::TalkWah, eq, false, 0, idx);
                        let formatter: ValueFormatter = Arc::new(move |norm, _| {
                            format_fx_slot_param_value(FxType::TalkWah, eq, 0, idx, norm)
                        });
                        let target = targets.as_ref().map(|(d, h, t)| (d[i], h.clone(), *t));
                        let lens = lens.clone();
                        let params = params.clone();
                        VStack::new(cx, move |cx| {
                            bold_label(cx, title, "knob-title")
                                .width(Stretch(1.))
                                .height(Pixels(tokens::KNOB_TITLE_H))
                                .child_space(Stretch(1.));
                            RotaryKnob::new_with_opt_mod_formatter(
                                cx,
                                lens,
                                move |p: &Arc<Params>| unit_params.param(p, i),
                                matches!(i, 3 | 4),
                                target,
                                Some(formatter),
                            )
                            .default_norm(Some(if eq { eq_defs[idx] } else { defs[idx] }))
                            .enabled_by(params, move |p| unit_params.enabled(p).value())
                            .width(Pixels(knob_sz))
                            .height(Pixels(knob_sz))
                            .left(Stretch(1.))
                            .right(Stretch(1.));
                        })
                        .class("knob-cell")
                        .width(Stretch(1.))
                        .height(Auto)
                        .row_between(Pixels(tokens::SPACE_XS));
                    }
                })
                .col_between(Pixels(0.))
                .child_left(Pixels(tokens::SPACE_SM))
                .child_right(Pixels(tokens::SPACE_SM))
                .width(Stretch(1.))
                .height(Pixels(tokens::FX_UNIT_KNOB_ROW_2X2_H));
            }
        })
        .class("fx-unit-2x2")
        .row_between(Pixels(tokens::SPACE_MD))
        .top(Pixels(tokens::FX_UNIT_2X2_TOP_PAD))
        .bottom(Pixels(tokens::FX_UNIT_2X2_BOTTOM_PAD))
        .width(Stretch(1.0))
        .height(Auto);
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talk_wah_labels_handle_unused_slots() {
        let label = |eq, idx| fx_slot_param_label(FxType::TalkWah, eq, false, 0, idx);
        assert_eq!(label(false, 3), "SHIFT");
        assert_eq!(label(false, 4), "--");
        assert_eq!(label(false, usize::MAX), "--");
        assert_eq!(label(true, 2), "--");
    }
}
