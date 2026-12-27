//! 3-Lane Scrollable Modular Master FX Rack (`Bus A`, `Bus B`, `Bus C`,
//! up to `30` active FX Units per lane = `90` total, drag-and-drop reorder/move/duplicate/delete,
//! categorized FX Picker, per-lane Bypass & Mute, and `+` insertion seams).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::widgets::{LedToggleSwitch, notify_scroll_lane_wheeled};
use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::{FxBusTopology, FxType, NUM_FX_SLOTS};
use nih_plug::prelude::{GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::controls::{
    ScrollDropdown, bold_label, build_dropdown_trigger_labels, build_flex_knob_cell_mod,
};

use crate::{theme, tokens};
use params::FxBusTopologyParam;

mod adapters;
pub mod convolution_ops;
pub mod drag_overlay;
mod header;
pub mod params;
pub mod picker_menu;
pub mod popout;
mod scopes;
mod slot_ops;

use adapters::build_fx_unit_body;
use drag_overlay::FxDragState;
use header::build_fx_slot_header;
use picker_menu::FxPickerTarget;
use slot_ops::{lane_name, lane_target_label, set_fx_bus_topology, slot_enabled_for_bus};

pub enum FxRackEvent {
    OpenFxPopout(usize, usize),
    CloseFxPopout,
    ToggleIrFolder(String),
    OpenIrFolder(String),
    SetConvIr(usize, usize, String),
    ClearConvIr(usize, usize),
    BrowseConvIr(usize, usize),
    StepConvIr(usize, usize, i32),
    ShowFxPicker(usize, FxPickerTarget, f32, f32),
    ShowFxUnitMenu(usize, usize, usize, f32, f32),
    ShowFxLaneMenu(usize, f32, f32),
    HideFxOverlayMenu,
}

use crate::controls::DirectoryTree;
use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, FxRackOrder, ModMatrixState, mod_matrix::ModUiTelemetry,
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam};
use params::FxSlotPluginParams;
use picker_menu::FxOverlayMenuState;
use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::AtomicBool},
};

/// Parameter storage and lenses are separate from transient editor state so a host
/// can retain its original parameter nesting and persisted field names.
pub trait FxRackParams: Sized + Send + Sync + 'static {
    /// Map between processing and displayed lane order (an involution).
    fn display_lane(bus: usize) -> usize {
        bus
    }
    const WINDOW_SIZE: (u32, u32);
    fn params_lens() -> impl Lens<Target = Arc<Self>> + Clone;
    fn mod_ui_rev_lens() -> impl Lens<Target = u64> + Clone;
    fn mod_val_rev_lens() -> impl Lens<Target = u64> + Clone;
    fn impulses_dir_rev_lens() -> impl Lens<Target = u64> + Clone;
    fn fx_popout_lens() -> impl Lens<Target = popout::FxPopoutState> + Clone;
    fn fx_menu_lens() -> impl Lens<Target = FxOverlayMenuState> + Clone;
    fn filter_drive_db_flag(_cx: &Context) -> Option<Arc<AtomicBool>> {
        None
    }
    fn fx_bus_slots(&self, bus: usize) -> &[Box<FxSlotPluginParams>; NUM_FX_SLOTS];
    fn fx_bus_enabled_param(&self, bus: usize) -> &BoolParam;
    fn fx_bus_muted_param(&self, bus: usize) -> &BoolParam;
    fn fx_bus_pan_param(&self, bus: usize) -> &FloatParam;
    fn fx_bus_level_param(&self, bus: usize) -> &FloatParam;
    fn fx_bus_topology(&self) -> &EnumParam<FxBusTopologyParam>;
    fn fx_conv_ir_paths(&self) -> &Mutex<BTreeMap<String, String>>;
    fn scope_rate(&self) -> f32;
    fn reconciled_fx_rack_order(&self) -> FxRackOrder;
    fn fx_curve_bank(&self) -> Arc<jishyn_dsp::FxCurveBank>;
    fn store_fx_bands(&self, bus: usize, slot: usize, bands: [jishyn_dsp::MbBandSettings; 5]);
    fn store_fx_curve(&self, bus: usize, slot: usize, curve: jishyn_dsp::TransferCurve);
    fn default_curve_floor(&self) -> jishyn_dsp::CurveFloorDb {
        Default::default()
    }
    fn reset_fx_curve(&self, bus: usize, slot: usize, ty: params::FxTypeParam) {
        let mut curve = jishyn_dsp::TransferCurve::default();
        if ty == params::FxTypeParam::Comp {
            curve.floor = self.default_curve_floor();
        }
        let mut bands = [jishyn_dsp::MbBandSettings::default(); 5];
        if ty == params::FxTypeParam::MultibandComp {
            let floor = self.default_curve_floor();
            for band in &mut bands {
                band.curve.floor = floor;
            }
        }
        self.store_fx_bands(bus, slot, bands);
        self.store_fx_curve(bus, slot, curve);
    }
    fn fx_eq_bank(&self) -> Arc<jishyn_dsp::FxEqBank>;
    fn store_fx_eq_slot(&self, bus: usize, slot: usize, config: jishyn_dsp::EqSlotConfig);
    fn store_order(&self, order: FxRackOrder);
    fn matrix(&self) -> Option<ModMatrixState> {
        None
    }
    fn store_matrix(&self, _matrix: ModMatrixState) {}
}
pub type ModHook = Arc<dyn crate::ModUiHost>;
/// Shared UI services. Hosts without modulation can omit the hook.
pub trait FxRackHost: Send + Sync + 'static {
    type Params: FxRackParams;
    fn params(&self) -> Arc<Self::Params>;
    fn build_popout_sources(&self, _cx: &mut Context, _size: (u32, u32)) {}
    fn supports_mod_matrix(&self) -> bool {
        false
    }
    fn active_mod_hook(&self) -> Option<ModHook> {
        if self.supports_mod_matrix() {
            self.mod_hook()
        } else {
            None
        }
    }
    fn mod_hook(&self) -> Option<ModHook> {
        None
    }
    fn fx_drag(&self) -> &Arc<FxDragState>;
    fn fx_swap_queue(&self) -> &FxEngineSwapQueue;
    fn conv_bank(&self) -> &ConvolutionBank;
    fn telemetry(&self) -> &ModUiTelemetry;
    fn eq_telemetry(&self, bus: usize, slot: usize) -> &jishyn_dsp::EqTelemetry {
        self.telemetry().eq_telemetry(bus, slot)
    }
    fn color_telemetry(&self, bus: usize, slot: usize) -> &jishyn_dsp::ColorTelemetry {
        self.telemetry().color_telemetry(bus, slot)
    }
    fn fx_collapsed(&self, bus: usize, slot: usize) -> bool;
    fn set_fx_collapsed(&self, bus: usize, slot: usize, collapsed: bool);
    fn toggle_fx_collapsed(&self, bus: usize, slot: usize) -> bool;
    fn set_lane_collapsed(&self, bus: usize, collapsed: bool);
    fn fx_mb_tab(&self, bus: usize, slot: usize) -> u8;
    fn set_fx_mb_tab(&self, bus: usize, slot: usize, tab: u8);
    fn fx_eq_subtab(&self, bus: usize, slot: usize) -> bool;
    fn set_fx_eq_subtab(&self, bus: usize, slot: usize, is_eq: bool);
    fn copy_fx_ui_state(&self, from_bus: usize, from_slot: usize, to_bus: usize, to_slot: usize);
    fn impulses_tree_snapshot(&self) -> DirectoryTree;
    fn expanded_ir_folder_snapshot(&self) -> Option<String>;
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LaneOrderKey {
    /// Each entry packs `(slot_idx as u16) | ((fx_type as u16) << 8)`.
    entries: [u16; NUM_FX_SLOTS],
    len: u8,
}

