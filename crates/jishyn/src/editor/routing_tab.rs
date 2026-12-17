//! Source sends, filter topology, insert positions and bus assignments.
use super::controls::{bold_label, build_flex_knob_cell_mod, enum_button, enum_strip};
use super::mod_bar::{ModUiState, bottom_tab_tag};
use super::voice_tab::SOURCES;
use super::widgets::{KnobDimExt, RotaryKnob};
use super::{BottomTab, UiData, tokens};
use crate::{
    DirectRouteParam as Route, FilterBusParam as Bus, FilterRoutingParam, InsertPosParam,
    JishynPluginParams,
};
use jishyn_dsp::ModDestination;
use nih_plug::prelude::{Enum, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;

const ROUTES: &[(&str, Route)] = &[
    ("FLT", Route::Off),
    ("A", Route::BusA),
    ("B", Route::BusB),
    ("C", Route::Sub),
    ("DIR", Route::DirectOut),
];
const POSITIONS: &[(&str, InsertPosParam)] = &[
    ("PRE F1", InsertPosParam::PreFilter),
    ("F1|F2", InsertPosParam::BetweenFilters),
    ("POST F2", InsertPosParam::PostFilter),
];

// The seven persisted variants are ordered by nonempty A/B/C bit mask.
fn toggle_bus(current: Bus, bit: usize) -> Bus {
    let next = (current.to_index() + 1) ^ bit;
    if next == 0 {
        current
    } else {
        Bus::from_index(next - 1)
    }
}

fn label(cx: &mut Context, text: &'static str) {
    bold_label(cx, text, "mini-label")
        .width(Pixels(tokens::VOICE_FLT_KT_CELL_W))
        .height(Pixels(tokens::CONTROL_H))
        .child_space(Stretch(1.));
}

pub(super) fn build_routing_tab(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    let tag = bottom_tab_tag(BottomTab::Routing);
    VStack::new(cx, move |cx| {
        HStack::new(cx, |cx| {
            for (idx, title) in SOURCES.into_iter().enumerate() {
                let noise = idx == 4;
                let direct = move |p: &JishynPluginParams| {
                    if noise {
                        p.routing.noise_direct.value()
                    } else {
                        p.routing.osc_direct_param(idx).value()
                    }
                };
                VStack::new(cx, |cx| {
                    bold_label(cx, title, "module-title")
                        .width(Stretch(1.))
                        .height(Pixels(tokens::HEADER_STRIP_H))
                        .top(Pixels(0.0))
                        .bottom(Pixels(0.0))
                        .child_space(Stretch(1.));
                    VStack::new(cx, |cx| {
                        bold_label(cx, "F1 <> F2", "mini-label")
                            .width(Stretch(1.))
                            .height(Pixels(tokens::KNOB_TITLE_COMPACT_H))
                            .child_space(Stretch(1.));
                        RotaryKnob::new_with_mod(
                            cx,
                            UiData::params,
                            move |p| {
                                if noise {
                                    &p.routing.noise_flt_bal
                                } else {
                                    p.routing.osc_filter_send_param(idx)
                                }
                            },
                            true,
                            if noise {
                                ModDestination::NoiseFilterSend
                            } else {
                                ModDestination::osc_filter_send(idx)
                            },
                            mod_ui.clone(),
                            tag,
                        )
                        .enabled_by(params.clone(), move |p| direct(p) == Route::Off)
                        .disabled_tooltip(params.clone(), move |p| match direct(p) {
                            Route::DirectOut => {
                                "Direct -> Direct Out (skips Filters, Inserts & FX Rack)".to_owned()
                            }
                            route => format!(
                                "Direct -> {} (skips Filters & Inserts)",
                                Route::variants()[route.to_index()]
                            ),
                        })
                        .width(Pixels(tokens::KNOB_SOURCE))
                        .height(Pixels(tokens::KNOB_SOURCE))
                        .left(Stretch(1.))
                        .right(Stretch(1.));
                    })
                    .width(Stretch(1.))
                    .height(Auto)
                    .row_between(Pixels(tokens::SPACE_XS));
                    VStack::new(cx, |cx| {
                        for &(choice_label, value) in ROUTES {
                            enum_button(
                                cx,
                                choice_label,
                                &params,
                                &gui,
                                move |p| {
                                    if noise {
                                        &p.routing.noise_direct
                                    } else {
                                        p.routing.osc_direct_param(idx)
                                    }
                                },
                                move |cur| cur == value,
                                move |_| value,
                            );
                        }
                    })
                    .width(Stretch(1.))
                    .height(Auto)
                    .child_top(Pixels(1.0))
                    .child_bottom(Pixels(1.0))
                    .row_between(Pixels(tokens::SPACE_XS));
                })
                .row_between(Pixels(tokens::SPACE_SM))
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
            VStack::new(cx, |cx| {
                enum_strip(
                    cx,
                    &params,
                    &gui,
                    |p| &p.routing.filter_routing,
                    &[
                        ("SERIAL", FilterRoutingParam::Serial),
                        ("PARALLEL", FilterRoutingParam::Parallel),
                    ],
                );
                for (idx, title) in ["F1 OUT", "F2 OUT"].into_iter().enumerate() {
                    HStack::new(cx, |cx| {
                        label(cx, title);
                        for (bit, name) in [(1, "A"), (2, "B"), (4, "C")] {
                            enum_button(
                                cx,
                                name,
                                &params,
                                &gui,
                                move |p| {
                                    if idx == 0 {
                                        &p.routing.f1_out_bus
                                    } else {
                                        &p.routing.f2_out_bus
                                    }
                                },
                                move |v| (v.to_index() + 1) & bit != 0,
                                move |v| toggle_bus(v, bit),
                            );
                        }
                    })
                    .width(Stretch(1.))
                    .height(Auto)
                    .child_top(Pixels(1.0))
                    .child_bottom(Pixels(1.0))
                    .col_between(Pixels(tokens::SPACE_XS));
                }
            })
            .row_between(Pixels(tokens::SPACE_SM))
            .width(Stretch(1.))
            .height(Auto);
            VStack::new(cx, |cx| {
                for (idx, title) in ["INS 1", "INS 2"].into_iter().enumerate() {
                    HStack::new(cx, |cx| {
                        label(cx, title);
                        enum_strip(
                            cx,
                            &params,
                            &gui,
                            move |p| &p.routing.inserts[idx].position,
                            POSITIONS,
                        );
                    })
                    .width(Stretch(1.))
                    .height(Auto)
                    .child_top(Stretch(1.))
                    .child_bottom(Stretch(1.));
                }
            })
            .width(Pixels(tokens::ROUTING_GROUP_W))
            .height(Auto)
            .row_between(Pixels(tokens::SPACE_LG));
            HStack::new(cx, |cx| {
                build_flex_knob_cell_mod(
                    cx,
                    UiData::params,
                    |p| &p.routing.filter_mix,
                    "F1/F2 MIX",
                    true,
                    tokens::KNOB_PANEL,
                    ModDestination::FilterMix,
                    mod_ui.clone(),
                    tag,
                );
                build_flex_knob_cell_mod(
                    cx,
                    UiData::params,
                    |p| &p.routing.feedback_amount,
                    "FEEDBACK",
                    false,
                    tokens::KNOB_PANEL,
                    ModDestination::FeedbackAmount,
                    mod_ui.clone(),
                    tag,
                );
            })
            .height(Auto)
            .width(Stretch(1.));
        })
        .col_between(Pixels(tokens::SPACE_LG))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.))
        .width(Stretch(1.))
        .height(Auto);
    })
    .class("hardware-module")
    .row_between(Pixels(tokens::SPACE_SM))
    .height(Stretch(1.))
    .width(Stretch(1.));
}

#[test]
fn filter_bus_subsets_and_last_bus_guard() {
    for (mask, bus) in [
        Bus::BusA,
        Bus::BusB,
        Bus::Both,
        Bus::Sub,
        Bus::AC,
        Bus::BC,
        Bus::All,
    ]
    .into_iter()
    .enumerate()
    {
        let mask = mask + 1;
        assert_eq!(bus.to_index() + 1, mask);
        for bit in [1, 2, 4] {
            assert_eq!(
                toggle_bus(bus, bit).to_index() + 1,
                if mask == bit { mask } else { mask ^ bit }
            );
        }
    }
}
