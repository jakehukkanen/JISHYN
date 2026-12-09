//! Oscillator strip (`OSC 1` - `OSC 4`) builder in canonical 3-tier tabbed layout
//! (`HEADER` / `PITCH STRIP` / `TABBED BODY [MAIN | UNI | optional WT]`).

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::WavetableBank;
use jishyn_ui::fx_units::format_osc_warp_value;
use nih_plug::prelude::{FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;

use super::controls::{
    bold_label, build_categorized_enum_dropdown, build_flex_knob_cell_mod_dim,
    build_flex_knob_cell_mod_dim_fmt, build_inline_pill_cell, build_inline_pill_cell_mod,
    build_pitch_tuning_group, build_ratio_tuning_row, build_wavetable_dropdown, step_wavetable,
    ArrowButton, ArrowDir, EnumDropdownCategory,
};
use super::mod_bar::ModUiState;
use super::scope::WavetableScope;
use super::tokens;
use super::widgets::LedToggleSwitch;
use super::{OscCardTab, UiData, UiEvent};
use crate::{
    JishynPluginParams, OscPluginParams, PitchModeParam, UnisonStackParam, WarpModeParam,
};

fn osc0_enabled(p: &JishynPluginParams) -> bool {
    p.oscs[0].enabled.value()
}
fn osc1_enabled(p: &JishynPluginParams) -> bool {
    p.oscs[1].enabled.value()
}
fn osc2_enabled(p: &JishynPluginParams) -> bool {
    p.oscs[2].enabled.value()
}
fn osc3_enabled(p: &JishynPluginParams) -> bool {
    p.oscs[3].enabled.value()
}

#[inline]
pub(super) fn osc_enabled_fn(osc_idx: usize) -> fn(&JishynPluginParams) -> bool {
    match osc_idx {
        0 => osc0_enabled,
        1 => osc1_enabled,
        2 => osc2_enabled,
        _ => osc3_enabled,
    }
}

fn osc0_uni_active(p: &JishynPluginParams) -> bool {
    p.oscs[0].enabled.value() && p.oscs[0].unison.value() > 1
}
fn osc1_uni_active(p: &JishynPluginParams) -> bool {
    p.oscs[1].enabled.value() && p.oscs[1].unison.value() > 1
}
fn osc2_uni_active(p: &JishynPluginParams) -> bool {
    p.oscs[2].enabled.value() && p.oscs[2].unison.value() > 1
}
fn osc3_uni_active(p: &JishynPluginParams) -> bool {
    p.oscs[3].enabled.value() && p.oscs[3].unison.value() > 1
}

#[inline]
fn osc_uni_active_fn(osc_idx: usize) -> fn(&JishynPluginParams) -> bool {
    match osc_idx {
        0 => osc0_uni_active,
        1 => osc1_uni_active,
        2 => osc2_uni_active,
        _ => osc3_uni_active,
    }
}

const WARP_ITEMS: &[(&str, WarpModeParam)] = &[
    ("Off", WarpModeParam::None),
    ("B-", WarpModeParam::BendMinus),
    ("B+", WarpModeParam::BendPlus),
    ("SP", WarpModeParam::Spectrum),
    ("FM 1", WarpModeParam::Fm1),
    ("FM 2", WarpModeParam::Fm2),
    ("FM 3", WarpModeParam::Fm3),
    ("FM 4", WarpModeParam::Fm4),
    ("RM 1", WarpModeParam::Rm1),
    ("RM 2", WarpModeParam::Rm2),
    ("RM 3", WarpModeParam::Rm3),
    ("RM 4", WarpModeParam::Rm4),
    ("Soft", WarpModeParam::SoftClip),
    ("Hard", WarpModeParam::HardClip),
    ("Tube", WarpModeParam::Tube),
    ("Diode", WarpModeParam::Diode),
    ("L-Fold", WarpModeParam::LinearFold),
    ("S-Fold", WarpModeParam::SineFold),
    ("Crush", WarpModeParam::Bitcrush),
];

const WARP_ROOT_ITEMS: &[(&str, WarpModeParam)] = &[("Off", WarpModeParam::None)];

const WARP_CATEGORIES: &[EnumDropdownCategory<WarpModeParam>] = &[
    EnumDropdownCategory {
        name: "Warp",
        items: &[
            ("Bend-", WarpModeParam::BendMinus),
            ("Bend+", WarpModeParam::BendPlus),
            ("Spectrum", WarpModeParam::Spectrum),
        ],
    },
    EnumDropdownCategory {
        name: "FM",
        items: &[
            ("FM 1", WarpModeParam::Fm1),
            ("FM 2", WarpModeParam::Fm2),
            ("FM 3", WarpModeParam::Fm3),
            ("FM 4", WarpModeParam::Fm4),
        ],
    },
    EnumDropdownCategory {
        name: "RM",
        items: &[
            ("RM 1", WarpModeParam::Rm1),
            ("RM 2", WarpModeParam::Rm2),
            ("RM 3", WarpModeParam::Rm3),
            ("RM 4", WarpModeParam::Rm4),
        ],
    },
    EnumDropdownCategory {
        name: "Shape",
        items: &[
            ("Soft Clip", WarpModeParam::SoftClip),
            ("Hard Clip", WarpModeParam::HardClip),
            ("Tube", WarpModeParam::Tube),
            ("Diode", WarpModeParam::Diode),
            ("Linear Fold", WarpModeParam::LinearFold),
            ("Sine Fold", WarpModeParam::SineFold),
            ("Bitcrush", WarpModeParam::Bitcrush),
        ],
    },
];

const UNI_STACK_ITEMS: &[(&str, UnisonStackParam)] = &[
    ("Linear", UnisonStackParam::Linear),
    ("Exp", UnisonStackParam::Exp),
    ("Center", UnisonStackParam::Center),
    ("Super", UnisonStackParam::Super),
    ("Octave", UnisonStackParam::Octave),
    ("Sub Oct", UnisonStackParam::SubOct),
    ("Power", UnisonStackParam::Power),
    ("Major", UnisonStackParam::Major),
    ("Minor", UnisonStackParam::Minor),
    ("Maj7", UnisonStackParam::Maj7),
    ("Min7", UnisonStackParam::Min7),
    ("Harmonic", UnisonStackParam::Harmonic),
    ("Odd Harm", UnisonStackParam::OddHarm),
];

const UNI_STACK_ROOT_ITEMS: &[(&str, UnisonStackParam)] = &[];

const UNI_STACK_CATEGORIES: &[EnumDropdownCategory<UnisonStackParam>] = &[
    EnumDropdownCategory {
        name: "Curves",
        items: &[
            ("Linear", UnisonStackParam::Linear),
            ("Exp", UnisonStackParam::Exp),
            ("Center", UnisonStackParam::Center),
            ("Super", UnisonStackParam::Super),
        ],
    },
    EnumDropdownCategory {
        name: "Chords",
        items: &[
            ("Octave", UnisonStackParam::Octave),
            ("Sub Oct", UnisonStackParam::SubOct),
            ("Power", UnisonStackParam::Power),
            ("Major", UnisonStackParam::Major),
            ("Minor", UnisonStackParam::Minor),
            ("Maj7", UnisonStackParam::Maj7),
            ("Min7", UnisonStackParam::Min7),
        ],
    },
    EnumDropdownCategory {
        name: "Harmonics",
        items: &[
            ("Harmonic", UnisonStackParam::Harmonic),
            ("Odd Harm", UnisonStackParam::OddHarm),
        ],
    },
];

#[inline]
fn get_osc(p: &Arc<JishynPluginParams>, idx: usize) -> &OscPluginParams {
    &p.oscs[idx]
}

pub(super) fn build_osc_panel(
    cx: &mut Context,
    osc_idx: usize,
    bank: Arc<WavetableBank>,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    let osc_label = match osc_idx {
        0 => "OSC 1",
        1 => "OSC 2",
        2 => "OSC 3",
        _ => "OSC 4",
    };

    let osc_check = osc_enabled_fn(osc_idx);
    let osc_uni_check = osc_uni_active_fn(osc_idx);
    let p_dim = params.clone();

    VStack::new(cx, move |cx| {
        // Row 1: Header (20 px) — [OSC n LED] [<] [Wavetable Dropdown] [>] [MAIN | UNI | (WT)]
        let p_hdr = params.clone();
        let g_hdr = gui_context.clone();
        let b_hdr = bank.clone();
        let m_hdr = mod_ui.clone();
        HStack::new(cx, move |cx| {
            LedToggleSwitch::new(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).enabled,
                osc_label,
                osc_label,
            )
            .width(Pixels(tokens::OSC_LED_W))
            .height(Pixels(tokens::HEADER_STRIP_H));

            let p_prev = p_hdr.clone();
            let g_prev = g_hdr.clone();
            let m_prev = m_hdr.clone();
            let b_prev = b_hdr.clone();
            ArrowButton::new(
                cx,
                move |_| step_wavetable(&p_prev, &g_prev, &m_prev, &b_prev, osc_idx, -1),
                ArrowDir::Left,
            )
            .class("wt-step-btn")
            .class("wt-step-label")
            .width(Pixels(tokens::STEP_BTN_W))
            .height(Pixels(tokens::HEADER_STRIP_H));

            build_wavetable_dropdown(
                cx,
                osc_idx,
                b_hdr.clone(),
                p_hdr.clone(),
                g_hdr.clone(),
                m_hdr.clone(),
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::HEADER_STRIP_H));

            let p_next = p_hdr.clone();
            let g_next = g_hdr;
            let m_next = m_hdr;
            let b_next = b_hdr;
            ArrowButton::new(
                cx,
                move |_| step_wavetable(&p_next, &g_next, &m_next, &b_next, osc_idx, 1),
                ArrowDir::Right,
            )
            .class("wt-step-btn")
            .class("wt-step-label")
            .width(Pixels(tokens::STEP_BTN_W))
            .height(Pixels(tokens::HEADER_STRIP_H));

            // Compact tab strip: [MAIN] [UNI (n)] + optional [WT]
            let p_tabs = p_hdr;
            Binding::new(cx, UiData::show_osc_wt_tab, move |cx, show_wt_lens| {
                let show_wt = show_wt_lens.get(cx);
                let p_uni_badge = p_tabs.clone();
                let strip_w = if show_wt { 106.0 } else { 76.0 };
                HStack::new(cx, move |cx| {
                    HStack::new(cx, |cx| {
                        bold_label(cx, "MAIN", "tab-btn-label")
                            .width(Auto)
                            .height(Auto)
                            .hoverable(false);
                    })
                    .class("tab-btn")
                    .checked(UiData::osc_tabs.map(move |tabs| tabs[osc_idx] == OscCardTab::Main))
                    .on_press(move |cx| cx.emit(UiEvent::SelectOscTab(osc_idx, OscCardTab::Main)))
                    .width(Pixels(36.0))
                    .height(Pixels(tokens::HEADER_STRIP_H));

                    HStack::new(cx, move |cx| {
                        let p_lbl = p_uni_badge.clone();
                        bold_label(
                            cx,
                            UiData::mod_ui_rev.map(move |_| {
                                let u = p_lbl.oscs[osc_idx].unison.value();
                                if u > 1 {
                                    format!("UNI {u}")
                                } else {
                                    "UNI".to_string()
                                }
                            }),
                            "tab-btn-label",
                        )
                        .width(Auto)
                        .height(Auto)
                        .hoverable(false);
                    })
                    .class("tab-btn")
                    .checked(UiData::osc_tabs.map(move |tabs| tabs[osc_idx] == OscCardTab::Uni))
                    .on_press(move |cx| cx.emit(UiEvent::SelectOscTab(osc_idx, OscCardTab::Uni)))
                    .width(Pixels(38.0))
                    .height(Pixels(tokens::HEADER_STRIP_H));

                    if show_wt {
                        HStack::new(cx, |cx| {
                            bold_label(cx, "WT", "tab-btn-label")
                                .width(Auto)
                                .height(Auto)
                                .hoverable(false);
                        })
                        .class("tab-btn")
                        .checked(UiData::osc_tabs.map(move |tabs| tabs[osc_idx] == OscCardTab::Wt))
                        .on_press(move |cx| cx.emit(UiEvent::SelectOscTab(osc_idx, OscCardTab::Wt)))
                        .width(Pixels(28.0))
                        .height(Pixels(tokens::HEADER_STRIP_H));
                    }
                })
                .col_between(Pixels(tokens::SPACE_XS))
                .width(Pixels(strip_w))
                .height(Pixels(tokens::HEADER_STRIP_H));
            });
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::HEADER_STRIP_H));

        // Row 2: Pure Pitch Strip (18 px) — [OCT | SEMI | FINE | CRS] or [RATIO | HZ]
        HStack::new(cx, {
            let p_row2 = params.clone();
            let u_row2 = mod_ui.clone();
            move |cx| {
                let p_mode = p_row2;
                let u_mode = u_row2;
                Binding::new(
                    cx,
                    UiData::mod_ui_rev.map(move |_| {
                        p_mode.oscs[osc_idx].pitch_mode.value() == PitchModeParam::Ratio
                    }),
                    move |cx, is_ratio_lens| {
                        let mod_cell = u_mode.clone();
                        if !is_ratio_lens.get(cx) {
                            HStack::new(cx, move |cx| {
                                build_pitch_tuning_group(
                                    cx,
                                    osc_idx,
                                    UiData::params,
                                    move |p| &get_osc(p, osc_idx).pitch,
                                    ModDestination::osc_pitch(osc_idx),
                                    mod_cell.clone(),
                                    0,
                                )
                                .width(Stretch(3.0))
                                .height(Stretch(1.0));

                                build_inline_pill_cell_mod(
                                    cx,
                                    UiData::params,
                                    move |p| &get_osc(p, osc_idx).coarse,
                                    "CRS",
                                    129,
                                    1.0,
                                    ModDestination::osc_coarse(osc_idx),
                                    mod_cell,
                                    0,
                                )
                                .class("stk-pill")
                                .height(Stretch(1.0));
                            })
                            .col_between(Pixels(tokens::SPACE_XS))
                            .width(Stretch(1.0))
                            .height(Stretch(1.0));
                        } else {
                            build_ratio_tuning_row(
                                cx,
                                osc_idx,
                                UiData::params,
                                move |p| &get_osc(p, osc_idx).ratio,
                                move |p| &get_osc(p, osc_idx).hz_offset,
                                ModDestination::osc_ratio(osc_idx),
                                ModDestination::osc_hz_offset(osc_idx),
                                mod_cell,
                                0,
                            );
                        }
                    },
                );
            }
        })
        .width(Stretch(1.0))
        .height(Pixels(tokens::PILL_H));

        // Row 3: Tabbed Body (~101 px) — MAIN | UNI | optional WT
        let p_body = params;
        let g_body = gui_context;
        let b_body = bank;
        let u_body = mod_ui;
        VStack::new(cx, move |cx| {
            let p_tab = p_body;
            let g_tab = g_body;
            let b_tab = b_body;
            let u_tab = u_body;
            Binding::new(
                cx,
                UiData::osc_tabs.map(move |tabs| tabs[osc_idx]),
                move |cx, tab_lens| match tab_lens.get(cx) {
                    OscCardTab::Main => {
                        let p_main = p_tab.clone();
                        let g_main = g_tab.clone();
                        let u_main = u_tab.clone();
                        build_osc_main_tab(cx, osc_idx, p_main, g_main, u_main, osc_check);
                    }
                    OscCardTab::Uni => {
                        let p_uni = p_tab.clone();
                        let g_uni = g_tab.clone();
                        let u_uni = u_tab.clone();
                        build_osc_uni_tab(cx, osc_idx, p_uni, g_uni, u_uni, osc_uni_check);
                    }
                    OscCardTab::Wt => {
                        WavetableScope::new(
                            cx,
                            osc_idx,
                            b_tab.clone(),
                            p_tab.clone(),
                            u_tab.clone(),
                        )
                        .width(Stretch(1.0))
                        .height(Stretch(1.0));
                    }
                },
            );
        })
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    })
    .class("hardware-module")
    .toggle_class(
        "module-disabled",
        UiData::mod_ui_rev.map(move |_| !osc_check(&p_dim)),
    )
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