impl Data for LaneOrderKey {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl LaneOrderKey {
    fn from_params<P: FxRackParams>(params: &Arc<P>, bus_idx: usize) -> Self {
        let order = params.reconciled_fx_rack_order();
        let slots = params.fx_bus_slots(bus_idx);
        Self::from_order(order.active_slots(bus_idx), |s| {
            FxType::from(slots[s].fx_type.value())
        })
    }

    fn from_order(active: &[u8], fx_type: impl Fn(usize) -> FxType) -> Self {
        let mut entries = [0u16; NUM_FX_SLOTS];
        let mut len = 0usize;
        for &slot_u8 in active {
            let s = slot_u8 as usize;
            if s < NUM_FX_SLOTS && len < NUM_FX_SLOTS {
                let ty = fx_type(s);
                if ty != FxType::Off {
                    entries[len] = (s as u16) | ((ty as u16) << 8);
                    len += 1;
                }
            }
        }
        Self {
            entries,
            len: len as u8,
        }
    }
}

/// Transparent layout container that records the full 3-lane FX Wing bounds for drag-outside-to-delete.
struct FxWingBoundsTracker {
    drag_state: Arc<FxDragState>,
}

impl FxWingBoundsTracker {
    fn new<'a, F>(cx: &'a mut Context, drag_state: Arc<FxDragState>, content: F) -> Handle<'a, Self>
    where
        F: FnOnce(&mut Context),
    {
        Self { drag_state }
            .build(cx, content)
            .layout_type(LayoutType::Row)
    }
}

impl View for FxWingBoundsTracker {
    fn element(&self) -> Option<&'static str> {
        Some("fx-wing-bounds-tracker")
    }

    fn draw(&self, cx: &mut DrawContext, _canvas: &mut Canvas) {
        self.drag_state.register_wing_bounds(cx.bounds());
    }
}

/// Transparent wrapper recording each lane's `ScrollView` viewport bounds and `Entity` for hit-testing & edge auto-scroll.
struct FxLaneViewportTracker {
    bus_idx: usize,
    drag_state: Arc<FxDragState>,
    scroll_entity: Entity,
}

impl FxLaneViewportTracker {
    fn new<'a, F>(
        cx: &'a mut Context,
        bus_idx: usize,
        drag_state: Arc<FxDragState>,
        content: F,
    ) -> Handle<'a, Self>
    where
        F: FnOnce(&mut Context) -> Entity,
    {
        let mut captured = Entity::null();
        let handle = Self {
            bus_idx,
            drag_state,
            scroll_entity: Entity::null(),
        }
        .build(cx, |cx| {
            captured = content(cx);
        })
        .layout_type(LayoutType::Column);
        handle.modify(|v| v.scroll_entity = captured)
    }
}

impl View for FxLaneViewportTracker {
    fn element(&self) -> Option<&'static str> {
        Some("fx-lane-viewport-tracker")
    }

    fn draw(&self, cx: &mut DrawContext, _canvas: &mut Canvas) {
        self.drag_state
            .register_lane_bounds(self.bus_idx, cx.bounds(), self.scroll_entity);
    }
}

/// Transparent wrapper reporting each mounted FX card's live bounding box to `FxDragState`.
struct FxCardBoundsTracker {
    bus_idx: usize,
    visual_pos: usize,
    slot_idx: usize,
    drag_state: Arc<FxDragState>,
}

impl FxCardBoundsTracker {
    fn new<'a, F>(
        cx: &'a mut Context,
        bus_idx: usize,
        visual_pos: usize,
        slot_idx: usize,
        drag_state: Arc<FxDragState>,
        content: F,
    ) -> Handle<'a, Self>
    where
        F: FnOnce(&mut Context),
    {
        Self {
            bus_idx,
            visual_pos,
            slot_idx,
            drag_state,
        }
        .build(cx, content)
        .layout_type(LayoutType::Column)
    }
}

