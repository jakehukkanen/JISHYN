//! Compact `INSERT SHAPERS` cards (`INS 1` and `INS 2`) below the Center Modulation Stage.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_ui::fx_units::format_insert_drive_value;
use nih_plug::prelude::GuiContext;
use nih_plug_vizia::vizia::prelude::*;

use super::controls::{
    build_enum_dropdown, build_flex_knob_cell_mod_dim, build_sectioned_enum_dropdown,
    EnumDropdownCategory,
};
use super::fx_scopes::InsertTransferScope;
use super::mod_bar::ModUiState;
use super::tokens;
use super::widgets::{KnobDimExt, LedToggleSwitch, RotaryKnob};
use super::{AMBER_RGB, CORAL_RGB, UiData};
use crate::{InsertModeParam, InsertPosParam, JishynPluginParams};

#[inline]
fn insert0_enabled(p: &JishynPluginParams) -> bool {
    p.routing.inserts[0].enabled.value()
}

#[inline]
fn insert1_enabled(p: &JishynPluginParams) -> bool {
    p.routing.inserts[1].enabled.value()
}

#[inline]
fn insert_slot_check(slot_idx: usize) -> fn(&JishynPluginParams) -> bool {
    if slot_idx == 0 {
        insert0_enabled
    } else {
        insert1_enabled
    }
}

pub(super) const INSERT_MODE_ITEMS: &[(&str, InsertModeParam)] = &[
    ("Off", InsertModeParam::Off),
    ("Classic A", InsertModeParam::ClassicA),
    ("Classic B", InsertModeParam::ClassicB),
    ("Classic C", InsertModeParam::ClassicC),
    ("Soft Clip", InsertModeParam::SoftClip),
    ("Hard Clip", InsertModeParam::HardClip),
    ("Tube", InsertModeParam::Tube),
    ("Diode A", InsertModeParam::DiodeA),
    ("Diode B", InsertModeParam::DiodeB),
    ("Mech", InsertModeParam::Mech),
    ("T -> M", InsertModeParam::TubeToMech),
    ("M -> T", InsertModeParam::MechToTube),
    ("Parabolic", InsertModeParam::Parabolic),
    ("Sine", InsertModeParam::SineShaper),
    ("Lin Fold", InsertModeParam::LinearFold),
    ("Sin Fold", InsertModeParam::SineFold),
    ("Crush", InsertModeParam::Bitcrush),
    ("Half Rect", InsertModeParam::HalfRectify),
    ("Full Rect", InsertModeParam::FullRectify),
    ("Freq Shift", InsertModeParam::FreqShifter),
];

pub(super) const INSERT_MODE_ROOT_ITEMS: &[(&str, InsertModeParam)] =
    &[("Off", InsertModeParam::Off)];

pub(super) const INSERT_MODE_CATEGORIES: &[EnumDropdownCategory<InsertModeParam>] = &[
    EnumDropdownCategory {
        name: "CLASSIC",
        items: &[
            ("Classic A", InsertModeParam::ClassicA),
            ("Classic B", InsertModeParam::ClassicB),
            ("Classic C", InsertModeParam::ClassicC),
        ],
    },
    EnumDropdownCategory {
        name: "CLIP",
        items: &[
            ("Soft Clip", InsertModeParam::SoftClip),
            ("Hard Clip", InsertModeParam::HardClip),
        ],
    },
    EnumDropdownCategory {
        name: "ANALOG",
        items: &[
            ("Tube", InsertModeParam::Tube),
            ("Diode A", InsertModeParam::DiodeA),
            ("Diode B", InsertModeParam::DiodeB),
            ("Mech", InsertModeParam::Mech),
            ("T -> M", InsertModeParam::TubeToMech),
            ("M -> T", InsertModeParam::MechToTube),
            ("Parabolic", InsertModeParam::Parabolic),
        ],
    },
    EnumDropdownCategory {
        name: "FOLD",
        items: &[
            ("Sine", InsertModeParam::SineShaper),
            ("Lin Fold", InsertModeParam::LinearFold),
            ("Sin Fold", InsertModeParam::SineFold),
        ],
    },
    EnumDropdownCategory {
        name: "DIGITAL",
        items: &[
            ("Crush", InsertModeParam::Bitcrush),
            ("Half Rect", InsertModeParam::HalfRectify),
            ("Full Rect", InsertModeParam::FullRectify),
        ],
    },
    EnumDropdownCategory {
        name: "PITCH",
        items: &[("Freq Shift", InsertModeParam::FreqShifter)],
    },
];

pub(super) const INSERT_POS_ITEMS: &[(&str, InsertPosParam)] = &[
    ("| F1", InsertPosParam::PreFilter),
    ("F1 | F2", InsertPosParam::BetweenFilters),
    ("        | F2", InsertPosParam::PostFilter),
];

