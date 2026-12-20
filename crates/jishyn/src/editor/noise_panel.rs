//! Per-voice stereo Noise generator card (`NOISE`) below `OSC 4`.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::GuiContext;
use nih_plug_vizia::vizia::prelude::*;

use super::UiData;
use super::controls::{build_enum_dropdown, build_flex_knob_cell_mod_dim};
use super::mod_bar::ModUiState;
use super::tokens;
use super::widgets::LedToggleSwitch;
use crate::{JishynPluginParams, NoiseTypeParam};

const NOISE_TYPE_ITEMS: &[(&str, NoiseTypeParam)] = &[
    ("White", NoiseTypeParam::White),
    ("Pink", NoiseTypeParam::Pink),
    ("Brown", NoiseTypeParam::Brown),
];

#[inline]
pub(super) fn noise_is_enabled(p: &JishynPluginParams) -> bool {
    p.noise.enabled.value()
}

pub(super) fn build_noise_panel(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    let p_dim = params.clone();
    VStack::new(cx, move |cx| {
        let m_hdr = mod_ui.clone();
        let p_hdr = params.clone();
        let g_hdr = gui_context.clone();
        HStack::new(cx, move |cx| {
            LedToggleSwitch::new(cx, UiData::params, |p| &p.noise.enabled, "NOISE", "NOISE")
                .width(Pixels(tokens::DOCK_LED_W))
                .height(Pixels(tokens::HEADER_STRIP_H));

            super::mod_pill::ModSourcePill::new(
                cx,
                jishyn_dsp::ModMatrixSource::Noise,
                m_hdr.clone(),
            )
            .width(Pixels(tokens::MACRO_PILL_W))
            .height(Pixels(tokens::HEADER_STRIP_H));
            build_enum_dropdown(cx, p_hdr, g_hdr, |p| &p.noise.noise_type, NOISE_TYPE_ITEMS)
                .width(Stretch(1.0))
                .height(Pixels(tokens::HEADER_STRIP_H));
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::HEADER_STRIP_H));

        HStack::new(cx, |cx| {
            build_flex_knob_cell_mod_dim(
                cx,
                UiData::params,
                |p| &p.noise.color,
                "COLOR",
                true,
                tokens::KNOB_PANEL,
                ModDestination::NoiseColor,
                mod_ui.clone(),
                0,
                params.clone(),
                noise_is_enabled,
            );

            build_flex_knob_cell_mod_dim(
                cx,
                UiData::params,
                |p| &p.noise.level,
                "LEVEL",
                false,
                tokens::KNOB_PANEL,
                ModDestination::NoiseLevel,
                mod_ui,
                0,
                params,
                noise_is_enabled,
            );
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    })
    .class("hardware-module")
    .toggle_class(
        "module-disabled",
        UiData::mod_ui_rev.map(move |_| !noise_is_enabled(&p_dim)),
    )
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.))
    .height(Stretch(1.0));
}