impl View for FxCardBoundsTracker {
    fn element(&self) -> Option<&'static str> {
        Some("fx-card-bounds-tracker")
    }

    fn draw(&self, cx: &mut DrawContext, _canvas: &mut Canvas) {
        self.drag_state.register_card_bounds(
            self.bus_idx,
            self.visual_pos,
            self.slot_idx,
            cx.bounds(),
        );
    }
}

struct FxLaneScrollGuard {
    hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
}

impl FxLaneScrollGuard {
    fn new<'a, F>(
        cx: &'a mut Context,
        hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
        content: F,
    ) -> Handle<'a, Self>
    where
        F: FnOnce(&mut Context),
    {
        Self { hovered_seam }
            .build(cx, content)
            .layout_type(LayoutType::Column)
    }
}

impl View for FxLaneScrollGuard {
    fn element(&self) -> Option<&'static str> {
        Some("fx-lane-scroll-guard")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, _meta| {
            if let WindowEvent::MouseScroll(_, sy) = window_event {
                if *sy != 0.0 {
                    if self.hovered_seam.take().is_some() {
                        cx.needs_redraw();
                    }
                    notify_scroll_lane_wheeled(cx.mouse().cursorx, cx.mouse().cursory);
                }
            }
        });
    }
}

/// Subtle hoverable `+` insertion seam before an FX Unit.
/// Stays at `z_index == 0` inside the lane `ScrollView` so hit-testing clips naturally;
/// the hovered badge is painted by the sibling `FxInsertSeamOverlay` after `ScrollView`.
struct FxInsertSeam {
    bus_idx: usize,
    insert_pos: usize,
    can_add: bool,
    hovered: bool,
    hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
}

impl FxInsertSeam {
    fn new(
        cx: &mut Context,
        bus_idx: usize,
        insert_pos: usize,
        can_add: bool,
        hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
    ) -> Handle<'_, Self> {
        let handle = Self {
            bus_idx,
            insert_pos,
            can_add,
            hovered: false,
            hovered_seam,
        }
        .build(cx, |_| {})
        .width(Pixels(tokens::FX_UNIT_W))
        .height(Pixels(tokens::FX_UNIT_SEAM_H))
        .hoverable(can_add);
        #[cfg(feature = "ui-inspector")]
        let handle = handle.name(&format!("fx_insert_seam_{bus_idx}_{insert_pos}"));
        handle
    }
}

impl Drop for FxInsertSeam {
    fn drop(&mut self) {
        if self.hovered {
            if let Some((pos, _)) = self.hovered_seam.get() {
                if pos == self.insert_pos {
                    self.hovered_seam.set(None);
                }
            }
        }
    }
}

impl View for FxInsertSeam {
    fn element(&self) -> Option<&'static str> {
        Some("fx-insert-seam")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        if !self.can_add {
            return;
        }
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseOver => {
                self.hovered = true;
                self.hovered_seam.set(Some((self.insert_pos, cx.bounds())));
                cx.needs_redraw();
            }
            WindowEvent::MouseOut => {
                self.hovered = false;
                if let Some((pos, _)) = self.hovered_seam.get() {
                    if pos == self.insert_pos {
                        self.hovered_seam.set(None);
                    }
                }
                cx.needs_redraw();
            }
            WindowEvent::MouseDown(MouseButton::Left) => {
                self.hovered = false;
                self.hovered_seam.set(None);
                let scale = cx.scale_factor().max(0.01);
                cx.emit(FxRackEvent::ShowFxPicker(
                    self.bus_idx,
                    FxPickerTarget::InsertAt(self.insert_pos),
                    cx.mouse().cursorx / scale,
                    cx.mouse().cursory / scale,
                ));
                meta.consume();
            }
            _ => {}
        });
    }

    fn draw(&self, cx: &mut DrawContext, _canvas: &mut Canvas) {
        if self.hovered
            && self
                .hovered_seam
                .get()
                .is_some_and(|(pos, _)| pos == self.insert_pos)
        {
            self.hovered_seam.set(Some((self.insert_pos, cx.bounds())));
        }
    }
}

/// Non-hoverable sibling overlay inside `FxLaneViewportTracker` (drawn after `ScrollView`
/// at `z_index == 0`) that paints the active `FxInsertSeam` badge cleanly above adjacent
/// FX Unit borders while staying clipped to the lane viewport and below root modals.
struct FxInsertSeamOverlay {
    hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
}

impl FxInsertSeamOverlay {
    fn new(
        cx: &mut Context,
        hovered_seam: Rc<Cell<Option<(usize, BoundingBox)>>>,
    ) -> Handle<'_, Self> {
        Self { hovered_seam }
            .build(cx, |_| {})
            .position_type(PositionType::SelfDirected)
            .left(Pixels(0.0))
            .top(Pixels(0.0))
            .size(Percentage(100.0))
            .hoverable(false)
    }
}

impl View for FxInsertSeamOverlay {
    fn element(&self) -> Option<&'static str> {
        Some("fx-insert-seam-overlay")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let Some((insert_pos, b)) = self.hovered_seam.get() else {
            return;
        };
        if b.w <= 4.0 || b.h <= 1.0 {
            return;
        }
        let vp = cx.bounds();
        if vp.w <= 1.0 || vp.h <= 1.0 {
            return;
        }
        let dpx = cx.scale_factor();
        let pal = theme::current_palette(cx);
        let (ar, ag, ab) = pal.accent_rgb();

        canvas.save();
        canvas.intersect_scissor(vp.x, vp.y, vp.w, vp.h);