fn build_osc_main_tab(
    cx: &mut Context,
    osc_idx: usize,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
    osc_check: fn(&JishynPluginParams) -> bool,
) {
    VStack::new(cx, move |cx| {
        let add_knob = |cx: &mut Context,
                        field: fn(&OscPluginParams) -> &FloatParam,
                        title: &'static str,
                        dest: ModDestination,
                        p_k: Arc<JishynPluginParams>,
                        ui_k: Arc<ModUiState>| {
            VStack::new(cx, move |cx| {
                build_flex_knob_cell_mod_dim(
                    cx,
                    UiData::params,
                    move |p| field(&p.oscs[osc_idx]),
                    title,
                    false,
                    tokens::KNOB_FX_UNIT_2X2,
                    dest,
                    ui_k,
                    0,
                    p_k,
                    osc_check,
                );
            })
            .width(Stretch(1.0))
            .height(Auto);
        };

        // Vertically center the 46 px knob row between the pitch strip (4 px above tab body)
        // and the 20 px bottom control row, while keeping the bottom row flush to the 4 px card padding.
        Element::new(cx)
            .width(Stretch(1.0))
            .height(Stretch(1.0))
            .hoverable(false);

        // Top row: 46 px knobs — WT POS | WARP1 | WARP2 | LEVEL
        let p_r1 = params.clone();
        let u_r1 = mod_ui.clone();
        let osc_warp_db_flag = cx
            .data::<UiData>()
            .map(|d| d.osc_warp_drive_db_flag.clone());
        HStack::new(cx, move |cx| {
            add_knob(
                cx,
                |o| &o.wt_pos,
                "WT POS",
                ModDestination::osc_wt_pos(osc_idx),
                p_r1.clone(),
                u_r1.clone(),
            );
            {
                let p_w1 = p_r1.clone();
                let p_w1_fmt = p_r1.clone();
                let u_w1 = u_r1.clone();
                let flag_w1 = osc_warp_db_flag.clone();
                VStack::new(cx, move |cx| {
                    build_flex_knob_cell_mod_dim_fmt(
                        cx,
                        UiData::params,
                        move |p| &p.oscs[osc_idx].warp1_amount,
                        "WARP1",
                        false,
                        tokens::KNOB_FX_UNIT_2X2,
                        ModDestination::osc_warp(osc_idx),
                        u_w1,
                        0,
                        p_w1,
                        osc_check,
                        Arc::new(move |norm, _off| {
                            let mode = p_w1_fmt.oscs[osc_idx].warp1_mode.value().into();
                            let use_db = flag_w1
                                .as_ref()
                                .is_some_and(|f| f.load(Ordering::Relaxed));
                            format_osc_warp_value(mode, norm, use_db)
                        }),
                    );
                })
                .width(Stretch(1.0))
                .height(Auto);
            }
            {
                let p_w2 = p_r1.clone();
                let p_w2_fmt = p_r1.clone();
                let u_w2 = u_r1.clone();
                let flag_w2 = osc_warp_db_flag;
                VStack::new(cx, move |cx| {
                    build_flex_knob_cell_mod_dim_fmt(
                        cx,
                        UiData::params,
                        move |p| &p.oscs[osc_idx].warp2_amount,
                        "WARP2",
                        false,
                        tokens::KNOB_FX_UNIT_2X2,
                        ModDestination::osc_mod_depth(osc_idx),
                        u_w2,
                        0,
                        p_w2,
                        osc_check,
                        Arc::new(move |norm, _off| {
                            let mode = p_w2_fmt.oscs[osc_idx].warp2_mode.value().into();
                            let use_db = flag_w2
                                .as_ref()
                                .is_some_and(|f| f.load(Ordering::Relaxed));
                            format_osc_warp_value(mode, norm, use_db)
                        }),
                    );
                })
                .width(Stretch(1.0))
                .height(Auto);
            }
            add_knob(
                cx,
                |o| &o.level,
                "LEVEL",
                ModDestination::osc_level(osc_idx),
                p_r1,
                u_r1,
            );
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Auto);

        Element::new(cx)
            .width(Stretch(1.0))
            .height(Stretch(1.0))
            .hoverable(false);
        Element::new(cx)
            .width(Stretch(1.0))
            .height(Pixels(tokens::SPACE_SM))
            .hoverable(false);

        // Bottom row (20 px): [RETRIG] | [WARP1 dd] | [WARP2 dd] | [PHS]
        HStack::new(cx, move |cx| {
            LedToggleSwitch::new(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).retrig,
                "RETRIG",
                "RETRIG",
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));

            build_categorized_enum_dropdown(
                cx,
                params.clone(),
                gui_context.clone(),
                move |p| &get_osc(p, osc_idx).warp1_mode,
                WARP_ITEMS,
                WARP_ROOT_ITEMS,
                WARP_CATEGORIES,
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));

            build_categorized_enum_dropdown(
                cx,
                params,
                gui_context,
                move |p| &get_osc(p, osc_idx).warp2_mode,
                WARP_ITEMS,
                WARP_ROOT_ITEMS,
                WARP_CATEGORIES,
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));

            build_inline_pill_cell_mod(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).phase,
                "PHS",
                360,
                1.0,
                ModDestination::osc_phase(osc_idx),
                mod_ui,
                0,
            )
            .class("stk-pill")
            .height(Pixels(tokens::CONTROL_H));
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));
    })
    .row_between(Pixels(0.0))
    .child_top(Pixels(0.0))
    .child_bottom(Pixels(0.0))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

