//! Per-source pan, pitch tracking and noise width.
use super::controls::{bold_label, build_flex_knob_cell_mod_dim, build_knob_cell};
use super::mod_bar::{ModUiState, bottom_tab_tag};
use super::noise_panel::noise_is_enabled;
use super::osc_panel::osc_enabled_fn;
use super::widgets::{LedToggleSwitch, LedToggleSwitchExt};
use super::{BottomTab, UiData, tokens};
use crate::JishynPluginParams;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;

pub(super) const SOURCES: [&str; 5] = ["OSC 1", "OSC 2", "OSC 3", "OSC 4", "NOISE"];

pub(super) fn build_voice_tab(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    mod_ui: Arc<ModUiState>,
) {
    let tag = bottom_tab_tag(BottomTab::VoiceEnv);
    VStack::new(cx, move |cx| {
        HStack::new(cx, move |cx| {
            for (idx, title) in SOURCES.into_iter().enumerate() {
                let noise = idx == 4;
                let enabled = if noise {
                    noise_is_enabled
                } else {
                    osc_enabled_fn(idx)
                };
                let p = params.clone();
                let u = mod_ui.clone();
                VStack::new(cx, move |cx| {
                    bold_label(cx, title, "module-title")
                        .width(Stretch(1.))
                        .height(Pixels(tokens::HEADER_STRIP_H))
                        .top(Pixels(0.0))
                        .bottom(Pixels(0.0))
                        .child_space(Stretch(1.));
                    build_flex_knob_cell_mod_dim(
                        cx,
                        UiData::params,
                        move |p| {
                            if noise {
                                &p.noise.pan
                            } else {
                                &p.oscs[idx].pan
                            }
                        },
                        "PAN",
                        true,
                        tokens::KNOB_PANEL,
                        if noise {
                            ModDestination::NoisePan
                        } else {
                            ModDestination::osc_pan(idx)
                        },
                        u.clone(),
                        tag,
                        p.clone(),
                        enabled,
                    );
                    let dim = p.clone();
                    let source = p.clone();
                    LedToggleSwitch::new(
                        cx,
                        UiData::params,
                        move |p| {
                            if noise {
                                &p.noise.keytrack
                            } else {
                                &p.oscs[idx].keytrack
                            }
                        },
                        "KEY TRACK",
                        "KEY TRACK",
                    )
                    .dimmed_when(move || !enabled(&source))
                    .width(Stretch(1.))
                    .height(Pixels(tokens::CONTROL_H))
                    .opacity(
                        UiData::mod_ui_rev.map(move |_| if enabled(&dim) { 1.0 } else { 0.45 }),
                    );
                    if noise {
                        build_flex_knob_cell_mod_dim(
                            cx,
                            UiData::params,
                            |p| &p.noise.stereo,
                            "STEREO",
                            false,
                            tokens::KNOB_PANEL,
                            ModDestination::NoiseStereo,
                            u,
                            tag,
                            p,
                            noise_is_enabled,
                        );
                    }
                })
                .row_between(Pixels(tokens::SPACE_LG))
                .child_top(Pixels(tokens::SPACE_MD))
                .child_bottom(Stretch(1.))
                .child_left(Pixels(tokens::SPACE_XS))
                .child_right(Pixels(tokens::SPACE_XS))
                .width(Stretch(1.))
                .height(Stretch(1.));
            }
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.))
        .height(Stretch(1.));
        Element::new(cx)
            .class("route-divider")
            .width(Stretch(1.))
            .height(Pixels(tokens::DIVIDER_H));
        HStack::new(cx, |cx| {
            for (idx, title) in ["F1 KT", "F2 KT"].into_iter().enumerate() {
                build_knob_cell(
                    cx,
                    UiData::params,
                    move |p| &p.filters[idx].keytrack,
                    title,
                    false,
                    tokens::KNOB_PANEL,
                    tokens::VOICE_FLT_KT_STRIP_CELL_W,
                );
            }
        })
        .col_between(Pixels(tokens::VOICE_FLT_KT_GAP))
        .child_left(Stretch(1.))
        .child_right(Stretch(1.))
        .child_top(Pixels(tokens::SPACE_SM))
        .child_bottom(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.))
        .height(Auto);
    })
    .class("hardware-module")
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.))
    .height(Stretch(1.));
}