        let badge_r = 5.5 * dpx;
        let mid_y = if insert_pos == 0 {
            (b.y + badge_r + dpx).max(b.y + b.h * 0.5)
        } else {
            b.y + b.h * 0.5
        };
        let mid_x = b.x + b.w * 0.5;

        let mut line = vg::Path::new();
        line.move_to(b.x + 8.0 * dpx, mid_y);
        line.line_to(b.x + b.w - 8.0 * dpx, mid_y);
        let mut lp = vg::Paint::color(vg::Color::rgba(ar, ag, ab, 175));
        lp.set_line_width(1.25 * dpx);
        canvas.stroke_path(&line, &lp);

        let mut dot = vg::Path::new();
        dot.circle(mid_x, mid_y, badge_r);
        canvas.fill_path(
            &dot,
            &vg::Paint::color(theme::vg_color(&pal.surface_dark, 245)),
        );
        let mut border = vg::Paint::color(vg::Color::rgba(ar, ag, ab, 235));
        border.set_line_width(1.1 * dpx);
        canvas.stroke_path(&dot, &border);

        let arm = 2.8 * dpx;
        let mut plus = vg::Path::new();
        plus.move_to(mid_x - arm, mid_y);
        plus.line_to(mid_x + arm, mid_y);
        plus.move_to(mid_x, mid_y - arm);
        plus.line_to(mid_x, mid_y + arm);
        let mut pp = vg::Paint::color(vg::Color::rgb(ar, ag, ab));
        pp.set_line_width(1.25 * dpx);
        canvas.stroke_path(&plus, &pp);
        canvas.restore();
    }
}

/// Empty lane area below the last FX card:
/// - In multi-lane mode (`!show_prompt`), invisible at rest (zero visual clutter)
/// - In single-lane empty mode (`show_prompt`), renders a subtle resting `"+ Add FX Unit"` card
///   that brightens on hover for clear pointer feedback
/// - Hovering the empty lane displays a lit-up rounded box (`"+ Add FX Unit"` or `"Insert FX..."`)
///   whose vertical center tracks the mouse cursor (clamped inside the empty lane bounds)
/// - Left-click anywhere in the empty lane opens the categorized FX Picker; right-click opens the Lane Menu.
struct FxEmptyLaneZone {
    bus_idx: usize,
    insert_pos: usize,
    can_add: bool,
    is_lane_empty: bool,
    show_prompt: bool,
    hovered_zone: bool,
    cursor_y: f32,
    bold_font: Cell<Option<vg::FontId>>,
}

impl FxEmptyLaneZone {
    fn new(
        cx: &mut Context,
        bus_idx: usize,
        insert_pos: usize,
        can_add: bool,
        is_lane_empty: bool,
        single_lane: bool,
    ) -> Handle<'_, Self> {
        let min_h = if is_lane_empty {
            tokens::FX_UNIT_EMPTY_SLOT_H + 8.0
        } else {
            tokens::FX_UNIT_TRAILING_SLOT_H + 12.0
        };
        Self {
            bus_idx,
            insert_pos,
            can_add,
            is_lane_empty,
            show_prompt: single_lane && is_lane_empty,
            hovered_zone: false,
            cursor_y: 0.0,
            bold_font: Cell::new(None),
        }
        .build(cx, |_| {})
        .cursor(if can_add {
            CursorIcon::Hand
        } else {
            CursorIcon::Default
        })
        .width(Pixels(tokens::FX_UNIT_W))
        .height(Stretch(1.0))
        .min_height(Pixels(min_h))
    }

    #[inline]
    fn highlight_box_rect(&self, bounds: BoundingBox, dpx: f32) -> (f32, f32, f32, f32) {
        let top_pad = if self.is_lane_empty {
            2.0 * dpx
        } else {
            6.0 * dpx
        };
        let bottom_pad = 4.0 * dpx;
        let target_h = if self.is_lane_empty {
            tokens::FX_UNIT_EMPTY_SLOT_H
        } else {
            tokens::FX_UNIT_TRAILING_SLOT_H
        } * dpx;
        let max_h = (bounds.h - top_pad - bottom_pad).max(32.0 * dpx);
        let bh = target_h.min(max_h);
        let min_y = bounds.y + top_pad;
        let max_y = (bounds.y + bounds.h - bh - bottom_pad).max(min_y);
        let by = if self.show_prompt {
            min_y
        } else {
            (self.cursor_y - bh * 0.5).clamp(min_y, max_y)
        };
        (bounds.x, by, bounds.w, bh)
    }
}

