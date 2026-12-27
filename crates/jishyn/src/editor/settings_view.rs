//! Patch DSP, global display preferences and content directories.
use std::sync::Arc;

use super::controls::{bold_label, build_bool_dropdown, build_module_header};
use super::widgets::{LedToggleSwitch, ParamStepPill};
use super::{UiData, UiEvent};
use crate::JishynPluginParams;
use jishyn_ui::{
    controls::{build_segmented_tab_bar, build_theme_picker},
    tokens,
};
use nih_plug::prelude::GuiContext;
use nih_plug_vizia::vizia::prelude::*;

const CONTROL_W: f32 = 140.0;
const CONTROL_H: f32 = 24.0;
const DIR_H: f32 = 26.0;
const PATH_NOTE: &str = "Global paths saved to config.json. Default root: ~/Documents/JISHYN (Impulses also shared with J-Convolution).";

pub(super) fn build_settings_view(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
) {
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            settings_card(
                cx,
                "ENGINE & PATCH DSP",
                "Saved per-preset and with DAW project state.",
                false,
                |cx| engine_settings(cx, params, gui_context),
            );
            settings_card(
                cx,
                "INTERFACE & DISPLAY",
                "Global preferences saved to config.json.",
                false,
                display_settings,
            );
        })
        .col_between(Pixels(tokens::SPACE_LG))
        .width(Stretch(1.0))
        // Six engine rows plus the card header.
        .height(Pixels(350.0 + 48.0 + tokens::SPACE_LG));
        settings_card(cx, "FILE DIRECTORIES", PATH_NOTE, true, directory_settings);
    })
    .row_between(Pixels(tokens::SPACE_LG))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

