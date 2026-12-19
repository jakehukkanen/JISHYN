//! `MODSEQ` bottom drawer: 8 hybrid 32-step (`MODSEQ` 2×16) / freeform breakpoint (`LFO`) modulators
//! (`MSEQ 1`–`MSEQ 8`) and 8 envelopes (`ENV 1`–`ENV 8`).

pub(super) mod bottom_bars;
mod curve_canvas;
mod mseg_canvas;
mod palette;

use std::sync::Arc;

use nih_plug::prelude::{GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;

use self::curve_canvas::ModSeqCurveCanvas;
use super::controls::{self, bold_label};
use super::mod_bar::ModUiState;
use super::{UiData, UiEvent, tokens};
use crate::presets::ModCurvePresetKind::{self, Lfo, ModSeq};
use crate::{JishynPluginParams, ModSeqModeParam, ModSeqSyncParam};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModSeqSubTab {
    MSeq(usize),
    Env(usize),
}

impl Data for ModSeqSubTab {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

pub(in super::super) fn build_modseq_tab(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    VStack::new(cx, move |cx| {
        let params_body = params.clone();
        let gui_ctx_body = gui_context.clone();
        let mod_ui_body = mod_ui.clone();
        Binding::new(cx, UiData::modseq_subtab, move |cx, sub| {
            let p_sub = params_body.clone();
            let g_sub = gui_ctx_body.clone();
            let m_sub = mod_ui_body.clone();
            match sub.get(cx) {
                ModSeqSubTab::MSeq(seq_idx) => {
                    VStack::new(cx, move |cx| {
                        HStack::new(cx, |cx| {
                            super::controls::bold_label(
                                cx,
                                [
                                    "MSEQ 1", "MSEQ 2", "MSEQ 3", "MSEQ 4", "MSEQ 5", "MSEQ 6",
                                    "MSEQ 7", "MSEQ 8",
                                ][seq_idx],
                                "module-title",
                            )
                            .width(Pixels(tokens::MODSEQ_TITLE_W))
                            .height(Pixels(tokens::HEADER_STRIP_H))
                            .child_space(Stretch(1.));
                            build_preset_bar(cx, seq_idx);
                            build_modseq_mode_strip(cx, seq_idx, &p_sub, &g_sub, &m_sub);
                        })
                        .col_between(Pixels(tokens::SPACE_SM))
                        .width(Stretch(1.))
                        .height(Pixels(tokens::HEADER_STRIP_H));
                        ModSeqCurveCanvas::new(cx, seq_idx, p_sub.clone(), m_sub.clone())
                            .width(Stretch(1.0))
                            .height(Stretch(1.0));

                        let p_bot = p_sub.clone();
                        let g_bot = g_sub.clone();
                        let u_bot = m_sub.clone();
                        HStack::new(
                            cx,
                            ParamWidgetBase::build_view(
                                UiData::params,
                                move |pr| &pr.modseqs[seq_idx].mode,
                                move |cx, param_data| {
                                    let is_mseg = param_data.make_lens(|pr| {
                                        pr.unmodulated_plain_value() == ModSeqModeParam::Mseg
                                    });
                                    let p_m = p_bot.clone();
                                    let g_m = g_bot.clone();
                                    let u_m = u_bot.clone();
                                    Binding::new(cx, is_mseg, move |cx, m| {
                                        if !m.get(cx) {
                                            bottom_bars::build_performer_bottom_bar(
                                                cx,
                                                seq_idx,
                                                p_m.clone(),
                                                g_m.clone(),
                                                u_m.clone(),
                                            );
                                        } else {
                                            bottom_bars::build_lfo_bottom_bar(
                                                cx,
                                                seq_idx,
                                                p_m.clone(),
                                                g_m.clone(),
                                                u_m.clone(),
                                            );
                                        }
                                    });
                                },
                            ),
                        )
                        .width(Stretch(1.0))
                        .height(Auto);
                    })
                    .row_between(Pixels(tokens::SPACE_SM))
                    .width(Stretch(1.0))
                    .height(Stretch(1.0));
                }
                ModSeqSubTab::Env(env_idx) => {
                    bottom_bars::build_env_tab(cx, env_idx, p_sub, m_sub);
                }
            }
        });
    })
    .class("hardware-module")
    .class("drawer-module")
    .row_between(Pixels(2.0))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

fn build_preset_bar(cx: &mut Context, slot: usize) {
    HStack::new(
        cx,
        ParamWidgetBase::build_view(
            UiData::params,
            move |p| &p.modseqs[slot].mode,
            move |cx, data| {
                let is_lfo =
                    data.make_lens(|p| p.unmodulated_plain_value() == ModSeqModeParam::Mseg);
                Binding::new(cx, is_lfo, move |cx, mode| {
                    let kind = if mode.get(cx) { Lfo } else { ModSeq };
                    let _dropdown = Dropdown::new(
                        cx,
                        move |cx| {
                            HStack::new(cx, move |cx| match kind {
                                ModSeq => controls::build_dropdown_trigger_labels(
                                    cx,
                                    UiData::modseq_preset_names
                                        .map(move |names| names[slot].clone()),
                                ),
                                Lfo => controls::build_dropdown_trigger_labels(
                                    cx,
                                    UiData::lfo_preset_names.map(move |names| names[slot].clone()),
                                ),
                            })
                            .width(Stretch(1.0))
                            .height(Stretch(1.0))
                            .child_top(Pixels(0.0))
                            .child_bottom(Pixels(0.0))
                            .overflow(Overflow::Hidden)
                        },
                        move |cx| match kind {
                            ModSeq => {
                                Binding::new(cx, UiData::modseq_presets_rev, move |cx, _| {
                                    build_preset_menu(cx, slot, kind)
                                });
                            }
                            Lfo => {
                                Binding::new(cx, UiData::lfo_presets_rev, move |cx, _| {
                                    build_preset_menu(cx, slot, kind)
                                });
                            }
                        },
                    )
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
                    #[cfg(feature = "ui-inspector")]
                    let _ = _dropdown.name("modseq_preset_dropdown");

                    for (label, _id, event) in [
                        (
                            "SAVE",
                            "modseq_preset_save_btn",
                            UiEvent::SaveModCurvePreset as fn(usize, ModCurvePresetKind) -> UiEvent,
                        ),
                        (
                            "LOAD",
                            "modseq_preset_load_btn",
                            UiEvent::LoadModCurvePresetDialog,
                        ),
                    ] {
                        let _button = Button::new(
                            cx,
                            move |cx| cx.emit(event(slot, kind)),
                            move |cx| bold_label(cx, label, "preset-btn-label").hoverable(false),
                        )
                        .class("preset-btn")
                        .width(Pixels(tokens::MODSEQ_PRESET_BUTTON_W))
                        .height(Pixels(tokens::CONTROL_H));
                        #[cfg(feature = "ui-inspector")]
                        let _ = _button.name(_id);
                    }
                });
            },
        ),
    )
    .width(Stretch(1.0))
    .height(Pixels(tokens::CONTROL_H))
    .col_between(Pixels(tokens::SPACE_XS));
}

fn build_preset_menu(cx: &mut Context, slot: usize, kind: ModCurvePresetKind) {
    let (tree, expanded) = match kind {
        ModSeq => (
            UiData::cached_modseq_presets_tree.get(cx),
            UiData::expanded_modseq_preset_folder.get(cx),
        ),
        Lfo => (
            UiData::cached_lfo_presets_tree.get(cx),
            UiData::expanded_lfo_preset_folder.get(cx),
        ),
    };
    if tree.0.root_files.is_empty() && tree.0.folders.is_empty() {
        bold_label(cx, "No saved presets", "dropdown-item");
        bold_label(cx, "Load from File...", "dropdown-action-item").on_press(move |cx| {
            cx.emit(PopupEvent::Close);
            cx.emit(UiEvent::LoadModCurvePresetDialog(slot, kind));
        });
        return;
    }
    controls::build_directory_tree_items(
        cx,
        (*tree.0).clone(),
        expanded,
        move |cx, folder| {
            cx.emit(match kind {
                ModSeq => UiEvent::OpenModSeqPresetFolder(folder.to_owned()),
                Lfo => UiEvent::OpenLfoPresetFolder(folder.to_owned()),
            })
        },
        move |cx, folder| {
            cx.emit(match kind {
                ModSeq => UiEvent::ToggleModSeqPresetFolder(folder.to_owned()),
                Lfo => UiEvent::ToggleLfoPresetFolder(folder.to_owned()),
            })
        },
        move |cx, entry| {
            cx.emit(UiEvent::LoadModCurvePresetPath(
                slot,
                kind,
                entry.path.clone(),
                entry.name.clone(),
            ));
            cx.emit(PopupEvent::Close);
        },
    );
}

fn build_modseq_mode_strip(
    cx: &mut Context,
    seq_idx: usize,
    params: &Arc<JishynPluginParams>,
    gui: &Arc<dyn GuiContext>,
    mod_ui: &Arc<ModUiState>,
) {
    HStack::new(cx, |cx| {
        for &(label, value) in &[
            ("MODSEQ", ModSeqModeParam::Performer),
            ("LFO", ModSeqModeParam::Mseg),
        ] {
            let p = params.clone();
            let g = gui.clone();
            let u = mod_ui.clone();
            let _mode_button = Button::new(
                cx,
                move |cx| {
                    let mode_param = &p.modseqs[seq_idx].mode;
                    let current = mode_param.value();
                    if value == current {
                        return;
                    }
                    let sync_param = &p.modseqs[seq_idx].sync_mode;
                    let setter = ParamSetter::new(g.as_ref());
                    match value {
                        ModSeqModeParam::Mseg => {
                            let cur_sync = sync_param.value();
                            u.stash_modseq_step_sync(seq_idx, cur_sync);
                            setter.begin_set_parameter(mode_param);
                            setter.set_parameter(mode_param, ModSeqModeParam::Mseg);
                            setter.end_set_parameter(mode_param);
                            if matches!(
                                cur_sync,
                                ModSeqSyncParam::StepRatio | ModSeqSyncParam::StepMs
                            ) {
                                setter.begin_set_parameter(sync_param);
                                setter.set_parameter(sync_param, ModSeqSyncParam::Free);
                                setter.end_set_parameter(sync_param);
                            }
                        }
                        ModSeqModeParam::Performer => {
                            setter.begin_set_parameter(mode_param);
                            setter.set_parameter(mode_param, ModSeqModeParam::Performer);
                            setter.end_set_parameter(mode_param);
                            if let Some(prev_sync) = u.take_saved_modseq_step_sync(seq_idx) {
                                setter.begin_set_parameter(sync_param);
                                setter.set_parameter(sync_param, prev_sync);
                                setter.end_set_parameter(sync_param);
                            }
                        }
                    }
                    cx.emit(UiEvent::ModUiChanged);
                },
                move |cx| super::controls::bold_label(cx, label, "tab-btn-label").hoverable(false),
            )
            .class("tab-btn")
            .class("route-choice")
            .checked(UiData::params.map(move |pr| pr.modseqs[seq_idx].mode.value() == value))
            .width(Stretch(1.))
            .height(Pixels(tokens::CONTROL_H));
            #[cfg(feature = "ui-inspector")]
            if value == ModSeqModeParam::Performer {
                let _ = _mode_button.name("performer_mode_btn");
            }
        }
    })
    .width(Pixels(tokens::MODSEQ_MODE_STRIP_W))
    .height(Pixels(tokens::CONTROL_H))
    .col_between(Pixels(tokens::SPACE_XS));
}