impl View for FxEmptyLaneZone {
    fn element(&self) -> Option<&'static str> {
        Some("fx-empty-lane-zone")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseOver => {
                self.hovered_zone = true;
                self.cursor_y = cx.mouse().cursory;
                cx.needs_redraw();
            }
            WindowEvent::MouseMove(_, y) if self.hovered_zone => {
                if (self.cursor_y - *y).abs() > 0.25 {
                    self.cursor_y = *y;
                    cx.needs_redraw();
                }
            }
            WindowEvent::MouseOut => {
                self.hovered_zone = false;
                cx.needs_redraw();
            }
            WindowEvent::MouseDown(MouseButton::Left) if self.can_add => {
                let scale = cx.scale_factor().max(0.01);
                cx.emit(FxRackEvent::ShowFxPicker(
                    self.bus_idx,
                    FxPickerTarget::InsertAt(self.insert_pos),
                    cx.mouse().cursorx / scale,
                    cx.mouse().cursory / scale,
                ));
                meta.consume();
            }
            WindowEvent::MouseDown(MouseButton::Right) => {
                let scale = cx.scale_factor().max(0.01);
                cx.emit(FxRackEvent::ShowFxLaneMenu(
                    self.bus_idx,
                    cx.mouse().cursorx / scale,
                    cx.mouse().cursory / scale,
                ));
                meta.consume();
            }
            _ => {}
        });
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        if !self.can_add || !(self.hovered_zone || self.show_prompt) {
            return;
        }
        let bounds = cx.bounds();
        if bounds.w <= 4.0 || bounds.h <= 8.0 {
            return;
        }
        let dpx = cx.scale_factor();
        let (bx, by, bw, bh) = self.highlight_box_rect(bounds, dpx);
        let pal = theme::current_palette(cx);
        let base_rgb = theme::hex_to_rgb(&pal.surface_hover);
        let (ar, ag, ab) = pal.accent_rgb();
        let (fr, fg, fb) = theme::lerp_rgb(base_rgb, (ar, ag, ab), 0.22);

        let (fill_a, border_a, text_a) = if self.hovered_zone {
            (155, 215, 195)
        } else {
            (42, 95, 140)
        };
        let fill_col = if self.hovered_zone {
            vg::Color::rgba(fr, fg, fb, fill_a)
        } else {
            theme::vg_color(&pal.surface_mid, fill_a)
        };
        let border_col = if self.hovered_zone {
            vg::Color::rgba(ar, ag, ab, border_a)
        } else {
            theme::vg_color(&pal.border_mid, border_a)
        };
        let text_col = theme::vg_color(&pal.text_bright, text_a);

        let mut rect = vg::Path::new();
        rect.rounded_rect(bx, by, bw, bh, 5.0 * dpx);
        canvas.fill_path(&rect, &vg::Paint::color(fill_col));

        let mut stroke = vg::Paint::color(border_col);
        stroke.set_line_width(1.35 * dpx);
        canvas.stroke_path(&rect, &stroke);

        let mut text_paint = vg::Paint::color(text_col);
        if let Some(font_id) = crate::shell::ensure_canvas_bold_font(canvas, &self.bold_font) {
            text_paint.set_font(&[font_id]);
        }
        text_paint.set_font_size(11.0 * dpx);
        text_paint.set_text_align(vg::Align::Center);
        text_paint.set_text_baseline(vg::Baseline::Middle);
        let _ = canvas.fill_text(
            bx + bw * 0.5,
            by + bh * 0.5,
            if self.show_prompt {
                "+ Add FX Unit"
            } else {
                "Insert FX..."
            },
            &text_paint,
        );
    }
}

/// Lane header row container that listens for right-click anywhere inside the header to open the Lane Context Menu.
struct FxLaneHeaderRow {
    bus_idx: usize,
}

impl FxLaneHeaderRow {
    fn new<'a, F>(cx: &'a mut Context, bus_idx: usize, content: F) -> Handle<'a, Self>
    where
        F: FnOnce(&mut Context),
    {
        Self { bus_idx }
            .build(cx, content)
            .layout_type(LayoutType::Row)
    }
}

impl View for FxLaneHeaderRow {
    fn element(&self) -> Option<&'static str> {
        Some("fx-lane-header-row")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| {
            if let WindowEvent::MouseDown(MouseButton::Right) = window_event {
                let scale = cx.scale_factor().max(0.01);
                cx.emit(FxRackEvent::ShowFxLaneMenu(
                    self.bus_idx,
                    cx.mouse().cursorx / scale,
                    cx.mouse().cursory / scale,
                ));
                meta.consume();
            }
        });
    }
}

