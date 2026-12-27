//! Full-screen `MATRIX` overview table for inspecting and editing all modulation slots.

use std::sync::Arc;

use crate::{FxSlotPluginParams, InsertModeParam, JishynPluginParams};
use jishyn_dsp::mod_matrix::{ModDestination, ModMatrixSource, ModSlot, NUM_MOD_SLOTS};
use jishyn_dsp::{FilterMode, FxType, NUM_FX_BUSES};
use jishyn_ui::fx_units::fx_slot_param_label;
use jishyn_ui::{
    shell::UiKitEvent,
    widgets::{
        capture_parameter_drag, emit_widget_tooltip, format_mod_depth_pct, pointer_inside_control,
    },
};
use nih_plug_vizia::vizia::prelude::*;

use super::controls::{
    ArrowButton, ArrowDir, CascadeEntry, CrossButton, bold_label, build_cascading_menu_dropdown,
    build_dropdown_trigger_labels, build_module_header,
};
use super::mod_bar::ModUiState;
use super::{UiData, UiEvent};

const CURVE_MODES: &[(&str, f32)] = &[
    ("LIN", 0.0),
    ("EXP", 0.55),
    ("LOG", -0.55),
    ("S-CURVE", 2.0),
    ("STEP", 3.0),
];

fn curve_mode_label(curve: f32) -> &'static str {
    if (curve - 2.0).abs() < 0.1 {
        "S-CURVE"
    } else if (curve - 3.0).abs() < 0.1 {
        "STEP"
    } else if curve > 0.05 {
        "EXP"
    } else if curve < -0.05 {
        "LOG"
    } else {
        "LIN"
    }
}

#[derive(Clone, Copy)]
enum MatrixField {
    Depth,
}

struct MatrixDragBox {
    slot_idx: usize,
    field: MatrixField,
    mod_ui: Arc<ModUiState>,
    hovered: bool,
    dragging: bool,
    start_y: f32,
    start_val: f32,
}

impl MatrixDragBox {
    fn new<'a>(
        cx: &'a mut Context,
        slot_idx: usize,
        field: MatrixField,
        mod_ui: Arc<ModUiState>,
    ) -> Handle<'a, Self> {
        let ui_lbl = mod_ui.clone();
        Self {
            slot_idx,
            field,
            mod_ui,
            hovered: false,
            dragging: false,
            start_y: 0.0,
            start_val: 0.0,
        }
        .build(cx, move |cx| {
            let text_lens = UiData::mod_val_rev.map(move |_| {
                let slot = ui_lbl.params.mod_matrix.load().slots[slot_idx];
                match field {
                    MatrixField::Depth => format_mod_depth_pct(slot.depth),
                }
            });
            bold_label(cx, text_lens, "matrix-depth-val")
                .child_space(Stretch(1.0))
                .hoverable(false);
        })
        .class("matrix-depth-box")
    }

    fn emit_tooltip(&self, cx: &mut EventContext) {
        let p = &self.mod_ui.params;
        let text = super::mod_dest_format::format_slot_range_tooltip(
            p,
            UiData::filter_drive_db.get(cx),
            UiData::osc_warp_drive_db.get(cx),
            p.mod_matrix.load().slots[self.slot_idx],
        );
        emit_widget_tooltip(cx, text);
    }

    fn cancel_drag(&mut self, cx: &mut EventContext) {
        if self.dragging {
            self.dragging = false;
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
            if !self.hovered {
                cx.emit(UiKitEvent::HideTooltip);
            }
        }
    }

    fn current_val(&self) -> f32 {
        let slot = self.mod_ui.params.mod_matrix.load().slots[self.slot_idx];
        match self.field {
            MatrixField::Depth => slot.depth,
        }
    }

    fn apply_val(&self, val: f32) {
        match self.field {
            MatrixField::Depth => self.mod_ui.set_slot_depth_at(self.slot_idx, val),
        }
    }
}