fn build_insert_card(
    cx: &mut Context,
    slot_idx: usize,
    slot_label: &'static str,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
    accent: (u8, u8, u8),
) {
    let slot_check = insert_slot_check(slot_idx);
    let p_dim = params.clone();

    VStack::new(cx, move |cx| {
        // Card header strip: [INS X LED] [Mode dropdown] [Position dropdown]
        HStack::new(cx, {
            let p_hdr = params.clone();
            let g_hdr = gui_context.clone();
            move |cx| {
                LedToggleSwitch::new(
                    cx,
                    UiData::params,
                    move |p| &p.routing.inserts[slot_idx].enabled,
                    slot_label,
                    slot_label,
                )
                .width(Pixels(tokens::INSERT_LED_W))
                .height(Pixels(tokens::HEADER_STRIP_H));

                build_sectioned_enum_dropdown(
                    cx,
                    p_hdr.clone(),
                    g_hdr.clone(),
                    move |p| &p.routing.inserts[slot_idx].mode,
                    INSERT_MODE_ITEMS,
                    INSERT_MODE_ROOT_ITEMS,
                    INSERT_MODE_CATEGORIES,
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::HEADER_STRIP_H));

                build_enum_dropdown(
                    cx,
                    p_hdr,
                    g_hdr,
                    move |p| &p.routing.inserts[slot_idx].position,
                    INSERT_POS_ITEMS,
                )
                .width(Pixels(tokens::INSERT_POS_W))
                .height(Pixels(tokens::HEADER_STRIP_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .height(Pixels(tokens::HEADER_STRIP_H))
        .width(Stretch(1.0));

        // Body: Transfer curve visualizer on left + DRIVE & MIX knobs on right
        HStack::new(cx, move |cx| {
            InsertTransferScope::new(cx, slot_idx, params.clone(), accent)
                .width(Stretch(1.0))
                .height(Stretch(1.0));

            HStack::new(cx, {
                let p_drv = params.clone();
                let m_drv = mod_ui.clone();
                let p_mix = params.clone();
                move |cx| {
                    Binding::new(cx, UiData::mod_ui_rev, move |cx, _| {
                        let is_fs = p_drv.routing.inserts[slot_idx].mode.value()
                            == InsertModeParam::FreqShifter;
                        let title = if is_fs { "SHIFT" } else { "DRIVE" };
                        let p_drv_fmt = p_drv.clone();
                        let p_drv_en = p_drv.clone();
                        let m_drv_cell = m_drv.clone();
                        VStack::new(cx, move |cx| {
                            Label::new(cx, title)
                                .class("knob-title")
                                .font_weight(FontWeightKeyword::Bold)
                                .width(Stretch(1.0))
                                .height(Pixels(tokens::KNOB_TITLE_H))
                                .child_space(Stretch(1.0));

                            RotaryKnob::new_with_opt_mod_formatter(
                                cx,
                                UiData::params,
                                move |p| &p.routing.inserts[slot_idx].drive,
                                is_fs,
                                Some((ModDestination::insert_drive(slot_idx), m_drv_cell, 0)),
                                Some(Arc::new(move |norm, _off| {
                                    let mode =
                                        p_drv_fmt.routing.inserts[slot_idx].mode.value().into();
                                    format_insert_drive_value(mode, norm)
                                })),
                            )
                            .default_norm(is_fs.then_some(0.5))
                            .enabled_by(p_drv_en, slot_check)
                            .width(Pixels(tokens::KNOB_STD))
                            .height(Pixels(tokens::KNOB_STD))
                            .left(Stretch(1.0))
                            .right(Stretch(1.0));
                        })
                        .class("knob-cell")
                        .width(Stretch(1.0))
                        .height(Auto)
                        .row_between(Pixels(tokens::SPACE_XS));
                    });

                    build_flex_knob_cell_mod_dim(
                        cx,
                        UiData::params,
                        move |p| &p.routing.inserts[slot_idx].mix,
                        "MIX",
                        false,
                        tokens::KNOB_STD,
                        ModDestination::insert_mix(slot_idx),
                        mod_ui,
                        0,
                        p_mix,
                        slot_check,
                    );
                }
            })
            .col_between(Pixels(tokens::SPACE_MD))
            .width(Pixels(tokens::INSERT_KNOB_CLUSTER_W))
            .height(Auto);
        })
        .col_between(Pixels(tokens::SPACE_MD))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    })
    .class("hardware-module")
    .toggle_class(
        "module-disabled",
        UiData::mod_ui_rev.map(move |_| !slot_check(&p_dim)),
    )
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

pub(super) fn build_insert_panel(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    HStack::new(cx, move |cx| {
        build_insert_card(
            cx,
            0,
            "INS 1",
            params.clone(),
            gui_context.clone(),
            mod_ui.clone(),
            AMBER_RGB,
        );
        build_insert_card(cx, 1, "INS 2", params, gui_context, mod_ui, CORAL_RGB);
    })
    .col_between(Pixels(tokens::SPACE_MD))
    .width(Stretch(1.0))
    .height(Pixels(tokens::INSERT_SECTION_H));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_categories_complete_and_ordered() {
        let mut flat: Vec<(&str, InsertModeParam)> = INSERT_MODE_ROOT_ITEMS.to_vec();
        let mut seen: Vec<InsertModeParam> =
            INSERT_MODE_ROOT_ITEMS.iter().map(|&(_, v)| v).collect();
        for cat in INSERT_MODE_CATEGORIES {
            assert!(!cat.items.is_empty(), "Empty category: {}", cat.name);
            for &(lbl, val) in cat.items {
                assert!(
                    !seen.contains(&val),
                    "Duplicate InsertModeParam variant {val:?} in {}",
                    cat.name
                );
                seen.push(val);
                flat.push((lbl, val));
            }
        }
        assert_eq!(seen.len(), 20);
        assert_eq!(flat, INSERT_MODE_ITEMS);
    }
}