fn build_lane_route_dropdown<P: FxRackParams>(
    cx: &mut Context,
    bus_idx: usize,
    params: Arc<P>,
    gui_context: Arc<dyn GuiContext>,
) {
    const BUS_A_TARGETS: &[(&str, u8)] = &[("-> MST", 0), ("-> B", 1), ("-> C", 2)];
    const BUS_B_TARGETS: &[(&str, u8)] = &[("-> MST", 0), ("-> C", 2)];

    let items: &'static [(&'static str, u8)] = if P::display_lane(2) == 0 {
        if bus_idx == 0 {
            &[("-> MST", 0), ("-> A", 2), ("-> B", 1)]
        } else {
            &[("-> MST", 0), ("-> A", 2)]
        }
    } else if bus_idx == 0 {
        BUS_A_TARGETS
    } else {
        BUS_B_TARGETS
    };
    let cur_target = move |topo: FxBusTopology| -> u8 {
        if bus_idx == 0 {
            topo.bus_a_target()
        } else {
            topo.bus_b_target()
        }
    };
    let next_topo_for = move |topo: FxBusTopology, target: u8| -> FxBusTopologyParam {
        let next = if bus_idx == 0 {
            FxBusTopology::from_lane_targets(target, topo.bus_b_target())
        } else {
            FxBusTopology::from_lane_targets(topo.bus_a_target(), target)
        };
        FxBusTopologyParam::from(next)
    };

    let p_scroll = params.clone();
    let g_scroll = gui_context.clone();
    let p_trig = params.clone();
    let p_pop = params.clone();
    let g_pop = gui_context;

    ScrollDropdown::new(
        cx,
        move |cx, delta| {
            let cur: FxBusTopology = p_scroll.fx_bus_topology().value().into();
            let target = cur_target(cur);
            let pos = items.iter().position(|&(_, t)| t == target).unwrap_or(0);
            let next = (pos as isize + delta).clamp(0, items.len() as isize - 1) as usize;
            if next != pos {
                set_fx_bus_topology(&p_scroll, &g_scroll, next_topo_for(cur, items[next].1));
                cx.emit(crate::UiKitEvent::ModUiChanged);
            }
        },
        move |cx| {
            let p_trig = p_trig.clone();
            let p_pop = p_pop.clone();
            let g_pop = g_pop.clone();
            Dropdown::new(
                cx,
                move |cx| {
                    let p_lbl = p_trig.clone();
                    HStack::new(cx, move |cx| {
                        build_dropdown_trigger_labels(
                            cx,
                            P::params_lens().map(move |p| {
                                let topo: FxBusTopology = p.fx_bus_topology().value().into();
                                let _ = &p_lbl;
                                match cur_target(topo) {
                                    2 if P::display_lane(2) == 0 => "-> A",
                                    t => lane_target_label(t),
                                }
                                .to_string()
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
                    for &(label, target) in items {
                        let p_set = p_pop.clone();
                        let g_set = g_pop.clone();
                        bold_label(cx, label, "dropdown-item").on_press(move |cx| {
                            let cur: FxBusTopology = p_set.fx_bus_topology().value().into();
                            set_fx_bus_topology(&p_set, &g_set, next_topo_for(cur, target));
                            cx.emit(crate::UiKitEvent::ModUiChanged);
                            cx.emit(PopupEvent::Close);
                        });
                    }
                },
            )
        },
    )
    .toggle_class(
        "routing-pill-active",
        P::params_lens().map(move |p| {
            let topo: FxBusTopology = p.fx_bus_topology().value().into();
            cur_target(topo) != 0
        }),
    )
    .width(Stretch(1.0))
    .height(Pixels(tokens::CONTROL_H));
}

fn build_lane_mute_button<P: FxRackParams>(
    cx: &mut Context,
    bus_idx: usize,
    params: Arc<P>,
    gui_context: Arc<dyn GuiContext>,
) {
    Button::new(
        cx,
        move |cx| {
            let setter = ParamSetter::new(gui_context.as_ref());
            let param = params.fx_bus_muted_param(bus_idx);
            setter.begin_set_parameter(param);
            setter.set_parameter(param, !param.value());
            setter.end_set_parameter(param);
            cx.emit(crate::UiKitEvent::ModUiChanged);
        },
        |cx| {
            bold_label(cx, "M", "fx-lane-mute-text")
                .child_space(Stretch(1.0))
                .hoverable(false)
        },
    )
    .class("fx-lane-mute-btn")
    .checked(P::params_lens().map(move |p| p.fx_bus_muted_param(bus_idx).value()))
    .width(Pixels(tokens::FX_LANE_MUTE_W))
    .height(Pixels(tokens::FX_LANE_MUTE_H))
    .top(Stretch(1.0))
    .bottom(Stretch(1.0));
}

fn build_lane_header<P: FxRackParams>(
    cx: &mut Context,
    bus_idx: usize,
    params: Arc<P>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<dyn FxRackHost<Params = P>>,
) {
    let title = lane_name(P::display_lane(bus_idx));
    let (lvl_dest, pan_dest) = match bus_idx {
        0 => (ModDestination::BusALevel, ModDestination::BusAPan),
        1 => (ModDestination::BusBLevel, ModDestination::BusBPan),
        _ => (ModDestination::BusCLevel, ModDestination::BusCPan),
    };

    FxLaneHeaderRow::new(cx, bus_idx, move |cx| {
        let p_hdr = params.clone();
        let g_hdr = gui_context.clone();
        let p_mute = params.clone();
        let g_mute = gui_context;
        let p_cnt = params.clone();
        VStack::new(cx, move |cx| {
            // Top row: BUS A/B/C + Bypass LED + Mute [M] + active count
            HStack::new(cx, move |cx| {
                bold_label(cx, title, "module-title")
                    .width(Auto)
                    .height(Stretch(1.0))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));

                LedToggleSwitch::new(
                    cx,
                    P::params_lens(),
                    move |p| p.fx_bus_enabled_param(bus_idx),
                    "",
                    "",
                )
                .width(Pixels(tokens::FX_LANE_LED_SIZE))
                .height(Pixels(tokens::FX_LANE_LED_SIZE))
                .top(Stretch(1.0))
                .bottom(Stretch(1.0));

                build_lane_mute_button(cx, bus_idx, p_mute, g_mute);

                let cnt_lens = P::mod_ui_rev_lens().map(move |_| {
                    let count = p_cnt.reconciled_fx_rack_order().len(bus_idx);
                    if count > 0 {
                        format!("{count}/{NUM_FX_SLOTS}")
                    } else {
                        String::new()
                    }
                });
                bold_label(cx, cnt_lens, "fx-lane-count")
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .child_left(Stretch(1.0))
                    .child_right(Pixels(tokens::SPACE_XS))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));
            })
            .col_between(Pixels(tokens::FX_LANE_HEADER_GAP))
            .width(Stretch(1.0))
            .height(Pixels(tokens::MACRO_HDR_H + tokens::SPACE_XS));

            if bus_idx < 2 {
                build_lane_route_dropdown(cx, bus_idx, p_hdr, g_hdr);
            } else {
                bold_label(cx, "-> MST", "mini-label")
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::PILL_H))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0));
            }
        })
        .row_between(Pixels(tokens::SPACE_SM))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Stretch(1.0))
        .height(Stretch(1.0));

        HStack::new(cx, move |cx| {
            if let Some(hook) = mod_ui.active_mod_hook() {
                build_flex_knob_cell_mod(
                    cx,
                    P::params_lens(),
                    move |p| p.fx_bus_level_param(bus_idx),
                    "LEVEL",
                    false,
                    tokens::KNOB_OSC,
                    lvl_dest,
                    hook.clone(),
                    0,
                );
                build_flex_knob_cell_mod(
                    cx,
                    P::params_lens(),
                    move |p| p.fx_bus_pan_param(bus_idx),
                    "PAN",
                    true,
                    tokens::KNOB_OSC,
                    pan_dest,
                    hook,
                    0,
                );
            } else {
                crate::controls::build_flex_knob_cell(
                    cx,
                    P::params_lens(),
                    move |p| p.fx_bus_level_param(bus_idx),
                    "LEVEL",
                    false,
                    tokens::KNOB_OSC,
                );
                crate::controls::build_flex_knob_cell(
                    cx,
                    P::params_lens(),
                    move |p| p.fx_bus_pan_param(bus_idx),
                    "PAN",
                    true,
                    tokens::KNOB_OSC,
                );
            }
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .child_top(Stretch(1.0))
        .child_bottom(Stretch(1.0))
        .width(Pixels(tokens::FX_LANE_KNOBS_W))
        .height(Stretch(1.0));
    })
    .class("fx-bus-header")
    .col_between(Pixels(tokens::SPACE_SM))
    .height(Pixels(tokens::FX_LANE_HEADER_H))
    .width(Stretch(1.0));
}