impl View for MatrixDragBox {
    fn element(&self) -> Option<&'static str> {
        Some("matrix-drag-box")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseOver => {
                self.hovered = true;
                self.emit_tooltip(cx);
            }
            WindowEvent::MouseOut => {
                self.hovered = false;
                if !self.dragging {
                    cx.emit(UiKitEvent::HideTooltip);
                }
            }
            WindowEvent::MouseDown(MouseButton::Left) => {
                if !pointer_inside_control(cx) {
                    return;
                }
                self.dragging = true;
                self.start_y = cx.mouse().cursory;
                self.start_val = self.current_val();
                capture_parameter_drag(cx, Self::cancel_drag);
                self.emit_tooltip(cx);
                meta.consume();
            }
            WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                if !pointer_inside_control(cx) {
                    return;
                }
                self.cancel_drag(cx);
                let default_v = match self.field {
                    MatrixField::Depth => 0.25,
                };
                self.apply_val(default_v);
                cx.emit(UiEvent::ModValChanged);
                self.emit_tooltip(cx);
                meta.consume();
            }
            WindowEvent::MouseMove(_, y) if self.dragging => {
                let sens = if cx.modifiers().contains(Modifiers::SHIFT) {
                    420.0
                } else {
                    150.0
                };
                let delta = (self.start_y - *y) / sens;
                self.apply_val((self.start_val + delta).clamp(-1.0, 1.0));
                cx.emit(UiEvent::ModValChanged);
                self.emit_tooltip(cx);
                meta.consume();
            }
            WindowEvent::MouseUp(MouseButton::Left) if self.dragging => {
                self.cancel_drag(cx);
                meta.consume();
            }
            WindowEvent::MouseScroll(_, y) => {
                let step = if *y > 0.0 { 0.02 } else { -0.02 };
                self.apply_val((self.current_val() + step).clamp(-1.0, 1.0));
                cx.emit(UiEvent::ModValChanged);
                self.emit_tooltip(cx);
                meta.consume();
            }
            _ => {}
        });
    }
}

fn leaf<T>(label: impl Into<String>, value: T) -> CascadeEntry<T> {
    CascadeEntry::Leaf {
        label: label.into(),
        value,
    }
}
fn category<T>(label: impl Into<String>, children: Vec<CascadeEntry<T>>) -> CascadeEntry<T> {
    CascadeEntry::Category {
        label: label.into(),
        children,
    }
}

fn build_source_cascade_tree(ui: &ModUiState) -> Vec<CascadeEntry<ModMatrixSource>> {
    [
        ("Envelopes", ModMatrixSource::ENVS.as_slice()),
        ("ModSeq / LFO", ModMatrixSource::MODSEQS.as_slice()),
        ("Macros", ModMatrixSource::MACROS.as_slice()),
        ("Performance", ModMatrixSource::PERF.as_slice()),
        ("Audio", ModMatrixSource::AUDIO.as_slice()),
    ]
    .into_iter()
    .map(|(name, sources)| {
        category(
            name,
            sources
                .iter()
                .map(|&s| leaf(ui.source_display_name(s), s))
                .collect(),
        )
    })
    .collect()
}

fn build_aux_cascade_tree(ui: &ModUiState) -> Vec<CascadeEntry<ModMatrixSource>> {
    let mut tree = build_source_cascade_tree(ui);
    tree.insert(0, leaf("None", ModMatrixSource::None));
    tree
}

fn fx_param_name(ty: FxType, mode: FilterMode, p: usize) -> Option<String> {
    if ty.is_lookahead_param(p) {
        return None;
    }
    if ty == FxType::ParametricEq {
        return (p < 51).then(|| fx_slot_param_label(ty, false, false, 0, p).to_owned());
    }
    if ty == FxType::MultibandComp {
        return (p < 12).then(|| fx_slot_param_label(ty, false, false, 0, p).to_owned());
    }
    if ty == FxType::Comp {
        return (p < 11).then(|| fx_slot_param_label(ty, false, false, 0, p).to_owned());
    }
    if ty == FxType::Color {
        return (p < 13).then(|| fx_slot_param_label(ty, false, false, 0, p).to_owned());
    }
    if ty == FxType::Filter && mode == FilterMode::TalkWah && p < 3 {
        return Some(["MOUTH", "SIZE", "BRIGHT"][p].into());
    }
    // The shared label helper takes a tab and a knob index local to that tab.
    let page = p / 4;
    let tab = match (ty, page) {
        (FxType::MultibandDist, 0..=3) => page as u8,
        (FxType::Ott | FxType::Reverb, 2) => 1,
        (FxType::Filter, 1) if !mode.is_multi() => return None,
        (_, 0 | 1) => 0,
        _ => return None,
    };
    let label = fx_slot_param_label(ty, page == 1, mode == FilterMode::Scream, tab, p % 4);
    if label == "--" {
        return None;
    }
    if ty == FxType::MultibandDist && page > 0 {
        Some(format!("{} {label}", ["LOW", "MID", "HIGH"][page - 1]))
    } else {
        Some(label.to_owned())
    }
}

