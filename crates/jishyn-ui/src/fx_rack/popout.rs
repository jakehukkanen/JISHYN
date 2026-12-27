//! Root-level editors for FX Units that need a larger workspace.
use super::{FxRackEvent, FxRackHost, FxRackParams, LaneOrderKey, adapters::color_panel};
use crate::{
    controls::{CrossButton, bold_label},
    fx_units::{
        color::{build_color_header, build_color_workstation_body},
        color_scales::{self, Notes, Scale},
    },
    shell::UiShellState,
    theme,
    tokens::*,
    widgets::LedToggleSwitch,
};
use jishyn_dsp::FxType;
use nih_plug::prelude::GuiContext;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;

/// Drop targets in a modal editor take precedence over the underlying rack.
pub const POPOUT_MOD_TAG: u8 = u8::MAX - 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FxPopoutTarget {
    pub bus: usize,
    pub slot: usize,
    pub fx_type: FxType,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct FxPopoutState(pub Option<FxPopoutTarget>);
impl Data for FxPopoutState {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

fn scrim(cx: &mut Context, close: fn(&mut EventContext)) {
    let (r, g, b) =
        theme::hex_to_rgb(&cx.data::<UiShellState>().unwrap().active_theme.surface_dark);
    Element::new(cx)
        .position_type(PositionType::SelfDirected)
        .size(Percentage(100.))
        .background_color(Color::rgba(r, g, b, 180))
        .on_mouse_down(move |cx, _| close(cx));
}

fn popout_slot_badge(display_lane: usize, slot: usize, order: &LaneOrderKey) -> String {
    let visual_pos = order.entries[..order.len as usize]
        .iter()
        .position(|&entry| (entry & 0xff) as usize == slot)
        .unwrap_or(slot);
    format!(
        "BUS {} · SLOT {}",
        (b'A' + display_lane as u8) as char,
        visual_pos + 1
    )
}

fn shell<P: FxRackParams>(
    cx: &mut Context,
    target: FxPopoutTarget,
    title: &'static str,
    size: (u32, u32),
    header: impl FnOnce(&mut Context),
    body: impl FnOnce(&mut Context),
) {
    let FxPopoutTarget { bus, slot, .. } = target;
    scrim(cx, |cx| cx.emit(FxRackEvent::CloseFxPopout));
    VStack::new(cx, |cx| {
        cx.add_listener(|_: &mut VStack, cx, event| {
            event.map(|e, meta| {
                if let WindowEvent::KeyDown(Code::Escape, _) = e {
                    cx.emit(FxRackEvent::CloseFxPopout);
                    meta.consume();
                }
            })
        });
        HStack::new(cx, |cx| {
            let badge_lens = P::params_lens().map(move |params| {
                popout_slot_badge(
                    P::display_lane(bus),
                    slot,
                    &LaneOrderKey::from_params(params, bus),
                )
            });
            bold_label(cx, badge_lens, "mini-label")
                .width(Auto)
                .height(Stretch(1.))
                .child_space(Stretch(1.));
            bold_label(cx, title, "header-title")
                .width(Auto)
                .height(Stretch(1.))
                .child_space(Stretch(1.));
            LedToggleSwitch::new(
                cx,
                P::params_lens(),
                move |p| &p.fx_bus_slots(bus)[slot].enabled,
                "",
                "",
            )
            .width(Pixels(FX_UNIT_LED_W))
            .height(Pixels(FX_UNIT_ARROW_H))
            .top(Stretch(1.))
            .bottom(Stretch(1.));
            Element::new(cx).width(Stretch(1.));
            header(cx);
            CrossButton::new(cx, |cx| cx.emit(FxRackEvent::CloseFxPopout))
                .id("fx-popout-close")
                .name("fx-popout-close")
                .size(Pixels(CONTROL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
        })
        .class("header-bar")
        .height(Pixels(STANDALONE_FX_HEADER_H))
        .child_left(Pixels(SPACE_MD))
        .child_right(Pixels(SPACE_MD))
        .col_between(Pixels(SPACE_SM));
        VStack::new(cx, body)
            .class("main-chassis")
            .child_space(Pixels(STANDALONE_FX_PAD))
            .height(Stretch(1.));
    })
    .id("fx-popout")
    .position_type(PositionType::SelfDirected)
    .space(Stretch(1.))
    .width(Pixels(size.0 as f32))
    .height(Pixels(size.1 as f32));
}

/// Registers pop-out models (`ScaleDialog`) before FX rack lanes are built so editors opened
/// with a pre-populated `Color` slot can bind `ScaleDialog::user` immediately without panicking.
pub fn mount_fx_popout_models(cx: &mut Context) {
    if cx.data::<ScaleDialog>().is_none() {
        ScaleDialog {
            user: Arc::new(color_scales::load()),
            ..Default::default()
        }
        .build(cx);
    }
}

pub fn build_fx_popout_overlay<P: FxRackParams>(
    cx: &mut Context,
    host: Arc<dyn FxRackHost<Params = P>>,
    gui: Arc<dyn GuiContext>,
) {
    mount_fx_popout_models(cx);
    Binding::new(cx, P::fx_popout_lens(), move |cx, state| {
        let Some(target) = state.get(cx).0 else {
            return;
        };
        let FxPopoutTarget { bus, slot, fx_type } = target;
        let host = host.clone();
        let gui = gui.clone();
        Binding::new(
            cx,
            P::params_lens()
                .map(move |p| FxType::from(p.fx_bus_slots(bus)[slot].fx_type.value()) == fx_type),
            move |cx, valid| {
                if !valid.get(cx) {
                    cx.emit(FxRackEvent::CloseFxPopout);
                    return;
                }
                if fx_type == FxType::ParametricEq {
                    ZStack::new(cx, |cx| {
                        let panel = super::adapters::eq_panel(
                            cx,
                            host.clone(),
                            gui.clone(),
                            bus,
                            slot,
                            POPOUT_MOD_TAG,
                        );
                        let size = (EQ_WINDOW_W, EQ_WINDOW_H);
                        shell::<P>(
                            cx,
                            target,
                            "PARAMETRIC EQ",
                            size,
                            |cx| panel.header(cx),
                            |cx| panel.body(cx),
                        );
                        host.build_popout_sources(cx, size);
                    })
                    .position_type(PositionType::SelfDirected)
                    .size(Percentage(100.));
                } else if fx_type == FxType::MultibandComp {
                    let panel = super::adapters::mb_comp_panel(
                        host.clone(),
                        gui.clone(),
                        bus,
                        slot,
                        POPOUT_MOD_TAG,
                    );
                    let size = (MBCOMP_POPOUT_W, MBCOMP_POPOUT_H);
                    shell::<P>(
                        cx,
                        target,
                        "J-MBCOMP",
                        size,
                        |_| {},
                        |cx| {
                            crate::fx_units::multiband_comp::build_mb_comp_workstation_body(
                                cx, &panel,
                            )
                        },
                    );
                    host.build_popout_sources(cx, size);
                } else if fx_type == FxType::Comp {
                    let panel = super::adapters::comp_panel(
                        host.clone(),
                        gui.clone(),
                        bus,
                        slot,
                        POPOUT_MOD_TAG,
                    );
                    let size = (COMP_POPOUT_W, COMP_POPOUT_H);
                    shell::<P>(
                        cx,
                        target,
                        "J-COMP",
                        size,
                        |_| {},
                        |cx| crate::fx_units::comp::build_comp_workstation_body(cx, &panel),
                    );
                    host.build_popout_sources(cx, size);
                } else if fx_type == FxType::Color {
                    let panel = color_panel(host.clone(), gui.clone(), bus, slot, POPOUT_MOD_TAG);
                    shell::<P>(
                        cx,
                        target,
                        "J-COLOR",
                        (COLOR_WINDOW_W, COLOR_WINDOW_H),
                        |cx| build_color_header(cx, &panel),
                        |cx| build_color_workstation_body(cx, &panel),
                    );
                    host.build_popout_sources(cx, (COLOR_WINDOW_W, COLOR_WINDOW_H));
                }
            },
        );
    });
    Binding::new(cx, ScaleDialog::editing, |cx, show| {
        if !show.get(cx) {
            return;
        }
        scrim(cx, |cx| cx.emit(SaveScale::Cancel));
        VStack::new(cx, |cx| {
            bold_label(cx, "SAVE SCALE", "header-title").height(Pixels(CONTROL_H));
            Textbox::new(cx, ScaleDialog::draft)
                .on_edit(|cx, t| cx.emit(SaveScale::Edit(t)))
                .on_submit(|cx, t, enter| {
                    if enter {
                        cx.emit(SaveScale::Edit(t));
                        cx.emit(SaveScale::Save)
                    }
                })
                .class("macro-name-input")
                .height(Pixels(26.))
                .on_build(|cx| cx.focus());
            bold_label(cx, ScaleDialog::error, "mini-label").height(Pixels(CONTROL_H));
            HStack::new(cx, |cx| {
                for (title, save) in [("CANCEL", false), ("SAVE", true)] {
                    Button::new(
                        cx,
                        move |cx| {
                            cx.emit(if save {
                                SaveScale::Save
                            } else {
                                SaveScale::Cancel
                            })
                        },
                        move |cx| bold_label(cx, title, "mini-label").hoverable(false),
                    )
                    .class("fx-mb-side-btn")
                    .width(Stretch(1.));
                }
            })
            .height(Pixels(CONTROL_H))
            .col_between(Pixels(SPACE_MD));
        })
        .class("hardware-module")
        .position_type(PositionType::SelfDirected)
        .space(Stretch(1.))
        .width(Pixels(EXPANDED_SETTINGS_CARD_W))
        .height(Auto)
        .row_between(Pixels(SPACE_MD))
        .child_space(Pixels(STANDALONE_FX_PAD));
    });
}

#[derive(Default, Lens)]
pub(super) struct ScaleDialog {
    pub user: Arc<Vec<Scale>>,
    editing: bool,
    draft: String,
    error: String,
    notes: Option<Notes>,
}
pub(super) enum SaveScale {
    Open(Notes),
    Edit(String),
    Save,
    Cancel,
}
impl Model for ScaleDialog {
    fn event(&mut self, _: &mut EventContext, event: &mut Event) {
        event.map(|e, _| {
            if let FxRackEvent::CloseFxPopout = e {
                self.editing = false;
            }
        });
        event.map(|e, meta| {
            match e {
                SaveScale::Open(notes) => {
                    self.notes = Some(*notes);
                    self.editing = true;
                    self.draft.clear();
                    self.error.clear();
                }
                SaveScale::Edit(s) => self.draft = s.clone(),
                SaveScale::Save => {
                    if let Some(notes) = self.notes {
                        match color_scales::save(&self.draft, &notes) {
                            Ok(scales) => {
                                self.user = Arc::new(scales);
                                self.editing = false;
                            }
                            Err(e) => self.error = e,
                        }
                    }
                }
                SaveScale::Cancel => self.editing = false,
            }
            meta.consume();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jishyn_dsp::FxRackOrder;

    #[test]
    fn badge_tracks_visual_order_and_display_lane() {
        let badge = |slots: &[u8]| {
            popout_slot_badge(0, 2, &LaneOrderKey::from_order(slots, |_| FxType::Color))
        };
        assert_eq!(badge(&[0, 1, 2]), "BUS A · SLOT 3");
        assert_eq!(badge(&[2, 0, 1]), "BUS A · SLOT 1");
        assert_eq!(badge(&[1, 2]), "BUS A · SLOT 2");
        assert_eq!(badge(&[1]), "BUS A · SLOT 3");

        let order =
            LaneOrderKey::from_order(
                &[0, 1, 2],
                |s| {
                    if s == 1 { FxType::Off } else { FxType::Color }
                },
            );
        assert_eq!(popout_slot_badge(2, 2, &order), "BUS C · SLOT 2");
    }

    #[test]
    fn top_insert_shifts_existing_fx_units_down() {
        let mut order = FxRackOrder::empty_explicit();
        assert!(order.insert_at(1, 0, 0));
        assert!(order.insert_at(1, 1, 1));
        assert!(order.insert_at(1, 0, 2));
        assert_eq!(order.active_slots(1), &[2, 0, 1]);
    }
}
