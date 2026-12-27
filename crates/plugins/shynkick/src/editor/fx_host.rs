use super::*;
use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, FxRackOrder, NUM_FX_SLOTS, mod_matrix::ModUiTelemetry,
};
use jishyn_ui::{
    controls::DirectoryTree,
    fx_rack::{
        FxRackHost, FxRackParams,
        drag_overlay::FxDragState,
        params::{FxBusTopologyParam, FxSlotPluginParams},
    },
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam};
use std::{collections::BTreeMap, sync::Mutex};

#[derive(Default, Copy, Clone)]
struct SlotUi {
    collapsed: bool,
    tab: u8,
    eq: bool,
}
pub struct ShynkickFxRackHost {
    params: Arc<ShynkickParams>,
    pub drag: Arc<FxDragState>,
    queue: Arc<FxEngineSwapQueue>,
    pub bank: Arc<ConvolutionBank>,
    telemetry: Arc<ModUiTelemetry>,
    slots: Mutex<[[SlotUi; NUM_FX_SLOTS]; 3]>,
}
impl ShynkickFxRackHost {
    pub fn new(p: &crate::ShynkickPlugin) -> Self {
        Self {
            params: p.params.clone(),
            drag: Arc::new(FxDragState::new()),
            queue: p.rack.swap_queue(),
            bank: p.rack.convolution_bank(),
            telemetry: p.telemetry.clone(),
            slots: Default::default(),
        }
    }
}
impl FxRackParams for ShynkickParams {
    const WINDOW_SIZE: (u32, u32) = (SHYNKICK_WINDOW_W, SHYNKICK_WINDOW_H);
    fn params_lens() -> impl Lens<Target = Arc<Self>> + Clone {
        ShynkickUiData::params
    }
    fn mod_ui_rev_lens() -> impl Lens<Target = u64> + Clone {
        ShynkickUiData::fx_ui_rev
    }
    fn mod_val_rev_lens() -> impl Lens<Target = u64> + Clone {
        ShynkickUiData::fx_val_rev
    }
    fn impulses_dir_rev_lens() -> impl Lens<Target = u64> + Clone {
        ShynkickUiData::fx_ui_rev
    }
    fn fx_popout_lens() -> impl Lens<Target = jishyn_ui::fx_rack::popout::FxPopoutState> + Clone {
        ShynkickUiData::fx_popout
    }
    fn fx_menu_lens() -> impl Lens<Target = FxOverlayMenuState> + Clone {
        ShynkickUiData::fx_menu
    }
    fn fx_bus_slots(&self, bus: usize) -> &[Box<FxSlotPluginParams>; NUM_FX_SLOTS] {
        &self.routing.rack_order()[bus].slots
    }
    fn fx_bus_enabled_param(&self, bus: usize) -> &BoolParam {
        &self.routing.rack_order()[bus].enabled
    }
    fn fx_bus_muted_param(&self, bus: usize) -> &BoolParam {
        &self.routing.rack_order()[bus].muted
    }
    fn fx_bus_pan_param(&self, bus: usize) -> &FloatParam {
        &self.routing.rack_order()[bus].pan
    }
    fn fx_bus_level_param(&self, bus: usize) -> &FloatParam {
        &self.routing.rack_order()[bus].level
    }
    fn fx_bus_topology(&self) -> &EnumParam<FxBusTopologyParam> {
        &self.routing.fx_topo
    }
    fn fx_conv_ir_paths(&self) -> &Mutex<BTreeMap<String, String>> {
        &self.ir
    }
    fn scope_rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Relaxed))
    }
    fn reconciled_fx_rack_order(&self) -> FxRackOrder {
        let mut order = self.order.snapshot();
        order.reconcile_with_active_mask(self.routing.rack_order().map(|lane| {
            lane.slots.iter().enumerate().fold(0, |mask, (i, s)| {
                mask | (u32::from(
                    jishyn_dsp::FxType::from(s.fx_type.value()) != jishyn_dsp::FxType::Off,
                ) << i)
            })
        }));
        order
    }
    fn fx_curve_bank(&self) -> std::sync::Arc<jishyn_dsp::FxCurveBank> {
        self.fx_curve_bank.current.load_full()
    }
    fn store_fx_bands(&self, bus: usize, slot: usize, bands: [jishyn_dsp::MbBandSettings; 5]) {
        let current = self.fx_curve_bank();
        if current.bands(bus, slot) != &bands {
            let mut bank = (*current).clone();
            bank.set_bands(bus, slot, bands);
            self.fx_curve_bank.store(bank);
        }
    }
    fn store_fx_curve(&self, bus: usize, slot: usize, curve: jishyn_dsp::TransferCurve) {
        let current = self.fx_curve_bank();
        if *current.slot(bus, slot) != curve {
            let mut bank = (*current).clone();
            bank.set(bus, slot, curve);
            self.fx_curve_bank.store(bank);
        }
    }
    fn fx_eq_bank(&self) -> std::sync::Arc<jishyn_dsp::FxEqBank> {
        self.fx_eq_bank.current.load_full()
    }
    fn store_fx_eq_slot(&self, bus: usize, slot: usize, config: jishyn_dsp::EqSlotConfig) {
        let mut bank = self.fx_eq_bank.snapshot();
        if *bank.slot(bus, slot) != config {
            bank.set(bus, slot, config);
            self.fx_eq_bank.store(bank);
        }
    }
    fn store_order(&self, order: FxRackOrder) {
        self.order.store(order)
    }
}
impl FxRackHost for ShynkickFxRackHost {
    type Params = ShynkickParams;
    fn params(&self) -> Arc<Self::Params> {
        self.params.clone()
    }
    fn fx_drag(&self) -> &Arc<FxDragState> {
        &self.drag
    }
    fn fx_swap_queue(&self) -> &FxEngineSwapQueue {
        &self.queue
    }
    fn conv_bank(&self) -> &ConvolutionBank {
        &self.bank
    }
    fn telemetry(&self) -> &ModUiTelemetry {
        &self.telemetry
    }
    fn fx_collapsed(&self, bus: usize, slot: usize) -> bool {
        self.slots.lock().unwrap()[bus][slot].collapsed
    }
    fn set_fx_collapsed(&self, b: usize, s: usize, v: bool) {
        self.slots.lock().unwrap()[b][s].collapsed = v;
    }
    fn toggle_fx_collapsed(&self, b: usize, s: usize) -> bool {
        let mut slots = self.slots.lock().unwrap();
        let v = &mut slots[b][s].collapsed;
        *v = !*v;
        *v
    }
    fn set_lane_collapsed(&self, b: usize, v: bool) {
        for s in &mut self.slots.lock().unwrap()[b] {
            s.collapsed = v;
        }
    }
    fn fx_mb_tab(&self, b: usize, s: usize) -> u8 {
        self.slots.lock().unwrap()[b][s].tab
    }
    fn set_fx_mb_tab(&self, b: usize, s: usize, v: u8) {
        self.slots.lock().unwrap()[b][s].tab = v;
    }
    fn fx_eq_subtab(&self, b: usize, s: usize) -> bool {
        self.slots.lock().unwrap()[b][s].eq
    }
    fn set_fx_eq_subtab(&self, b: usize, s: usize, v: bool) {
        self.slots.lock().unwrap()[b][s].eq = v;
    }
    fn copy_fx_ui_state(&self, b: usize, s: usize, t: usize, i: usize) {
        let mut slots = self.slots.lock().unwrap();
        slots[t][i] = slots[b][s];
    }
    fn impulses_tree_snapshot(&self) -> DirectoryTree {
        Default::default()
    }
    fn expanded_ir_folder_snapshot(&self) -> Option<String> {
        None
    }
}