fn fx_slot_modulatable_params(slot: &FxSlotPluginParams) -> Vec<(usize, String)> {
    let ty = slot.fx_type.value().into();
    let mode = slot.filter_mode.value().into();
    (0..jishyn_dsp::mod_matrix::FX_MOD_PARAMS_PER_SLOT)
        .filter_map(|p| fx_param_name(ty, mode, p).map(|name| (p, name)))
        .collect()
}

const BUS_NAMES: [&str; NUM_FX_BUSES] = ["A", "B", "C"];

fn format_dest_display_name(params: &JishynPluginParams, dest: ModDestination) -> String {
    if let Some((bus, slot, p)) = dest.fx_slot_param_coords() {
        let unit = &params.fx_bus_slots(bus)[slot];
        let ty: FxType = unit.fx_type.value().into();
        if ty == FxType::ParametricEq && p < 51 {
            return super::mod_dest_format::eq_destination_label(BUS_NAMES[bus], p);
        }
        if let Some(label) = fx_param_name(ty, unit.filter_mode.value().into(), p) {
            return format!("BUS {} · {}: {label}", BUS_NAMES[bus], ty.short_label());
        }
    }
    dest.name().into_owned()
}

fn build_dest_cascade_tree(params: &JishynPluginParams) -> Vec<CascadeEntry<ModDestination>> {
    use ModDestination as D;
    let mut tree = Vec::new();
    for i in 0..4 {
        tree.push(category(
            format!("OSC {}", i + 1),
            vec![
                leaf("WT Pos", D::osc_wt_pos(i)),
                leaf("Warp 1", D::osc_warp(i)),
                leaf("Warp 2", D::osc_mod_depth(i)),
                leaf("Pitch", D::osc_pitch(i)),
                leaf("Coarse", D::osc_coarse(i)),
                leaf("Ratio", D::osc_ratio(i)),
                leaf("Hz Offset", D::osc_hz_offset(i)),
                leaf("Phase", D::osc_phase(i)),
                leaf("Detune", D::osc_detune(i)),
                leaf("Spread", D::osc_spread(i)),
                leaf("Uni Blend", D::osc_uni_blend(i)),
                leaf("Uni WT", D::osc_uni_wt_spread(i)),
                leaf("Uni Warp", D::osc_uni_warp_spread(i)),
                leaf("Pan", D::osc_pan(i)),
                leaf("Level", D::osc_level(i)),
                leaf("Filter Send", D::osc_filter_send(i)),
            ],
        ));
    }
    tree.push(category(
        "Noise",
        vec![
            leaf("Color", D::NoiseColor),
            leaf("Stereo", D::NoiseStereo),
            leaf("Pan", D::NoisePan),
            leaf("Level", D::NoiseLevel),
            leaf("Filter Send", D::NoiseFilterSend),
        ],
    ));
    for (i, filter) in params.filters.iter().enumerate() {
        let mode = FilterMode::from(filter.mode.value());
        let [cut, res, drive] = if mode == FilterMode::TalkWah {
            ["Mouth", "Size", "Bright"]
        } else {
            ["Cutoff", "Resonance", "Drive"]
        };
        let aux = match mode {
            FilterMode::Scream => "Scream",
            FilterMode::Comb => "Damp",
            m if m.is_multi() => "Freq 2",
            _ => "Aux",
        };
        tree.push(category(
            format!("Filter {}", i + 1),
            vec![
                leaf(cut, D::filter_cutoff(i)),
                leaf(res, D::filter_res(i)),
                leaf(drive, D::filter_drive(i)),
                leaf(aux, D::filter_aux(i)),
                leaf("Mix", D::filter_mix(i)),
            ],
        ));
    }
    let mut inserts = Vec::new();
    for (i, insert) in params.routing.inserts.iter().enumerate() {
        let drive = if insert.mode.value() == InsertModeParam::FreqShifter {
            "Freq"
        } else {
            "Drive"
        };
        inserts.push(leaf(format!("INS {} {drive}", i + 1), D::insert_drive(i)));
        inserts.push(leaf(format!("INS {} Mix", i + 1), D::insert_mix(i)));
    }
    tree.push(category("Inserts", inserts));
    tree.push(category(
        "Routing & Global",
        vec![
            leaf("Filter Mix", D::FilterMix),
            leaf("Feedback", D::FeedbackAmount),
            leaf("Glide", D::GlideMs),
            leaf("Global Coarse", D::GlobalCoarse),
        ],
    ));
    tree.push(category(
        "Sub & Buses",
        vec![
            leaf("Sub Cutoff", D::SubCutoff),
            leaf("Sub Drive", D::SubDrive),
            leaf("Sub Level", D::SubLevel),
            leaf("Bus A Level", D::BusALevel),
            leaf("Bus A Pan", D::BusAPan),
            leaf("Bus B Level", D::BusBLevel),
            leaf("Bus B Pan", D::BusBPan),
            leaf("Bus C Level", D::BusCLevel),
            leaf("Bus C Pan", D::BusCPan),
        ],
    ));
    let mut seq = Vec::new();
    for i in 0..8 {
        seq.push(leaf(format!("MS{} Rate", i + 1), D::modseq_rate(i)));
    }
    for i in 0..8 {
        seq.push(leaf(format!("MS{} Row", i + 1), D::modseq_row(i)));
    }
    tree.push(category("ModSeq / LFO", seq));
    let order = params.reconciled_fx_rack_order();
    for (bus, name) in BUS_NAMES.iter().enumerate() {
        let mut units = Vec::new();
        for (pos, &idx) in order.active_slots(bus).iter().enumerate() {
            let idx = idx as usize;
            let slot = &params.fx_bus_slots(bus)[idx];
            let ty = FxType::from(slot.fx_type.value());
            if ty == FxType::Off {
                continue;
            }
            let bank = params.fx_eq_bank.load();
            let knobs = fx_slot_modulatable_params(slot)
                .into_iter()
                .filter(|(p, _)| {
                    ty != FxType::ParametricEq
                        || *p < 3
                        || bank.slot(bus, idx).bands[p / 3 - 1].used
                })
                .map(|(p, label)| leaf(label, D::fx_bus_slot_param(bus, idx, p)))
                .collect();
            units.push(category(format!("{}: {}", pos + 1, ty.label()), knobs));
        }
        if !units.is_empty() {
            tree.push(category(format!("FX Bus {name}"), units));
        }
    }
    tree
}

