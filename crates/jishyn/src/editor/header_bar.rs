//! Top header bar: brand pill, view mode switcher, preset browser, UI scale, master volume & meter.

use std::sync::Arc;

use nih_plug_vizia::vizia::prelude::*;

use super::controls::{
    self, ArrowButton, ArrowDir, GearIcon, bold_label, build_dropdown_trigger_labels,
    build_header_knob_cell, build_ui_scale_dropdown,
};
use super::fx_scopes;
use super::mod_bar::ModUiState;
use super::scope;
use super::widgets::{LedToggleSwitch, RotaryKnob};
use super::{MainViewMode, UiData, UiEvent, tokens};
use jishyn_dsp::{ModDestination, WavetableBank};
use nih_plug::prelude::GuiContext;

pub(super) fn build_header_bar(
    cx: &mut Context,
    mod_ui: Arc<ModUiState>,
    bank: Arc<WavetableBank>,
    gui: Arc<dyn GuiContext>,
) {
    HStack::new(cx, move |cx| {
        HStack::new(cx, move |cx| {
            Element::new(cx).class("brand-pill");
            bold_label(cx, "JISHYN", "header-title");
        })
        .col_between(Pixels(6.0))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Auto);

        HStack::new(cx, |cx| {
            Button::new(
                cx,
                |cx| cx.emit(UiEvent::SelectViewMode(MainViewMode::Main)),
                |cx| bold_label(cx, "MAIN", "view-switch-label").hoverable(false),
            )
            .class("view-switch-btn")
            .checked(UiData::view_mode.map(|m| *m == MainViewMode::Main))
            .width(Pixels(48.0))
            .height(Pixels(24.0));

            Button::new(
                cx,
                |cx| cx.emit(UiEvent::SelectViewMode(MainViewMode::Matrix)),
                |cx| bold_label(cx, "MATRIX", "view-switch-label").hoverable(false),
            )
            .class("view-switch-btn")
            .checked(UiData::view_mode.map(|m| *m == MainViewMode::Matrix))
            .width(Pixels(56.0))
            .height(Pixels(24.0));

            let _settings = Button::new(
                cx,
                |cx| cx.emit(UiEvent::SelectViewMode(MainViewMode::Settings)),
                |cx| {
                    GearIcon::with_fixed_radius(cx, 0.32)
                        .class("view-switch-label")
                        .width(Stretch(1.0))
                        .height(Stretch(1.0))
                },
            )
            .class("view-switch-btn")
            .checked(UiData::view_mode.map(|m| *m == MainViewMode::Settings))
            .width(Pixels(36.0))
            .height(Pixels(24.0))
            .child_space(Pixels(0.0));
            #[cfg(feature = "ui-inspector")]
            let _ = _settings.name("view_settings_btn");
        })
        .class("view-switch-group")
        .col_between(Pixels(3.0))
        .width(Auto)
        .height(Pixels(30.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));

        // Preset management bar: < [Preset v] > INIT SAVE LOAD
        HStack::new(cx, |cx| {
            let prev_btn =
                ArrowButton::new(cx, |cx| cx.emit(UiEvent::StepPreset(-1)), ArrowDir::Left)
                    .class("preset-btn")
                    .class("preset-btn-label")
                    .width(Pixels(20.0))
                    .height(Pixels(22.0));
            #[cfg(feature = "ui-inspector")]
            let _ = prev_btn.name("preset_prev_btn");
            #[cfg(not(feature = "ui-inspector"))]
            let _ = prev_btn;

            let preset_dd = Dropdown::new(
                cx,
                move |cx| {
                    HStack::new(cx, move |cx| {
                        build_dropdown_trigger_labels(cx, UiData::current_preset_display_name);
                    })
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .child_top(Pixels(0.0))
                    .child_bottom(Pixels(0.0))
                    .overflow(Overflow::Hidden)
                },
                move |cx| {
                    Binding::new(cx, UiData::presets_dir_rev, move |cx, _| {
                        let tree = (*UiData::cached_presets_tree.get(cx).0).clone();
                        if tree.root_files.is_empty() && tree.folders.is_empty() {
                            bold_label(cx, "Set Presets Dir...", "dropdown-action-item").on_press(
                                |cx| {
                                    cx.emit(PopupEvent::Close);
                                    cx.emit(UiEvent::PickPresetsDir);
                                },
                            );
                        } else {
                            let expanded = UiData::expanded_preset_folder.get(cx);
                            controls::build_directory_tree_items(
                                cx,
                                tree,
                                expanded,
                                |cx, folder_path| {
                                    cx.emit(UiEvent::OpenPresetFolder(folder_path.to_string()));
                                },
                                |cx, folder_path| {
                                    cx.emit(UiEvent::TogglePresetFolder(folder_path.to_string()));
                                },
                                |cx, entry| {
                                    cx.emit(UiEvent::LoadPresetPath(
                                        entry.path.clone(),
                                        entry.name.clone(),
                                    ));
                                    cx.emit(PopupEvent::Close);
                                },
                            );
                        }
                    });
                },
            )
            .width(Pixels(160.0))
            .height(Pixels(22.0));
            #[cfg(feature = "ui-inspector")]
            let _ = preset_dd.name("preset_dropdown");
            #[cfg(not(feature = "ui-inspector"))]
            let _ = preset_dd;

            let next_btn =
                ArrowButton::new(cx, |cx| cx.emit(UiEvent::StepPreset(1)), ArrowDir::Right)
                    .class("preset-btn")
                    .class("preset-btn-label")
                    .width(Pixels(20.0))
                    .height(Pixels(22.0));
            #[cfg(feature = "ui-inspector")]
            let _ = next_btn.name("preset_next_btn");
            #[cfg(not(feature = "ui-inspector"))]
            let _ = next_btn;

            let init_btn = Button::new(
                cx,
                |cx| cx.emit(UiEvent::InitPatch),
                |cx| bold_label(cx, "INIT", "preset-btn-label").hoverable(false),
            )
            .class("preset-btn")
            .width(Pixels(36.0))
            .height(Pixels(22.0));
            #[cfg(feature = "ui-inspector")]
            let _ = init_btn.name("preset_init_btn");
            #[cfg(not(feature = "ui-inspector"))]
            let _ = init_btn;

            Button::new(
                cx,
                |cx| cx.emit(UiEvent::SavePatch),
                |cx| bold_label(cx, "SAVE", "preset-btn-label").hoverable(false),
            )
            .class("preset-btn")
            .width(Pixels(40.0))
            .height(Pixels(22.0));

            Button::new(
                cx,
                |cx| cx.emit(UiEvent::LoadPatchDialog),
                |cx| bold_label(cx, "LOAD", "preset-btn-label").hoverable(false),
            )
            .class("preset-btn")
            .width(Pixels(40.0))
            .height(Pixels(22.0));
        })
        .col_between(Pixels(3.0))
        .width(Auto)
        .height(Pixels(22.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));

        Element::new(cx).width(Stretch(1.0));

        let u = mod_ui.clone();
        HStack::new(cx, move |cx| {
            controls::build_bool_dropdown(
                cx,
                u.params.clone(),
                gui,
                |p| &p.mono_legato,
                "POLY",
                "MONO",
            )
            .width(Pixels(tokens::VOICE_COL_MPE_W))
            .height(Pixels(tokens::CONTROL_H));
            bold_label(cx, "GLIDE", "knob-title")
                .width(Auto)
                .height(Pixels(tokens::CONTROL_H))
                .child_space(Stretch(1.));
            RotaryKnob::new_with_mod(
                cx,
                UiData::params,
                |p| &p.glide_ms,
                false,
                ModDestination::GlideMs,
                u,
                0,
            )
            .width(Pixels(tokens::KNOB_HEADER))
            .height(Pixels(tokens::KNOB_HEADER));
            controls::build_flex_pill_cell(
                cx,
                UiData::params,
                |p| &p.pitch_bend_range,
                "PB RANGE",
                24,
            );
            LedToggleSwitch::new(cx, UiData::params, |p| &p.mpe_enabled, "MPE", "MPE")
                .width(Pixels(tokens::DOCK_LED_W))
                .height(Pixels(tokens::CONTROL_H));
            controls::build_flex_pill_cell(
                cx,
                UiData::params,
                |p| &p.mpe_pitch_bend_range,
                "MPE PB",
                96,
            );
        })
        .class("header-voicing")
        .child_left(Pixels(tokens::SPACE_SM))
        .child_right(Pixels(tokens::SPACE_SM))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.))
        .col_between(Pixels(tokens::SPACE_MD))
        .width(Pixels(tokens::HEADER_VOICING_W))
        .height(Pixels(tokens::KNOB_PANEL));
        let scopes = mod_ui.clone();
        Binding::new(cx, UiData::show_header_osc_scopes, move |cx, show| {
            if show.get(cx) {
                HStack::new(cx, |cx| {
                    for (idx, label) in ["1", "2", "3", "4"].into_iter().enumerate() {
                        ZStack::new(cx, |cx| {
                            scope::WavetableScope::new(
                                cx,
                                idx,
                                bank.clone(),
                                scopes.params.clone(),
                                scopes.clone(),
                            )
                            .width(Stretch(1.))
                            .height(Stretch(1.));
                            bold_label(cx, label, "mini-label")
                                .position_type(PositionType::SelfDirected)
                                .left(Pixels(tokens::SPACE_SM))
                                .top(Pixels(tokens::SPACE_XS))
                                .height(Pixels(tokens::KNOB_TITLE_H))
                                .width(Pixels(tokens::KNOB_TITLE_H))
                                .hoverable(false);
                        })
                        .width(Pixels(tokens::HEADER_SCOPE_W))
                        .height(Pixels(tokens::HEADER_SCOPE_H));
                    }
                })
                .width(Auto)
                .height(Pixels(tokens::HEADER_SCOPE_H))
                .col_between(Pixels(tokens::SPACE_XS));
            }
        });
        Element::new(cx).width(Stretch(1.));
        let mod_ui_hdr = mod_ui.clone();
        HStack::new(cx, move |cx| {
            build_ui_scale_dropdown(cx);

            build_header_knob_cell(cx, UiData::params, |p| &p.master_volume_db, "MASTER", false);

            fx_scopes::MasterScope::new(
                cx,
                mod_ui_hdr.params.clone(),
                mod_ui_hdr.telemetry.clone(),
            )
            .width(Pixels(64.0))
            .height(Pixels(34.0))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));

            scope::MasterMeter::new(cx, mod_ui_hdr.telemetry.clone())
                .width(Pixels(20.0))
                .height(Pixels(34.0))
                .top(Stretch(1.0))
                .bottom(Stretch(1.0));
        })
        .col_between(Pixels(8.0))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Auto)
        .height(Stretch(1.0));
    })
    .class("header-bar")
    .col_between(Pixels(10.0))
    .width(Stretch(1.0))
    .height(Pixels(tokens::HEADER_H))
    .child_left(Pixels(12.0))
    .child_right(Pixels(12.0))
    .child_top(Stretch(1.0))
    .child_bottom(Stretch(1.0));
}