fn build_fx_unit_card<P: FxRackParams>(
    cx: &mut Context,
    bus_idx: usize,
    visual_pos: usize,
    slot_idx: usize,
    params: Arc<P>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<dyn FxRackHost<Params = P>>,
) {
    let drag_ref = mod_ui.fx_drag().clone();
    let drag_dim = mod_ui.fx_drag().clone();
    let p_dim = params.clone();
    FxCardBoundsTracker::new(cx, bus_idx, visual_pos, slot_idx, drag_ref, move |cx| {
        VStack::new(cx, move |cx| {
            build_fx_slot_header(
                cx,
                bus_idx,
                visual_pos,
                slot_idx,
                params.clone(),
                gui_context.clone(),
                mod_ui.clone(),
            );

            let p_body = params.clone();
            let g_body = gui_context.clone();
            let m_body = mod_ui.clone();
            let m_col_key = mod_ui.clone();
            Binding::new(
                cx,
                P::params_lens().map(move |data| {
                    (
                        data.fx_bus_slots(bus_idx)[slot_idx].fx_type.value() as usize,
                        m_col_key.fx_collapsed(bus_idx, slot_idx),
                    )
                }),
                move |cx, slot_view_lens| {
                    let (fx_idx, is_collapsed) = slot_view_lens.get(cx);
                    let fx_type = FxType::from_index(fx_idx);
                    if fx_type == FxType::Off || is_collapsed {
                        return;
                    }
                    build_fx_unit_body(
                        cx,
                        fx_type,
                        bus_idx,
                        slot_idx,
                        p_body.clone(),
                        g_body.clone(),
                        m_body.clone(),
                    );
                },
            );
        })
        .class("hardware-module")
        .class("fx-full-card")
        .toggle_class(
            "module-disabled",
            P::mod_ui_rev_lens().map(move |_| !slot_enabled_for_bus(&p_dim, bus_idx, slot_idx)),
        )
        .opacity(P::mod_val_rev_lens().map(move |_| {
            if drag_dim.is_dragging_source_move(bus_idx, slot_idx) {
                0.35
            } else {
                1.0
            }
        }))
        .width(Pixels(tokens::FX_UNIT_W))
        .height(Auto)
        .row_between(Pixels(tokens::SPACE_SM));
    })
    .width(Pixels(tokens::FX_UNIT_W))
    .height(Auto);
}