fn build_matrix_row(
    cx: &mut Context,
    row_num: usize,
    slot_idx: usize,
    slot: ModSlot,
    mod_ui: Arc<ModUiState>,
) {
    let (r, g, b) = slot.source.color_rgb();
    let num_text = format!("{:02}", row_num + 1);
    let src_text = mod_ui.source_display_name(slot.source);
    let dst_text = format_dest_display_name(&mod_ui.params, slot.destination);
    let pol_text = if slot.bipolar { "BIP" } else { "UNI" };
    let aux_text = mod_ui.aux_short_label(slot.aux_source);

    let ui_src = mod_ui.clone();
    let ui_dst = mod_ui.clone();
    let ui_depth = mod_ui.clone();
    let ui_curve = mod_ui.clone();
    let ui_pol = mod_ui.clone();
    let ui_aux = mod_ui.clone();
    let ui_up = mod_ui.clone();
    let ui_dn = mod_ui.clone();
    let ui_del = mod_ui.clone();

    HStack::new(cx, move |cx| {
        bold_label(cx, &num_text, "matrix-cell-idx")
            .width(Pixels(26.0))
            .height(Stretch(1.0))
            .child_space(Stretch(1.0));

        let menu = ui_src.clone();
        let _src = build_cascading_menu_dropdown(
            cx,
            move |cx| {
                Element::new(cx)
                    .width(Pixels(4.))
                    .height(Pixels(12.))
                    .top(Stretch(1.))
                    .bottom(Stretch(1.))
                    .background_color(Color::rgb(r, g, b));
                Element::new(cx).width(Pixels(jishyn_ui::tokens::SPACE_SM));
                build_dropdown_trigger_labels(cx, &src_text);
            },
            move || build_source_cascade_tree(&menu),
            move |cx, value| {
                ui_src.set_slot_source_at(slot_idx, value);
                cx.emit(UiEvent::ModUiChanged);
            },
        )
        .width(Pixels(130.));
        #[cfg(feature = "ui-inspector")]
        let _ = _src.name(&format!("matrix_row_{row_num}_src"));

        bold_label(cx, "->", "matrix-cell-arrow")
            .width(Pixels(20.0))
            .height(Stretch(1.0))
            .child_space(Stretch(1.0));

        let menu = ui_dst.clone();
        let _dst = build_cascading_menu_dropdown(
            cx,
            move |cx| {
                build_dropdown_trigger_labels(cx, &dst_text);
            },
            move || build_dest_cascade_tree(&menu.params),
            move |cx, value| {
                ui_dst.set_slot_destination_at(slot_idx, value);
                cx.emit(UiEvent::ModUiChanged);
            },
        )
        .width(Stretch(1.));
        #[cfg(feature = "ui-inspector")]
        let _ = _dst.name(&format!("matrix_row_{row_num}_dst"));

        MatrixDragBox::new(cx, slot_idx, MatrixField::Depth, ui_depth)
            .width(Pixels(64.0))
            .height(Pixels(20.0))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));

        let ui_curve_trig = ui_curve.clone();
        Dropdown::new(
            cx,
            move |cx| {
                let ui_c = ui_curve_trig.clone();
                HStack::new(cx, move |cx| {
                    build_dropdown_trigger_labels(
                        cx,
                        UiData::mod_ui_rev.map(move |_| {
                            let s = ui_c.params.mod_matrix.load().slots[slot_idx];
                            curve_mode_label(s.curve).to_string()
                        }),
                    );
                })
                .width(Stretch(1.0))
                .height(Stretch(1.0))
                .child_top(Pixels(0.0))
                .child_bottom(Pixels(0.0))
                .overflow(Overflow::Hidden)
            },
            move |cx| {
                for &(label, val) in CURVE_MODES {
                    let ui_set = ui_curve.clone();
                    bold_label(cx, label, "dropdown-item").on_press(move |cx| {
                        ui_set.set_slot_curve_at(slot_idx, val);
                        cx.emit(UiEvent::ModUiChanged);
                        cx.emit(PopupEvent::Close);
                    });
                }
            },
        )
        .width(Pixels(68.0))
        .height(Pixels(20.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));

        Button::new(
            cx,
            move |cx| {
                ui_pol.toggle_slot_bipolar_at(slot_idx);
                cx.emit(UiEvent::ModUiChanged);
            },
            move |cx| {
                bold_label(cx, pol_text, "matrix-btn-text")
                    .child_space(Stretch(1.0))
                    .hoverable(false)
            },
        )
        .class("matrix-btn")
        .checked(slot.bipolar)
        .width(Pixels(46.0))
        .height(Pixels(20.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));

        let menu = ui_aux.clone();
        let _aux = build_cascading_menu_dropdown(
            cx,
            move |cx| {
                build_dropdown_trigger_labels(cx, &aux_text);
            },
            move || build_aux_cascade_tree(&menu),
            move |cx, value| {
                ui_aux.set_slot_aux_at(slot_idx, value);
                cx.emit(UiEvent::ModUiChanged);
            },
        )
        .width(Pixels(78.));
        #[cfg(feature = "ui-inspector")]
        let _ = _aux.name(&format!("matrix_row_{row_num}_aux"));

        HStack::new(cx, move |cx| {
            ArrowButton::new(
                cx,
                move |cx| {
                    ui_up.move_active_slot(slot_idx, -1);
                    cx.emit(UiEvent::ModUiChanged);
                },
                ArrowDir::Up,
            )
            .class("matrix-btn")
            .class("matrix-btn-text")
            .width(Pixels(20.0))
            .height(Pixels(20.0));

            ArrowButton::new(
                cx,
                move |cx| {
                    ui_dn.move_active_slot(slot_idx, 1);
                    cx.emit(UiEvent::ModUiChanged);
                },
                ArrowDir::Down,
            )
            .class("matrix-btn")
            .class("matrix-btn-text")
            .width(Pixels(20.0))
            .height(Pixels(20.0));
        })
        .col_between(Pixels(2.0))
        .width(Pixels(42.0))
        .height(Pixels(20.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));

        CrossButton::new(cx, move |cx| {
            ui_del.remove_slot_at(slot_idx);
            cx.emit(UiEvent::ModUiChanged);
        })
        .class("matrix-del-btn")
        .class("matrix-btn-text")
        .width(Pixels(26.0))
        .height(Pixels(20.0))
        .top(Stretch(1.0))
        .bottom(Stretch(1.0));
    })
    .class("matrix-row")
    .col_between(Pixels(6.0))
    .width(Stretch(1.0))
    .height(Pixels(26.0))
    .child_left(Pixels(6.0))
    .child_right(Pixels(6.0));
}

