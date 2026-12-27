use super::{BASE_HEIGHT, BASE_WIDTH, JishynPluginParams, ModUiState, UiData};
use jishyn_dsp::NUM_FX_SLOTS;
use jishyn_ui::fx_rack::{
    FxRackHost, FxRackParams, ModHook, drag_overlay::FxDragState, params::FxBusTopologyParam,
};
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;
pub(super) mod convolution_ops;
pub(super) struct JishynFxRackHost(pub Arc<ModUiState>);

use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, FxRackOrder, ModMatrixState, mod_matrix::ModUiTelemetry,
};
use jishyn_ui::controls::DirectoryTree;
use jishyn_ui::fx_rack::params::FxSlotPluginParams;
use jishyn_ui::fx_rack::picker_menu::FxOverlayMenuState;
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam};
use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::AtomicBool},
};

impl FxRackParams for JishynPluginParams {
    const WINDOW_SIZE: (u32, u32) = (BASE_WIDTH, BASE_HEIGHT);
    fn params_lens() -> impl Lens<Target = Arc<Self>> + Clone {
        UiData::params
    }
    fn mod_ui_rev_lens() -> impl Lens<Target = u64> + Clone {
        UiData::mod_ui_rev
    }
    fn mod_val_rev_lens() -> impl Lens<Target = u64> + Clone {
        UiData::mod_val_rev
    }
    fn impulses_dir_rev_lens() -> impl Lens<Target = u64> + Clone {
        UiData::impulses_dir_rev
    }
    fn fx_popout_lens() -> impl Lens<Target = jishyn_ui::fx_rack::popout::FxPopoutState> + Clone {
        UiData::fx_popout
    }
    fn fx_menu_lens() -> impl Lens<Target = FxOverlayMenuState> + Clone {
        UiData::fx_menu
    }
    fn filter_drive_db_flag(cx: &Context) -> Option<Arc<AtomicBool>> {
        cx.data::<UiData>().map(|d| d.filter_drive_db_flag.clone())
    }
    fn fx_bus_slots(&self, bus: usize) -> &[Box<FxSlotPluginParams>; NUM_FX_SLOTS] {
        self.fx_bus_slots(bus)
    }
    fn fx_bus_enabled_param(&self, bus: usize) -> &BoolParam {
        self.fx_bus_enabled_param(bus)
    }
    fn fx_bus_muted_param(&self, bus: usize) -> &BoolParam {
        self.fx_bus_muted_param(bus)
    }
    fn fx_bus_pan_param(&self, bus: usize) -> &FloatParam {
        self.fx_bus_pan_param(bus)
    }
    fn fx_bus_level_param(&self, bus: usize) -> &FloatParam {
        self.fx_bus_level_param(bus)
    }
    fn fx_bus_topology(&self) -> &EnumParam<FxBusTopologyParam> {
        &self.fx_bus_topology
    }
    fn fx_conv_ir_paths(&self) -> &Mutex<BTreeMap<String, String>> {
        &self.fx_conv_ir_paths
    }
    fn scope_rate(&self) -> f32 {
        self.scope_rate.get()
    }
    fn reconciled_fx_rack_order(&self) -> FxRackOrder {
        self.reconciled_fx_rack_order()
    }
    fn default_curve_floor(&self) -> jishyn_dsp::CurveFloorDb {
        crate::presets::JishynConfig::load().default_curve_floor_db
    }
    fn fx_curve_bank(&self) -> std::sync::Arc<jishyn_dsp::FxCurveBank> {
        self.fx_curve_bank.0.load_full()
    }
    fn store_fx_bands(&self, bus: usize, slot: usize, bands: [jishyn_dsp::MbBandSettings; 5]) {
        let current = self.fx_curve_bank();
        if current.bands(bus, slot) != &bands {
            let mut bank = (*current).clone();
            bank.set_bands(bus, slot, bands);
            self.fx_curve_bank.store_value(bank);
        }
    }
    fn store_fx_curve(&self, bus: usize, slot: usize, curve: jishyn_dsp::TransferCurve) {
        let current = self.fx_curve_bank();
        if *current.slot(bus, slot) != curve {
            let mut bank = (*current).clone();
            bank.set(bus, slot, curve);
            self.fx_curve_bank.store_value(bank);
        }
    }
    fn fx_eq_bank(&self) -> std::sync::Arc<jishyn_dsp::FxEqBank> {
        self.fx_eq_bank.0.load_full()
    }
    fn store_fx_eq_slot(&self, bus: usize, slot: usize, config: jishyn_dsp::EqSlotConfig) {
        let mut bank = self.fx_eq_bank.snapshot();
        if *bank.slot(bus, slot) != config {
            bank.set(bus, slot, config);
            self.fx_eq_bank.store_value(bank);
        }
    }
    fn store_order(&self, order: FxRackOrder) {
        self.fx_rack_order.store_value(order)
    }
    fn matrix(&self) -> Option<ModMatrixState> {
        Some(self.mod_matrix.snapshot())
    }
    fn store_matrix(&self, matrix: ModMatrixState) {
        self.mod_matrix.store_value(matrix)
    }
}
impl FxRackHost for JishynFxRackHost {
    type Params = JishynPluginParams;
    fn params(&self) -> Arc<Self::Params> {
        self.0.params.clone()
    }
    fn build_popout_sources(&self, cx: &mut Context, size: (u32, u32)) {
        use jishyn_dsp::mod_matrix::ModMatrixSource as Source;
        use jishyn_ui::tokens::*;
        // The scrim covers the normal source dock. Keep the same draggable pills available here.
        VStack::new(cx, |cx| {
            for row in [
                Source::MODSEQS.as_slice(),
                Source::ENVS.as_slice(),
                Source::MACROS.as_slice(),
                Source::PERF.as_slice(),
            ] {
                HStack::new(cx, |cx| {
                    for &src in row {
                        super::ModSourcePill::new(cx, src, self.0.clone())
                            .width(Stretch(1.))
                            .height(Stretch(1.));
                    }
                })
                .col_between(Pixels(SPACE_XS))
                .height(Pixels(CONTROL_H));
            }
        })
        .class("hardware-module")
        .position_type(PositionType::SelfDirected)
        .width(Pixels(size.0 as f32))
        .height(Auto)
        .top(Pixels((BASE_HEIGHT + size.1) as f32 / 2. + SPACE_LG))
        .left(Stretch(1.))
        .right(Stretch(1.))
        .child_space(Pixels(CARD_PAD))
        .row_between(Pixels(SPACE_XS));
    }
    fn supports_mod_matrix(&self) -> bool {
        true
    }
    fn mod_hook(&self) -> Option<ModHook> {
        Some(self.0.clone())
    }
    fn fx_drag(&self) -> &Arc<FxDragState> {
        &self.0.fx_drag
    }
    fn fx_swap_queue(&self) -> &FxEngineSwapQueue {
        &self.0.fx_swap_queue
    }
    fn conv_bank(&self) -> &ConvolutionBank {
        &self.0.conv_bank
    }
    fn telemetry(&self) -> &ModUiTelemetry {
        &self.0.telemetry
    }
    fn fx_collapsed(&self, bus: usize, slot: usize) -> bool {
        self.0.fx_collapsed(bus, slot)
    }
    fn set_fx_collapsed(&self, bus: usize, slot: usize, collapsed: bool) {
        self.0.set_fx_collapsed(bus, slot, collapsed)
    }
    fn toggle_fx_collapsed(&self, bus: usize, slot: usize) -> bool {
        self.0.toggle_fx_collapsed(bus, slot)
    }
    fn set_lane_collapsed(&self, bus: usize, collapsed: bool) {
        self.0.set_lane_collapsed(bus, collapsed)
    }
    fn fx_mb_tab(&self, bus: usize, slot: usize) -> u8 {
        self.0.fx_mb_tab(bus, slot)
    }
    fn set_fx_mb_tab(&self, bus: usize, slot: usize, tab: u8) {
        self.0.set_fx_mb_tab(bus, slot, tab)
    }
    fn fx_eq_subtab(&self, bus: usize, slot: usize) -> bool {
        self.0.fx_eq_subtab(bus, slot)
    }
    fn set_fx_eq_subtab(&self, bus: usize, slot: usize, is_eq: bool) {
        self.0.set_fx_eq_subtab(bus, slot, is_eq)
    }
    fn copy_fx_ui_state(&self, from_bus: usize, from_slot: usize, to_bus: usize, to_slot: usize) {
        self.0
            .copy_fx_ui_state(from_bus, from_slot, to_bus, to_slot)
    }
    fn impulses_tree_snapshot(&self) -> DirectoryTree {
        self.0.impulses_tree_snapshot()
    }
    fn expanded_ir_folder_snapshot(&self) -> Option<String> {
        self.0.expanded_ir_folder_snapshot()
    }
}