/// Right Wing: 3-lane scrollable modular FX Rack (`Bus A`, `Bus B`, `Bus C`, up to 30 active FX Units each).
fn build_lanes<P: FxRackParams>(
    cx: &mut Context,
    params: Arc<P>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<dyn FxRackHost<Params = P>>,
    lanes: std::ops::Range<usize>,
) {
    let drag_wing = mod_ui.fx_drag().clone();
    let single_lane = lanes.len() == 1;
    FxWingBoundsTracker::new(cx, drag_wing, move |cx| {
        for bus_idx in lanes {
            let p_lane = params.clone();
            let g_lane = gui_context.clone();
            let m_lane = mod_ui.clone();
            VStack::new(cx, move |cx| {
                build_lane_header(cx, bus_idx, p_lane.clone(), g_lane.clone(), m_lane.clone());

                let drag_vp = m_lane.fx_drag().clone();
                let hovered_seam = Rc::new(Cell::new(None));
                let hovered_seam_ov = hovered_seam.clone();
                FxLaneViewportTracker::new(cx, bus_idx, drag_vp, move |cx| {
                    let p_sv = p_lane.clone();
                    let g_sv = g_lane.clone();
                    let m_sv = m_lane.clone();
                    let hovered_seam_guard = hovered_seam.clone();
                    let scroll_entity = ScrollView::new(cx, 0.0, 0.0, false, true, move |cx| {
                        let p_guard = p_sv.clone();
                        let g_guard = g_sv.clone();
                        let m_guard = m_sv.clone();
                        let hovered_seam_bind = hovered_seam_guard.clone();
                        FxLaneScrollGuard::new(cx, hovered_seam_guard.clone(), move |cx| {
                            let p_bind = p_guard.clone();
                            let g_bind = g_guard.clone();
                            let m_bind = m_guard.clone();
                            let hovered_seam_item = hovered_seam_bind.clone();
                            Binding::new(
                                cx,
                                P::params_lens()
                                    .map(move |data| LaneOrderKey::from_params(data, bus_idx)),
                                move |cx, key_lens| {
                                    let key = key_lens.get(cx);
                                    let count = key.len as usize;
                                    m_bind.fx_drag().set_lane_card_count(bus_idx, count);

                                    let can_add = count < NUM_FX_SLOTS;
                                    for (visual_pos, &entry) in
                                        key.entries.iter().enumerate().take(count)
                                    {
                                        if visual_pos > 0 || can_add {
                                            FxInsertSeam::new(
                                                cx,
                                                bus_idx,
                                                visual_pos,
                                                can_add,
                                                hovered_seam_item.clone(),
                                            );
                                        }
                                        let slot_idx = (entry & 0xFF) as usize;
                                        build_fx_unit_card(
                                            cx,
                                            bus_idx,
                                            visual_pos,
                                            slot_idx,
                                            p_bind.clone(),
                                            g_bind.clone(),
                                            m_bind.clone(),
                                        );
                                    }

                                    let zone = FxEmptyLaneZone::new(
                                        cx,
                                        bus_idx,
                                        count,
                                        can_add,
                                        count == 0,
                                        single_lane,
                                    );
                                    #[cfg(feature = "ui-inspector")]
                                    let zone = if single_lane {
                                        zone.name("fx_insert")
                                    } else {
                                        zone
                                    };
                                    if single_lane && count > 0 {
                                        // Keep the insertion target visible beneath two compact FX Units.
                                        zone.min_height(Pixels(
                                            tokens::CONTROL_H * 2. + tokens::SPACE_SM,
                                        ));
                                    }
                                },
                            );
                        })
                        .child_right(Pixels(tokens::FX_LANE_SCROLL_GUTTER))
                        .width(Stretch(1.0))
                        .height(Auto)
                        // Required so the ScrollView inner container doesn't shrink to content height and collapse `FxEmptyLaneZone`.
                        .min_height(Percentage(100.0));
                    })
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .entity();
                    FxInsertSeamOverlay::new(cx, hovered_seam_ov);
                    scroll_entity
                })
                .class("fx-lane-viewport")
                .opacity(P::params_lens().map(move |p| {
                    if p.fx_bus_muted_param(bus_idx).value() {
                        0.42
                    } else if !p.fx_bus_enabled_param(bus_idx).value() {
                        0.58
                    } else {
                        1.0
                    }
                }))
                .width(Stretch(1.0))
                .height(Stretch(1.0));
            })
            .class("fx-lane")
            .toggle_class(
                "fx-lane-bypassed",
                P::params_lens().map(move |p| !p.fx_bus_enabled_param(bus_idx).value()),
            )
            .toggle_class(
                "fx-lane-muted",
                P::params_lens().map(move |p| p.fx_bus_muted_param(bus_idx).value()),
            )
            .row_between(Pixels(tokens::SPACE_SM))
            .width(Stretch(1.0))
            .height(Stretch(1.0));
        }
    })
    .col_between(Pixels(tokens::SPACE_MD))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxRackLayoutMode {
    #[default]
    ThreeLane,
    SingleLaneTabbed,
}

#[derive(Default, Lens)]
struct LaneSelection {
    active: usize,
}
struct SelectLane(usize);
impl LaneSelection {
    fn select(&mut self, lane: usize) {
        if lane < jishyn_dsp::NUM_FX_BUSES {
            self.active = lane;
        }
    }
}
impl Model for LaneSelection {
    fn event(&mut self, _cx: &mut EventContext, event: &mut Event) {
        event.map(|SelectLane(lane), meta| {
            self.select(*lane);
            meta.consume();
        });
    }
}

/// Mount inside the wing. Mount the picker and drag overlays at the editor root.
pub fn build_fx_rack_wing<P: FxRackParams>(
    cx: &mut Context,
    gui_context: Arc<dyn GuiContext>,
    host: Arc<dyn FxRackHost<Params = P>>,
    mode: FxRackLayoutMode,
) {
    let params = host.params();
    if mode == FxRackLayoutMode::ThreeLane {
        build_lanes(cx, params, gui_context, host, 0..jishyn_dsp::NUM_FX_BUSES);
        return;
    }
    VStack::new(cx, move |cx| {
        LaneSelection {
            active: P::display_lane(0),
        }
        .build(cx);
        HStack::new(cx, |cx| {
            for (bus, label) in ["A", "B", "C"].into_iter().enumerate() {
                let index = bus;
                let bus = P::display_lane(index);
                if index > 0 {
                    Element::new(cx).class("seg-tab-sep").width(Pixels(1.));
                }
                let _tab = Button::new(
                    cx,
                    move |cx| cx.emit(SelectLane(bus)),
                    move |cx| {
                        bold_label(cx, label, "seg-tab-label")
                            .hoverable(false)
                            .opacity(P::params_lens().map(move |p| {
                                if !p.fx_bus_enabled_param(bus).value()
                                    || p.fx_bus_muted_param(bus).value()
                                {
                                    0.55
                                } else {
                                    1.
                                }
                            }))
                    },
                )
                .class("seg-tab-item")
                .toggle_class("seg-tab-first", index == 0)
                .toggle_class("seg-tab-last", index == 2)
                .toggle_class(
                    "seg-tab-active",
                    LaneSelection::active.map(move |lane| *lane == bus),
                )
                .width(Stretch(1.))
                .height(Stretch(1.));
                #[cfg(feature = "ui-inspector")]
                let _ = _tab.name(["fx_tab_a", "fx_tab_b", "fx_tab_c"][index]);
            }
        })
        .class("seg-tab-bar")
        .height(Pixels(tokens::CONTROL_H));
        Binding::new(cx, LaneSelection::active, move |cx, lens| {
            let bus = lens.get(cx);
            host.fx_drag().reset_lanes();
            build_lanes(
                cx,
                params.clone(),
                gui_context.clone(),
                host.clone(),
                bus..bus + 1,
            );
        });
    })
    .width(Pixels(tokens::FX_UNIT_W + tokens::FX_LANE_SCROLL_GUTTER))
    .height(Stretch(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_lane_tab_selection() {
        let mut tabs = LaneSelection::default();
        assert_eq!(tabs.active, 0);
        for lane in [2, 1, 1, 0, 2] {
            tabs.select(lane);
            assert_eq!(tabs.active, lane);
        }
        tabs.select(3);
        assert_eq!(tabs.active, 2);
    }
}