/// Builds the full-screen `MATRIX` view overview table showing all active modulation slots.
pub(crate) fn build_matrix_view(cx: &mut Context, mod_ui: Arc<ModUiState>) {
    let ui_header = mod_ui.clone();
    let ui_body = mod_ui;

    VStack::new(cx, move |cx| {
        // Header bar + active count + Clear All
        HStack::new(cx, move |cx| {
            HStack::new(cx, |cx| {
                build_module_header(cx, "MODULATION MATRIX OVERVIEW", 20.0);
            })
            .width(Pixels(220.0))
            .height(Pixels(20.0));

            let ui_cnt = ui_header.clone();
            Binding::new(cx, UiData::mod_ui_rev, move |cx, _| {
                let count = ui_cnt.active_slot_count();
                let badge = format!("ACTIVE SLOTS: {count} / {NUM_MOD_SLOTS}");
                bold_label(cx, &badge, "matrix-count-badge")
                    .width(Auto)
                    .height(Stretch(1.0))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));
            });

            Element::new(cx).width(Stretch(1.0));

            let ui_add = ui_header.clone();
            let _add = Button::new(
                cx,
                move |cx| {
                    if ui_add.add_matrix_slot().is_some() {
                        cx.emit(UiEvent::ModUiChanged);
                    }
                },
                |cx| {
                    bold_label(cx, "+ ADD", "matrix-btn-text")
                        .child_space(Stretch(1.0))
                        .hoverable(false)
                },
            )
            .class("matrix-btn")
            .width(Pixels(68.0))
            .height(Pixels(jishyn_ui::tokens::CONTROL_H));
            #[cfg(feature = "ui-inspector")]
            let _ = _add.name("matrix_add_slot_btn");

            let ui_clear = ui_header.clone();
            Button::new(
                cx,
                move |cx| {
                    ui_clear.clear_all_slots();
                    cx.emit(UiEvent::ModUiChanged);
                },
                |cx| {
                    bold_label(cx, "CLEAR ALL", "matrix-clear-text")
                        .child_space(Stretch(1.0))
                        .hoverable(false)
                },
            )
            .class("matrix-clear-btn")
            .width(Pixels(92.0))
            .height(Pixels(20.0));
        })
        .col_between(Pixels(12.0))
        .width(Stretch(1.0))
        .height(Pixels(22.0));

        // Table column header
        HStack::new(cx, |cx| {
            bold_label(cx, "#", "matrix-col-title")
                .width(Pixels(26.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "SOURCE", "matrix-col-title")
                .width(Pixels(130.0))
                .height(Stretch(1.0))
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0));
            bold_label(cx, " ", "matrix-col-title")
                .width(Pixels(20.0))
                .height(Stretch(1.0));
            bold_label(cx, "DESTINATION", "matrix-col-title")
                .width(Stretch(1.0))
                .height(Stretch(1.0))
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0));
            bold_label(cx, "DEPTH", "matrix-col-title")
                .width(Pixels(64.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "CURVE", "matrix-col-title")
                .width(Pixels(68.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "POL", "matrix-col-title")
                .width(Pixels(46.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "AUX", "matrix-col-title")
                .width(Pixels(78.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "ORD", "matrix-col-title")
                .width(Pixels(42.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
            bold_label(cx, "DEL", "matrix-col-title")
                .width(Pixels(26.0))
                .height(Stretch(1.0))
                .child_space(Stretch(1.0));
        })
        .class("matrix-col-header")
        .col_between(Pixels(6.0))
        .width(Stretch(1.0))
        .height(Pixels(20.0))
        .child_left(Pixels(6.0))
        .child_right(Pixels(6.0));

        // Scrollable matrix rows
        ScrollView::new(cx, 0.0, 0.0, false, true, move |cx| {
            let ui_rows = ui_body.clone();
            Binding::new(cx, UiData::mod_ui_rev, move |cx, _| {
                let entries = ui_rows.active_entries();
                if entries.is_empty() {
                    VStack::new(cx, |cx| {
                        bold_label(
                            cx,
                            "NO ACTIVE MODULATIONS — CLICK + ADD, OR DRAG A SOURCE TO A KNOB IN MAIN VIEW",
                            "matrix-empty-hint",
                        )
                        .width(Stretch(1.0))
                        .height(Pixels(28.0))
                        .child_space(Stretch(1.0));
                    })
                    .width(Stretch(1.0))
                    .height(Pixels(120.0))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));
                } else {
                    let ui_for_list = ui_rows.clone();
                    VStack::new(cx, move |cx| {
                        for (row_num, (slot_idx, slot)) in entries.into_iter().enumerate() {
                            build_matrix_row(cx, row_num, slot_idx, slot, ui_for_list.clone());
                        }
                    })
                    .row_between(Pixels(3.0))
                    .width(Stretch(1.0))
                    .height(Auto);
                }
            });
        })
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    })
    .class("hardware-module")
    .class("matrix-card")
    .row_between(Pixels(4.0))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use jishyn_dsp::mod_matrix::{BASE_MOD_DESTINATIONS, ModUiTelemetry};
    use nih_plug::prelude::EnumParam;

    fn leaves<T: Copy>(tree: &[CascadeEntry<T>]) -> Vec<(&str, T)> {
        let mut out = Vec::new();
        for entry in tree {
            match entry {
                CascadeEntry::Category { children, .. } => out.extend(leaves(children)),
                CascadeEntry::Leaf { label, value } => out.push((label.as_str(), *value)),
            }
        }
        out
    }

    #[test]
    fn source_and_aux_cascade_trees_cover_all_34_active_sources_uniquely() {
        let ui = ModUiState::new(
            Arc::new(JishynPluginParams::default()),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(jishyn_dsp::FxEngineSwapQueue::new(48000.)),
        );
        ui.params.macro_names.lock().unwrap()[2] = "Bloom".into();
        let source = build_source_cascade_tree(&ui);
        let aux = build_aux_cascade_tree(&ui);
        assert!(matches!(
            aux[0],
            CascadeEntry::Leaf {
                value: ModMatrixSource::None,
                ..
            }
        ));
        assert_eq!(leaves(&aux).len(), 35);
        for tree in [&source[..], &aux[1..]] {
            assert_eq!(tree.len(), 5);
            assert!(
                tree.iter()
                    .all(|e| matches!(e, CascadeEntry::Category { .. }))
            );
            let values = leaves(tree);
            assert_eq!(values.len(), 34);
            assert!(values.contains(&("Bloom", ModMatrixSource::Macro3)));
            for src in ModMatrixSource::ALL_ACTIVE {
                assert_eq!(values.iter().filter(|(_, s)| *s == src).count(), 1);
            }
        }
    }

    #[test]
    fn dest_cascade_tree_covers_all_112_base_destinations_uniquely() {
        let tree = build_dest_cascade_tree(&JishynPluginParams::default());
        let mut values: Vec<_> = leaves(&tree)
            .into_iter()
            .map(|(_, d)| d)
            .filter(|d| d.fx_slot_param_coords().is_none())
            .collect();
        values.sort_by_key(|d| d.index());
        assert_eq!(values.len(), 112);
        assert_eq!(values, BASE_MOD_DESTINATIONS);
        assert!(tree.iter().any(|e|matches!(e,CascadeEntry::Category{label,children} if label=="Routing & Global" && leaves(children).contains(&("Global Coarse",ModDestination::GlobalCoarse)))));
    }

    #[test]
    fn fx_slot_modulatable_params_covers_extended_params_and_skips_lookahead() {
        let mut slot = FxSlotPluginParams::new_slot(0);
        for i in 1..FxType::ALL.len() {
            let ty = FxType::from_index(i);
            slot.fx_type = EnumParam::new("Type", ty.into());
            let end = match ty {
                FxType::Off => panic!("missing FX type"),
                FxType::Distortion
                | FxType::JSatClipper
                | FxType::Diopser
                | FxType::Utility
                | FxType::Filter => 4,
                FxType::FreqShifter => 5,
                FxType::TalkWah => 6,
                FxType::Chorus
                | FxType::Delay
                | FxType::Flanger
                | FxType::Phaser
                | FxType::TubeResonator
                | FxType::Convolution
                | FxType::Limiter => 8,
                FxType::Ott => 9,
                FxType::Reverb => 12,
                FxType::ParametricEq => 51,
                FxType::Comp => 11,
                FxType::MultibandComp => 12,
                FxType::Color => 13,
                FxType::MultibandDist => 16,
            };
            let params = fx_slot_modulatable_params(&slot);
            assert_eq!(
                params.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
                (0..end)
                    .filter(|&p| !ty.is_lookahead_param(p))
                    .collect::<Vec<_>>(),
                "{ty:?}"
            );
            assert!(
                params
                    .iter()
                    .all(|(_, name)| !matches!(name.as_str(), "--" | "LOOK"))
            );
            match ty {
                FxType::Ott => assert_eq!(params[8].1, "HIGH"),
                FxType::Reverb => assert_eq!(params[8].1, "DIFFUSE"),
                FxType::MultibandDist => {
                    for (p, name) in [(4, "LOW DRIVE"), (8, "MID DRIVE"), (15, "HIGH MIX")] {
                        assert_eq!(params[p].1, name);
                    }
                }
                _ => {}
            }
        }
        slot.fx_type = EnumParam::new("Type", FxType::Filter.into());
        slot.filter_mode = EnumParam::new("Mode", crate::FilterModeParam::HpPeak);
        assert_eq!(fx_slot_modulatable_params(&slot)[4], (4, "FREQ 2".into()));

        slot.filter_mode = EnumParam::new("Mode", crate::FilterModeParam::TalkWah);
        assert_eq!(
            fx_slot_modulatable_params(&slot),
            [
                (0, "MOUTH".into()),
                (1, "SIZE".into()),
                (2, "BRIGHT".into()),
                (3, "MIX".into()),
            ]
        );
    }

    #[test]
    fn format_dest_display_name_uses_readable_fx_names_and_falls_back_when_off() {
        let mut params = JishynPluginParams::default();
        let dist = ModDestination::fx_bus_slot_param(0, 0, 1);
        params.fx_slots[0].fx_type = EnumParam::new("Type", FxType::Off.into());
        assert_eq!(format_dest_display_name(&params, dist), "BUS A FX1 P2");
        params.fx_slots[0].fx_type = EnumParam::new("Type", FxType::Distortion.into());
        assert_eq!(
            format_dest_display_name(&params, dist),
            "BUS A · DIST: DRIVE"
        );
        params.fx_bus_b.slots[0].fx_type = EnumParam::new("Type", FxType::MultibandDist.into());
        assert_eq!(
            format_dest_display_name(&params, ModDestination::fx_bus_slot_param(1, 0, 4)),
            "BUS B · MBDST: LOW DRIVE"
        );

        params.fx_slots[0].fx_type = EnumParam::new("Type", FxType::Filter.into());
        params.fx_slots[0].filter_mode = EnumParam::new("Mode", crate::FilterModeParam::TalkWah);
        for (p, label) in ["MOUTH", "SIZE", "BRIGHT"].into_iter().enumerate() {
            let dest = ModDestination::fx_bus_slot_param(0, 0, p);
            assert_eq!(
                format_dest_display_name(&params, dest),
                format!("BUS A · FILTER: {label}")
            );
        }
    }
}