fn build_osc_uni_tab(
    cx: &mut Context,
    osc_idx: usize,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
    osc_uni_check: fn(&JishynPluginParams) -> bool,
) {
    VStack::new(cx, move |cx| {
        let add_knob = |cx: &mut Context,
                        field: fn(&OscPluginParams) -> &FloatParam,
                        title: &'static str,
                        dest: ModDestination,
                        p_k: Arc<JishynPluginParams>,
                        ui_k: Arc<ModUiState>| {
            VStack::new(cx, move |cx| {
                build_flex_knob_cell_mod_dim(
                    cx,
                    UiData::params,
                    move |p| field(&p.oscs[osc_idx]),
                    title,
                    false,
                    tokens::KNOB_FX_UNIT_2X2,
                    dest,
                    ui_k,
                    0,
                    p_k,
                    osc_uni_check,
                );
            })
            .width(Stretch(1.0))
            .height(Auto);
        };

        // Vertically center the 46 px knob row between the pitch strip (4 px above tab body)
        // and the 20 px bottom strip, while keeping the bottom strip flush to the 4 px card padding.
        Element::new(cx)
            .width(Stretch(1.0))
            .height(Stretch(1.0))
            .hoverable(false);

        // Top row: 46 px knobs — DETUNE | BLEND | WT POS | WARP SPRD
        let p_knobs = params.clone();
        let u_knobs = mod_ui.clone();
        HStack::new(cx, move |cx| {
            add_knob(
                cx,
                |o| &o.detune,
                "DETUNE",
                ModDestination::osc_detune(osc_idx),
                p_knobs.clone(),
                u_knobs.clone(),
            );
            add_knob(
                cx,
                |o| &o.uni_blend,
                "BLEND",
                ModDestination::osc_uni_blend(osc_idx),
                p_knobs.clone(),
                u_knobs.clone(),
            );
            add_knob(
                cx,
                |o| &o.uni_wt_spread,
                "WT POS",
                ModDestination::osc_uni_wt_spread(osc_idx),
                p_knobs.clone(),
                u_knobs.clone(),
            );
            add_knob(
                cx,
                |o| &o.uni_warp_spread,
                "WARP SPRD",
                ModDestination::osc_uni_warp_spread(osc_idx),
                p_knobs,
                u_knobs,
            );
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Auto);

        Element::new(cx)
            .width(Stretch(1.0))
            .height(Stretch(1.0))
            .hoverable(false);
        Element::new(cx)
            .width(Stretch(1.0))
            .height(Pixels(tokens::SPACE_SM))
            .hoverable(false);

        // Bottom strip (20 px): VOICES [52] | STACK [104] | SPREAD [76] | RANGE [54] | RAND [46]
        HStack::new(cx, move |cx| {
            build_inline_pill_cell(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).unison,
                "VOICES",
                8,
                52.0,
            )
            .class("stk-pill")
            .height(Pixels(tokens::CONTROL_H));

            let p_stack_dim = params.clone();
            let p_spr_dim = params.clone();
            let p_rng_dim = params.clone();
            let p_rnd_dim = params.clone();
            HStack::new(cx, move |cx| {
                build_categorized_enum_dropdown(
                    cx,
                    params,
                    gui_context,
                    move |p| &get_osc(p, osc_idx).uni_stack,
                    UNI_STACK_ITEMS,
                    UNI_STACK_ROOT_ITEMS,
                    UNI_STACK_CATEGORIES,
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::CONTROL_H));
            })
            .toggle_class(
                "dropdown-disabled",
                UiData::mod_ui_rev.map(move |_| !osc_uni_check(&p_stack_dim)),
            )
            .width(Stretch(104.0))
            .height(Pixels(tokens::CONTROL_H));

            build_inline_pill_cell_mod(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).spread,
                "SPREAD",
                101,
                76.0,
                ModDestination::osc_spread(osc_idx),
                mod_ui,
                0,
            )
            .class("stk-pill")
            .toggle_class(
                "pill-dimmed",
                UiData::mod_ui_rev.map(move |_| !osc_uni_check(&p_spr_dim)),
            )
            .height(Pixels(tokens::CONTROL_H));

            LedToggleSwitch::new(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).uni_range,
                "1 st",
                "24 st",
            )
            .opacity(UiData::mod_ui_rev.map(move |_| {
                if osc_uni_check(&p_rng_dim) {
                    1.0
                } else {
                    0.45
                }
            }))
            .width(Stretch(54.0))
            .height(Pixels(tokens::CONTROL_H));

            LedToggleSwitch::new(
                cx,
                UiData::params,
                move |p| &get_osc(p, osc_idx).uni_rand,
                "RAND",
                "RAND",
            )
            .opacity(UiData::mod_ui_rev.map(move |_| {
                if osc_uni_check(&p_rnd_dim) {
                    1.0
                } else {
                    0.45
                }
            }))
            .width(Stretch(46.0))
            .height(Pixels(tokens::CONTROL_H));
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));
    })
    .row_between(Pixels(0.0))
    .child_top(Pixels(0.0))
    .child_bottom(Pixels(0.0))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warp_dropdown_categories_match_warp_items_exactly() {
        use nih_plug::prelude::Enum;

        let mut flat: Vec<WarpModeParam> = WARP_ITEMS.iter().map(|&(_, v)| v).collect();
        let mut categorized: Vec<WarpModeParam> =
            WARP_ROOT_ITEMS.iter().map(|&(_, v)| v).collect();
        for cat in WARP_CATEGORIES {
            categorized.extend(cat.items.iter().map(|&(_, v)| v));
        }
        assert_eq!(flat.len(), WarpModeParam::variants().len());
        assert_eq!(flat.len(), categorized.len());
        flat.sort_by_key(|v| *v as usize);
        categorized.sort_by_key(|v| *v as usize);
        assert_eq!(flat, categorized);
    }

    #[test]
    fn uni_stack_dropdown_categories_match_items_exactly() {
        use nih_plug::prelude::Enum;

        let mut flat: Vec<UnisonStackParam> = UNI_STACK_ITEMS.iter().map(|&(_, v)| v).collect();
        let mut categorized: Vec<UnisonStackParam> =
            UNI_STACK_ROOT_ITEMS.iter().map(|&(_, v)| v).collect();
        for cat in UNI_STACK_CATEGORIES {
            categorized.extend(cat.items.iter().map(|&(_, v)| v));
        }
        assert_eq!(flat.len(), UnisonStackParam::variants().len());
        assert_eq!(flat.len(), categorized.len());
        flat.sort_by_key(|v| *v as usize);
        categorized.sort_by_key(|v| *v as usize);
        assert_eq!(flat, categorized);
    }
}