fn engine_settings(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
) {
    build_setting_row(
        cx,
        "ENGINE QUALITY",
        "Dirty uses classic table lookup. Clean uses band-limited interpolation.",
        |cx| {
            build_bool_dropdown(cx, params, gui_context, |p| &p.hq_mode, "Dirty", "Clean")
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
    build_setting_row(
        cx,
        "NOISE / OSC MOD SMOOTH",
        "Smooth audio-rate Noise and OSC mod matrix signals, or run raw unsmoothed.",
        |cx| {
            LedToggleSwitch::new(cx, UiData::params, |p| &p.audio_mod_smooth, "RAW", "SMOOTH")
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
    build_setting_row(
        cx,
        "DC BLOCKER",
        "Remove DC offset at the master output with a 2.5 Hz high-pass filter.",
        |cx| {
            LedToggleSwitch::new(cx, UiData::params, |p| &p.dc_blocker, "OFF", "ON")
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
    build_setting_row(
        cx,
        "SAFETY LIMITER",
        "Catch output peaks above -0.1 dBFS without adding latency.",
        |cx| {
            LedToggleSwitch::new(cx, UiData::params, |p| &p.master_limiter, "OFF", "ON")
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
    build_setting_row(
        cx,
        "MODSEQ SWING (EXPERIMENTAL)",
        "Alternate step timing and preserve step tension when stamping.",
        |cx| {
            LedToggleSwitch::new(cx, UiData::params, |p| &p.modseq_swing, "OFF", "ON")
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
    build_setting_row(
        cx,
        "MPE PITCH BEND RANGE",
        "Per-note MPE pitch bend range in semitones (±1 to ±96 st).",
        |cx| {
            ParamStepPill::new(cx, UiData::params, |p| &p.mpe_pitch_bend_range, 96)
                .width(Stretch(1.0))
                .height(Stretch(1.0));
        },
    );
}

fn display_settings(cx: &mut Context) {
    build_setting_row(
        cx,
        "UI THEME",
        "Choose a built-in theme or a custom theme from your themes folder.",
        |cx| {
            build_theme_picker(cx)
                .width(Pixels(CONTROL_W))
                .height(Pixels(CONTROL_H));
        },
    );
    build_setting_row(
        cx,
        "OSCILLATOR WT SCOPE TAB",
        "Show the wavetable scope tab on each oscillator.",
        |cx| {
            segment(
                cx,
                UiData::show_osc_wt_tab,
                ["OFF", "ON"],
                UiEvent::SetOscWtTab,
                "settings_wt_tab_seg",
            );
        },
    );
    build_setting_row(
        cx,
        "HEADER OSC SCOPES",
        "Show compact wavetable scopes for OSC 1–4 in the top header bar.",
        |cx| {
            segment(
                cx,
                UiData::show_header_osc_scopes,
                ["OFF", "ON"],
                UiEvent::ToggleHeaderOscScopes,
                "settings_header_scopes_seg",
            );
        },
    );
    build_setting_row(
        cx,
        "FILTER DRIVE READOUT",
        "Display filter drive as a percentage or in decibels.",
        |cx| {
            segment(
                cx,
                UiData::filter_drive_db,
                ["%", "dB"],
                UiEvent::SetFilterDriveDb,
                "settings_filter_drive_seg",
            );
        },
    );
    build_setting_row(
        cx,
        "OSC WARP DRIVE READOUT",
        "Display oscillator warp drive as a percentage or in decibels.",
        |cx| {
            segment(
                cx,
                UiData::osc_warp_drive_db,
                ["%", "dB"],
                UiEvent::SetOscWarpDriveDb,
                "settings_osc_warp_seg",
            );
        },
    );
    build_setting_row(
        cx,
        "DEFAULT CURVE FLOOR",
        "Set the dB floor for new Comp FX Units.",
        |cx| {
            jishyn_ui::widgets::build_curve_floor_picker(
                cx,
                UiData::default_curve_floor_db,
                |cx, floor| cx.emit(UiEvent::SetCurveFloor(floor)),
            );
        },
    );
}

fn directory_settings(cx: &mut Context) {
    directory_row(
        cx,
        "PRESETS DIRECTORY",
        UiData::presets_dir_display,
        || UiEvent::PickPresetsDir,
        || UiEvent::ClearPresetsDir,
        "settings_clear_presets_btn",
    );
    directory_row(
        cx,
        "WAVETABLES DIRECTORY",
        UiData::wavetables_dir_display,
        || UiEvent::PickWavetablesDir,
        || UiEvent::ClearWavetablesDir,
        "settings_clear_wavetables_btn",
    );
    directory_row(
        cx,
        "IMPULSES DIRECTORY",
        UiData::impulses_dir_display,
        || UiEvent::PickImpulsesDir,
        || UiEvent::ClearImpulsesDir,
        "settings_clear_impulses_btn",
    );
    HStack::new(cx, |cx| {
        Element::new(cx).width(Stretch(1.0));
        action(
            cx,
            "Reset to Defaults",
            148.0,
            || UiEvent::ResetDefaultDirs,
            "settings_reset_dirs_btn",
        );
        action(
            cx,
            "Rescan Directories",
            148.0,
            || UiEvent::RescanDirectories,
            "settings_rescan_dirs_btn",
        );
    })
    .height(Pixels(28.0))
    .col_between(Pixels(tokens::SPACE_LG));
}

fn settings_card(
    cx: &mut Context,
    title: &'static str,
    note: &'static str,
    compact: bool,
    content: impl FnOnce(&mut Context),
) {
    let height = if compact { Auto } else { Stretch(1.0) };
    VStack::new(cx, |cx| {
        build_module_header(cx, title, 22.0);
        VStack::new(cx, |cx| {
            bold_label(cx, note, "setting-scope-note")
                .width(Stretch(1.0))
                .height(Pixels(16.0));
            content(cx);
        })
        .child_left(Pixels(12.0))
        .child_right(Pixels(12.0))
        .child_top(Pixels(10.0))
        .child_bottom(Pixels(10.0))
        .row_between(Pixels(if compact { 10.0 } else { tokens::SPACE_LG }))
        .width(Stretch(1.0))
        .height(height);
    })
    .class("hardware-module")
    .width(Stretch(1.0))
    .height(height);
}

fn build_setting_row(
    cx: &mut Context,
    title: &'static str,
    desc: &'static str,
    control: impl FnOnce(&mut Context),
) {
    HStack::new(cx, |cx| {
        VStack::new(cx, control)
            .width(Pixels(CONTROL_W))
            .height(Pixels(CONTROL_H))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));
        VStack::new(cx, |cx| {
            bold_label(cx, title, "setting-label")
                .width(Stretch(1.0))
                .height(Auto);
            bold_label(cx, desc, "setting-desc")
                .width(Stretch(1.0))
                .height(Auto);
        })
        .row_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Auto)
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));
    })
    .col_between(Pixels(12.0))
    .width(Stretch(1.0))
    .height(Pixels(48.0));
}

fn segment(
    cx: &mut Context,
    selected: impl Lens<Target = bool> + Clone,
    labels: [&'static str; 2],
    event: fn(bool) -> UiEvent,
    _name: &'static str,
) {
    let _bar = build_segmented_tab_bar(
        cx,
        &[false, true],
        selected,
        |on| labels[on as usize],
        move |cx, on| cx.emit(event(on)),
    )
    .width(Pixels(CONTROL_W))
    .height(Pixels(CONTROL_H));
    #[cfg(feature = "ui-inspector")]
    let _ = _bar.name(_name);
}

fn directory_row(
    cx: &mut Context,
    title: &'static str,
    path: impl Lens<Target = String> + Clone,
    browse: fn() -> UiEvent,
    clear: fn() -> UiEvent,
    name: &'static str,
) {
    HStack::new(cx, |cx| {
        bold_label(cx, title, "setting-label")
            .width(Pixels(152.0))
            .height(Pixels(DIR_H))
            .child_top(Stretch(1.0))
            .child_bottom(Stretch(1.0));
        bold_label(cx, path, "param-readout")
            .width(Stretch(1.0))
            .height(Pixels(DIR_H))
            .child_left(Pixels(tokens::SPACE_LG))
            .child_right(Pixels(tokens::SPACE_LG))
            .child_top(Stretch(1.0))
            .child_bottom(Stretch(1.0))
            .overflow(Overflow::Hidden);
        action(cx, "Browse...", 78.0, browse, "");
        action(cx, "Clear", 60.0, clear, name);
    })
    .col_between(Pixels(tokens::SPACE_LG))
    .width(Stretch(1.0))
    .height(Pixels(28.0));
}

fn action(
    cx: &mut Context,
    label: &'static str,
    width: f32,
    event: fn() -> UiEvent,
    _name: &'static str,
) {
    let _button = Button::new(
        cx,
        move |cx| cx.emit(event()),
        |cx| {
            bold_label(cx, label, "preset-btn-label")
                .width(Stretch(1.))
                .height(Stretch(1.))
                .child_space(Stretch(1.0))
                .hoverable(false)
        },
    )
    .class("directory-action")
    .width(Pixels(width))
    .height(Pixels(DIR_H));
    #[cfg(feature = "ui-inspector")]
    if !_name.is_empty() {
        let _ = _button.name(_name);
    }
}
