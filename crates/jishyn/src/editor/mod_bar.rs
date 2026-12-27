//! Draggable Modulation Source Pills and 60 Hz frame-driven UI sync (external async state,
//! DAW automation dimming, FX engine garbage draining, and FX drag auto-scroll).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jishyn_dsp::mod_matrix::{
    ModDestination, ModMatrixSource, ModSlot, ModUiTelemetry, NUM_MOD_DESTS, NUM_MOD_SLOTS,
};
use jishyn_dsp::modseq::{MODSEQ_PALETTE_TILES, ModSeqPaletteTile, NUM_MODSEQS};
use jishyn_dsp::{FxEngineSwapQueue, FxType, NUM_FX_BUSES, NUM_FX_SLOTS};
use jishyn_ui::ModUiHost;
use nih_plug_vizia::vizia::prelude::*;

use super::fx_drag_overlay::FxDragState;
use super::modseq::ModSeqSubTab;
use super::{BottomTab, UiData, UiEvent};
use crate::JishynPluginParams;
use crate::presets::{ModCurvePresetFile, ModCurvePresetKind};

use jishyn_ui::fx_rack::popout::POPOUT_MOD_TAG;
fn drop_target_visible(tag: u8, active_tab: u8, modal: bool) -> bool {
    if modal {
        tag == POPOUT_MOD_TAG
    } else {
        tag == 0 || tag == active_tab
    }
}

const UNSET_U8: u8 = 255;
const UNSET_DEST: u16 = u16::MAX;

/// Converts `BottomTab` to the visibility tag used for drop-target hit testing (`1..=3`, `0` = always visible).
#[inline]
pub(crate) fn bottom_tab_tag(tab: BottomTab) -> u8 {
    match tab {
        BottomTab::VoiceEnv => 1,
        BottomTab::ModSeq => 2,
        BottomTab::Routing => 3,
    }
}

pub(crate) struct PendingModCurveLoad {
    pub seq_idx: usize,
    pub preset: ModCurvePresetFile,
    pub display_name: String,
}

pub(crate) struct PendingPatchLoad {
    pub load_gen: Option<u64>,
    pub patch: crate::presets::JishynPatch,
    pub name: String,
    pub path: Option<std::path::PathBuf>,
    pub preloaded_wts: Option<[Option<(std::path::PathBuf, Arc<jishyn_dsp::Wavetable>)>; 4]>,
}

/// Shared lock-free UI coordination state for drag-and-drop assignment, drop rects, and inspector focus.
pub(crate) struct ModUiState {
    pub params: Arc<JishynPluginParams>,
    pub telemetry: Arc<ModUiTelemetry>,
    pub fx_swap_queue: Arc<FxEngineSwapQueue>,
    pub conv_bank: Arc<jishyn_dsp::ConvolutionBank>,
    pub impulses_tree: Mutex<crate::presets::DirectoryTree>,
    pub expanded_ir_folder: Mutex<Option<String>>,
    pub fx_drag: Arc<FxDragState>,
    param_index: crate::presets::ParamIndex,
    dragging_source: AtomicU8,
    drag_cursor: Mutex<(f32, f32)>,
    drag_moved: AtomicBool,
    active_mod_source: AtomicU8,
    hover_dest: AtomicU16,
    active_bottom_tab: AtomicU8,
    active_modseq_subtab: AtomicU8,
    active_view_mode: AtomicU8,
    fx_eq_mask: [AtomicU32; NUM_FX_BUSES],
    mb_dist_tab: [[AtomicU8; NUM_FX_SLOTS]; NUM_FX_BUSES],
    inspected_dest: AtomicU16,
    inspected_slot: AtomicU8,
    active_stamp: AtomicU8,
    active_modseq_rows: [AtomicU8; NUM_MODSEQS],
    saved_modseq_step_sync: [AtomicU8; NUM_MODSEQS],
    mseg_snap: AtomicBool,
    last_enabled_mask: AtomicU64,
    external_sync_rev: AtomicU64,
    last_external_sync_rev: AtomicU64,
    mod_curve_dirty_rev: AtomicU64,
    preset_dirty_rev: AtomicU64,
    last_mod_curve_dirty_rev: AtomicU64,
    last_preset_dirty_rev: AtomicU64,
    last_conv_ui_rev: AtomicU64,
    drag_scroll_tick: AtomicU64,
    external_dirs_dirty: AtomicBool,
    pending_preset_saved: Mutex<Option<(String, Option<std::path::PathBuf>)>>,
    pending_mod_curve_load: Mutex<Option<PendingModCurveLoad>>,
    pending_mod_curve_saved: Mutex<Option<(usize, ModCurvePresetKind, String)>>,
    pending_patch: Mutex<Option<PendingPatchLoad>>,
    preset_load_gen: AtomicU64,
    preset_dirty: super::preset_dirty::PresetDirtyTracker,
    wt_load_gen: [AtomicU64; 4],
    pending_wt_custom: [AtomicU64; 4],
    popout_knobs: Mutex<std::collections::BTreeMap<usize, (ModDestination, BoundingBox)>>,
    drop_rects: Mutex<Box<[(f32, f32, f32, f32, u8); NUM_MOD_DESTS]>>,
    #[cfg(feature = "ui-inspector")]
    inspector: Mutex<jishyn_ui::inspector::InspectorClient>,
    #[cfg(feature = "ui-inspector")]
    inspector_param_ids: std::collections::HashMap<nih_plug::prelude::ParamPtr, String>,
}

impl ModUiState {
    pub fn new(
        params: Arc<JishynPluginParams>,
        telemetry: Arc<ModUiTelemetry>,
        fx_swap_queue: Arc<FxEngineSwapQueue>,
    ) -> Self {
        #[cfg(feature = "ui-inspector")]
        let inspector_param_ids = super::inspector_bridge::build_param_id_map(&params);
        let param_index = crate::presets::build_param_index(&params);
        let initial_mask = Self::compute_enabled_mask(&params);
        let preset_dirty = super::preset_dirty::PresetDirtyTracker::new(params.clone());
        Self {
            params,
            telemetry,
            fx_swap_queue,
            conv_bank: Arc::new(jishyn_dsp::ConvolutionBank::new(
                NUM_FX_BUSES * NUM_FX_SLOTS,
            )),
            impulses_tree: Mutex::new(crate::presets::DirectoryTree::default()),
            expanded_ir_folder: Mutex::new(None),
            fx_drag: Arc::new(FxDragState::new()),
            param_index,
            dragging_source: AtomicU8::new(0),
            drag_cursor: Mutex::default(),
            drag_moved: AtomicBool::new(false),
            active_mod_source: AtomicU8::new(ModMatrixSource::ModSeq1 as u8),
            hover_dest: AtomicU16::new(UNSET_DEST),
            active_bottom_tab: AtomicU8::new(bottom_tab_tag(BottomTab::ModSeq)),
            active_modseq_subtab: AtomicU8::new(0),
            active_view_mode: AtomicU8::new(0),
            fx_eq_mask: std::array::from_fn(|_| AtomicU32::new(0)),
            mb_dist_tab: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU8::new(0))),
            inspected_dest: AtomicU16::new(UNSET_DEST),
            inspected_slot: AtomicU8::new(UNSET_U8),
            active_stamp: AtomicU8::new(2), // RampDown in MODSEQ_PALETTE_TILES
            active_modseq_rows: std::array::from_fn(|_| AtomicU8::new(0)),
            saved_modseq_step_sync: std::array::from_fn(|_| AtomicU8::new(0)),
            mseg_snap: AtomicBool::new(false),
            last_enabled_mask: AtomicU64::new(initial_mask),
            external_sync_rev: AtomicU64::new(0),
            last_external_sync_rev: AtomicU64::new(0),
            mod_curve_dirty_rev: AtomicU64::new(0),
            preset_dirty_rev: AtomicU64::new(0),
            last_mod_curve_dirty_rev: AtomicU64::new(0),
            last_preset_dirty_rev: AtomicU64::new(0),
            last_conv_ui_rev: AtomicU64::new(0),
            drag_scroll_tick: AtomicU64::new(0),
            external_dirs_dirty: AtomicBool::new(false),
            pending_preset_saved: Mutex::new(None),
            pending_mod_curve_load: Mutex::new(None),
            pending_mod_curve_saved: Mutex::new(None),
            pending_patch: Mutex::new(None),
            preset_load_gen: AtomicU64::new(0),
            preset_dirty,
            wt_load_gen: std::array::from_fn(|_| AtomicU64::new(0)),
            pending_wt_custom: std::array::from_fn(|_| AtomicU64::new(0)),
            popout_knobs: Mutex::default(),
            drop_rects: Mutex::new(Box::new([(0.0, 0.0, 0.0, 0.0, UNSET_U8); NUM_MOD_DESTS])),
            #[cfg(feature = "ui-inspector")]
            inspector: Mutex::new(jishyn_ui::inspector::InspectorClient::new(
                <crate::JishynPlugin as nih_plug::prelude::ClapPlugin>::CLAP_ID,
                Arc::new(AtomicU32::new(0)),
            )),
            #[cfg(feature = "ui-inspector")]
            inspector_param_ids,
        }
    }

    #[inline]
    pub fn param_index(&self) -> &[(String, nih_plug::params::internals::ParamPtr)] {
        &self.param_index
    }

    pub fn with_conv_bank(mut self, conv_bank: Arc<jishyn_dsp::ConvolutionBank>) -> Self {
        self.last_conv_ui_rev
            .store(conv_bank.ui_rev(), Ordering::Relaxed);
        self.conv_bank = conv_bank;
        self
    }

    pub fn poll_conv_ui_changed(&self) -> bool {
        let cur = self.conv_bank.ui_rev();
        let prev = self.last_conv_ui_rev.swap(cur, Ordering::AcqRel);
        cur != prev
    }

    pub fn set_impulses_tree(&self, tree: crate::presets::DirectoryTree) {
        if let Ok(mut g) = self.impulses_tree.lock() {
            *g = tree;
        }
    }

    pub fn impulses_tree_snapshot(&self) -> crate::presets::DirectoryTree {
        self.impulses_tree
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn expanded_ir_folder_snapshot(&self) -> Option<String> {
        self.expanded_ir_folder.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_expanded_ir_folder(&self, folder: Option<String>) {
        if let Ok(mut g) = self.expanded_ir_folder.lock() {
            *g = folder;
        }
    }

    #[cfg(feature = "ui-inspector")]
    pub fn with_parent_window_id(mut self, parent_window_id: Arc<AtomicU32>) -> Self {
        self.inspector = Mutex::new(jishyn_ui::inspector::InspectorClient::new(
            <crate::JishynPlugin as nih_plug::prelude::ClapPlugin>::CLAP_ID,
            parent_window_id,
        ));
        self
    }

    #[cfg(feature = "ui-inspector")]
    pub fn active_drop_rects(&self) -> Vec<(ModDestination, (f32, f32, f32, f32))> {
        if self.active_view_mode.load(Ordering::Relaxed) != 0 {
            return Vec::new();
        }
        let active_tab = self.active_bottom_tab.load(Ordering::Relaxed);
        let Ok(rects) = self.drop_rects.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(knobs) = self.popout_knobs.lock() {
            for &(dest, b) in knobs.values() {
                // Inspector ids identify destinations. Expose one representative per id.
                if !out.iter().any(|(d, _)| *d == dest) {
                    out.push((dest, (b.x, b.y, b.w, b.h)));
                }
            }
        }
        let modal = !out.is_empty() || rects.iter().any(|r| r.4 == POPOUT_MOD_TAG);
        for (idx, &(rx, ry, rw, rh, tag)) in rects.iter().enumerate() {
            if rw <= 1.0 || rh <= 1.0 {
                continue;
            }
            if !drop_target_visible(tag, active_tab, modal) {
                continue;
            }
            if let Some(dest) = ModDestination::from_index(idx) {
                out.push((dest, (rx, ry, rw, rh)));
            }
        }
        out
    }

    #[cfg(feature = "ui-inspector")]
    pub fn poll_inspector_tick(&self) -> u64 {
        self.inspector
            .lock()
            .map(|mut insp| insp.poll_requests())
            .unwrap_or(0)
    }

    #[cfg(feature = "ui-inspector")]
    pub fn service_inspector_requests(&self, cx: &mut Context) {
        let (requests, parent_window_id) = match self.inspector.lock() {
            Ok(mut insp) => (insp.take_pending_requests(), insp.parent_window_id()),
            Err(_) => return,
        };
        if requests.is_empty() {
            return;
        }
        let snapshot = super::inspector_bridge::dump_jishyn_tree(
            cx,
            self,
            parent_window_id,
            &self.inspector_param_ids,
        );
        if let Ok(mut insp) = self.inspector.lock() {
            for req_id in requests {
                insp.send_snapshot(req_id, snapshot.clone());
            }
        }
    }

    pub fn queue_pending_mod_curve_load(&self, pending: PendingModCurveLoad) {
        if let Ok(mut load) = self.pending_mod_curve_load.lock() {
            *load = Some(pending);
            self.external_sync_rev.fetch_add(1, Ordering::Release);
        }
    }

    pub fn take_pending_mod_curve_load(&self) -> Option<PendingModCurveLoad> {
        self.pending_mod_curve_load.lock().ok()?.take()
    }

    pub fn notify_mod_curve_saved(&self, seq_idx: usize, kind: ModCurvePresetKind, name: String) {
        if let Ok(mut saved) = self.pending_mod_curve_saved.lock() {
            *saved = Some((seq_idx, kind, name));
        }
        self.notify_external_sync(None);
    }

    pub fn take_pending_mod_curve_saved(&self) -> Option<(usize, ModCurvePresetKind, String)> {
        self.pending_mod_curve_saved.lock().ok()?.take()
    }

    pub fn notify_external_sync(&self, preset_saved: Option<(String, Option<std::path::PathBuf>)>) {
        if let Some(saved) = preset_saved {
            if let Ok(mut guard) = self.pending_preset_saved.lock() {
                *guard = Some(saved);
            }
        }
        self.external_dirs_dirty.store(true, Ordering::Release);
        self.external_sync_rev.fetch_add(1, Ordering::Release);
    }

    pub fn poll_external_sync_changed(&self) -> bool {
        let cur = self.external_sync_rev.load(Ordering::Acquire);
        let prev = self.last_external_sync_rev.swap(cur, Ordering::Relaxed);
        cur != prev
    }

    pub fn take_external_dirs_dirty(&self) -> bool {
        self.external_dirs_dirty.swap(false, Ordering::AcqRel)
    }

    pub fn take_pending_preset_saved(&self) -> Option<(String, Option<std::path::PathBuf>)> {
        self.pending_preset_saved
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    pub fn next_preset_load_gen(&self) -> u64 {
        self.preset_load_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn current_preset_load_gen(&self) -> u64 {
        self.preset_load_gen.load(Ordering::Acquire)
    }

    pub fn cancel_preset_load(&self) {
        self.preset_load_gen.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut guard) = self.pending_patch.lock() {
            *guard = None;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn queue_pending_patch(&self, patch: crate::presets::JishynPatch, name: String) {
        self.queue_pending_patch_with_path(patch, name, None);
    }

    pub fn queue_pending_patch_with_path(
        &self,
        patch: crate::presets::JishynPatch,
        name: String,
        path: Option<std::path::PathBuf>,
    ) {
        if let Ok(mut guard) = self.pending_patch.lock() {
            *guard = Some(PendingPatchLoad {
                load_gen: None,
                patch,
                name,
                path,
                preloaded_wts: None,
            });
        }
        self.external_sync_rev.fetch_add(1, Ordering::Release);
    }

    pub fn queue_ready_patch(
        &self,
        load_gen: u64,
        patch: crate::presets::JishynPatch,
        name: String,
        path: Option<std::path::PathBuf>,
        preloaded_wts: [Option<(std::path::PathBuf, Arc<jishyn_dsp::Wavetable>)>; 4],
    ) {
        if self.current_preset_load_gen() != load_gen {
            return;
        }
        if let Ok(mut guard) = self.pending_patch.lock() {
            *guard = Some(PendingPatchLoad {
                load_gen: Some(load_gen),
                patch,
                name,
                path,
                preloaded_wts: Some(preloaded_wts),
            });
        }
        self.external_sync_rev.fetch_add(1, Ordering::Release);
    }

    pub fn take_pending_patch(&self) -> Option<PendingPatchLoad> {
        self.pending_patch.lock().ok().and_then(|mut g| g.take())
    }

    pub fn capture_preset_baseline(&self) {
        self.preset_dirty.capture_baseline();
    }

    pub fn clear_preset_baseline(&self) {
        self.preset_dirty.clear_baseline();
    }

    pub fn sync_preset_on_editor_open(&self) -> (String, bool) {
        self.preset_dirty.sync_on_editor_open()
    }

    pub fn capture_mod_curve_baseline(&self, slot: usize, kind: ModCurvePresetKind, name: &str) {
        self.params.capture_mod_curve_baseline(slot, kind, name);
    }

    pub fn clear_mod_curve_baseline(&self, slot: usize, kind: ModCurvePresetKind) {
        self.capture_mod_curve_baseline(slot, kind, "INIT");
    }

    pub fn clear_all_mod_curve_baselines(&self) {
        self.params.clear_all_mod_curve_baselines();
    }

    pub fn sync_mod_curves_on_editor_open(&self) {
        self.params.sync_mod_curves_on_editor_open();
    }

    pub fn poll_preset_dirty_frame(&self) -> bool {
        if self.preset_dirty.poll_frame() {
            self.preset_dirty_rev.fetch_add(1, Ordering::Release);
            true
        } else {
            false
        }
    }

    pub fn poll_preset_dirty_changed(&self) -> bool {
        let cur = self.preset_dirty_rev.load(Ordering::Acquire);
        let prev = self.last_preset_dirty_rev.swap(cur, Ordering::Relaxed);
        cur != prev
    }

    pub fn next_wt_load_gen(&self, osc_idx: usize) -> u64 {
        if osc_idx < 4 {
            self.wt_load_gen[osc_idx].fetch_add(1, Ordering::AcqRel) + 1
        } else {
            0
        }
    }

    pub fn current_wt_load_gen(&self, osc_idx: usize) -> u64 {
        if osc_idx < 4 {
            self.wt_load_gen[osc_idx].load(Ordering::Acquire)
        } else {
            0
        }
    }

    pub fn cancel_wt_load(&self, osc_idx: usize) {
        if osc_idx < 4 {
            self.wt_load_gen[osc_idx].fetch_add(1, Ordering::AcqRel);
            self.pending_wt_custom[osc_idx].store(0, Ordering::Release);
        }
    }

    pub fn cancel_all_wt_loads(&self) {
        for osc_idx in 0..4 {
            self.cancel_wt_load(osc_idx);
        }
    }

    pub fn queue_pending_wt_custom(&self, osc_idx: usize, load_gen: u64) {
        if osc_idx < 4 && load_gen > 0 {
            self.pending_wt_custom[osc_idx].fetch_max(load_gen, Ordering::AcqRel);
            self.external_sync_rev.fetch_add(1, Ordering::Release);
        }
    }

    pub fn take_pending_wt_custom(&self, osc_idx: usize) -> Option<u64> {
        if osc_idx >= 4 {
            return None;
        }
        let load_gen = self.pending_wt_custom[osc_idx].swap(0, Ordering::AcqRel);
        if load_gen > 0 { Some(load_gen) } else { None }
    }

    #[inline]
    pub fn active_tile_idx(&self) -> usize {
        (self.active_stamp.load(Ordering::Relaxed) as usize).min(MODSEQ_PALETTE_TILES.len() - 1)
    }

    #[inline]
    pub fn active_tile(&self) -> ModSeqPaletteTile {
        MODSEQ_PALETTE_TILES[self.active_tile_idx()]
    }

    #[inline]
    pub fn active_modseq_row(&self, seq_idx: usize) -> usize {
        let idx = seq_idx.min(NUM_MODSEQS - 1);
        (self.active_modseq_rows[idx].load(Ordering::Relaxed) as usize).min(1)
    }

    pub fn set_active_modseq_row(&self, seq_idx: usize, row: usize) {
        let idx = seq_idx.min(NUM_MODSEQS - 1);
        self.active_modseq_rows[idx].store(row.min(1) as u8, Ordering::Relaxed);
    }

    #[inline]
    fn fnv1a_mix(hash: &mut u64, value: u64) {
        *hash ^= value;
        *hash = hash.wrapping_mul(0x100_0000_01b3);
    }

    /// Hashes structural module states (enables, unison>1, inserts, sub bus, both FX buses'
    /// slot type/stack/filter mode/slope/diopser stages) so host automation or swaps refresh the UI.
    pub fn compute_enabled_mask(params: &JishynPluginParams) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for osc in &params.oscs {
            Self::fnv1a_mix(&mut h, osc.enabled.value() as u64);
            Self::fnv1a_mix(&mut h, osc.unison.value() as u64);
            Self::fnv1a_mix(&mut h, osc.pitch_mode.value() as u64);
        }
        Self::fnv1a_mix(&mut h, params.noise.enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.filters[0].enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.filters[1].enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.routing.inserts[0].enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.routing.inserts[1].enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.routing.inserts[0].mode.value() as u64);
        Self::fnv1a_mix(&mut h, params.routing.inserts[1].mode.value() as u64);
        Self::fnv1a_mix(&mut h, params.sub_bus.enabled.value() as u64);
        Self::fnv1a_mix(&mut h, params.fx_bus_topology.value() as u64);
        let order = params.fx_rack_order.snapshot();
        let collapsed = params.fx_collapsed_mask.snapshot();
        Self::fnv1a_mix(&mut h, order.explicit as u64);
        for (bus, mask) in collapsed.into_iter().enumerate() {
            Self::fnv1a_mix(&mut h, u64::from(mask));
            Self::fnv1a_mix(&mut h, params.fx_bus_enabled_param(bus).value() as u64);
            Self::fnv1a_mix(&mut h, params.fx_bus_muted_param(bus).value() as u64);
            let active_slots = order.active_slots(bus);
            Self::fnv1a_mix(&mut h, active_slots.len() as u64);
            for &s in active_slots {
                Self::fnv1a_mix(&mut h, s as u64);
            }
            for (slot, fx) in params.fx_bus_slots(bus).iter().enumerate() {
                let ty = FxType::from(fx.fx_type.value());
                if ty == FxType::Off {
                    Self::fnv1a_mix(&mut h, 0);
                    continue;
                }
                if ty == FxType::MultibandComp {
                    Self::fnv1a_mix(&mut h, fx.mbc_n.value() as u64);
                }
                if ty == FxType::Comp {
                    Self::fnv1a_mix(&mut h, fx.comp_mode.value() as u64);
                    Self::fnv1a_mix(&mut h, fx.comp_polarity.value() as u64);
                }
                if ty == FxType::ParametricEq {
                    let eq = params.fx_eq_bank.load();
                    let used = eq
                        .slot(bus, slot)
                        .bands
                        .iter()
                        .enumerate()
                        .fold(0, |bits, (i, b)| bits | ((b.used as u64) << i));
                    Self::fnv1a_mix(&mut h, used);
                }
                let packed = (fx.enabled.value() as u64)
                    | ((fx.fx_type.value() as u64) << 1)
                    | ((fx.stack.value().clamp(1, 4) as u64) << 6)
                    | ((fx.filter_mode.value() as u64) << 9)
                    | ((fx.filter_slope.value() as u64) << 14)
                    | ((fx.diopser_stages.value() as u64) << 16)
                    | ((fx.tube_res_filter_enabled.value() as u64) << 19)
                    | ((fx.utility_inv_l.value() as u64) << 20)
                    | ((fx.utility_inv_r.value() as u64) << 21)
                    | ((fx.limiter_true_peak.value() as u64) << 22)
                    | ((fx.distortion_mode.value() as u64) << 23)
                    | ((fx.clipper_pcm.value() as u64) << 27)
                    | ((fx.limiter_dc_block.value() as u64) << 28)
                    | ((fx.clipper_dc_block.value() as u64) << 29)
                    | ((fx.phaser_poles.value() as u64) << 30)
                    | ((fx.freq_shift_keytrack.value() as u64) << 33)
                    | ((fx.freq_shift_low.value() as u64) << 34)
                    | ((fx.freq_shift_mid.value() as u64) << 35)
                    | ((fx.freq_shift_high.value() as u64) << 36)
                    | ((fx.talk_wah_bright.value() as u64) << 37)
                    | ((fx.phaser_invert.value() as u64) << 38);
                Self::fnv1a_mix(&mut h, packed);
                if ty == FxType::MultibandDist {
                    for mb in &fx.mb_bands {
                        let mb_packed = (mb.enabled.value() as u64)
                            | ((mb.solo.value() as u64) << 1)
                            | ((mb.mode.value() as u64) << 2);
                        Self::fnv1a_mix(&mut h, mb_packed);
                    }
                }
            }
        }
        h
    }

    pub fn poll_enabled_mask_changed(&self) -> bool {
        let next = Self::compute_enabled_mask(&self.params);
        let prev = self.last_enabled_mask.swap(next, Ordering::Relaxed);
        prev != next
    }

    #[inline]
    pub fn bump_drag_scroll_tick(&self) {
        self.drag_scroll_tick.fetch_add(1, Ordering::Relaxed);
    }

    /// Snapshot observed every frame by Vizia's `binding_system` to drive per-window UI-thread
    /// event dispatch without `cx.add_timer` (which `vizia_baseview` never ticks) and without the
    /// process-global `BaseviewProxy` queue.
    pub fn frame_sync_token(&self) -> FrameSyncToken {
        if self.params.poll_mod_curve_dirty_frame() {
            self.mod_curve_dirty_rev.fetch_add(1, Ordering::Release);
        }
        let _ = self.poll_preset_dirty_frame();
        FrameSyncToken {
            external_sync_rev: self.external_sync_rev.load(Ordering::Acquire),
            mod_curve_dirty_rev: self.mod_curve_dirty_rev.load(Ordering::Acquire),
            preset_dirty_rev: self.preset_dirty_rev.load(Ordering::Acquire),
            enabled_mask: Self::compute_enabled_mask(&self.params),
            drag_scroll_tick: self.drag_scroll_tick.load(Ordering::Relaxed),
            conv_ui_rev: self.conv_bank.ui_rev(),
            #[cfg(feature = "ui-inspector")]
            inspector_req_tick: self.poll_inspector_tick(),
        }
    }

    #[inline]
    pub fn mseg_snap(&self) -> bool {
        self.mseg_snap.load(Ordering::Relaxed)
    }

    pub fn toggle_mseg_snap(&self) -> bool {
        let next = !self.mseg_snap.load(Ordering::Relaxed);
        self.mseg_snap.store(next, Ordering::Relaxed);
        next
    }

    pub fn stash_modseq_step_sync(&self, seq_idx: usize, sync: crate::ModSeqSyncParam) {
        if let Some(slot) = self.saved_modseq_step_sync.get(seq_idx) {
            let tag = match sync {
                crate::ModSeqSyncParam::StepRatio => 1,
                crate::ModSeqSyncParam::StepMs => 2,
                _ => 0,
            };
            slot.store(tag, Ordering::Relaxed);
        }
    }

    pub fn take_saved_modseq_step_sync(&self, seq_idx: usize) -> Option<crate::ModSeqSyncParam> {
        let tag = self
            .saved_modseq_step_sync
            .get(seq_idx)?
            .swap(0, Ordering::Relaxed);
        match tag {
            1 => Some(crate::ModSeqSyncParam::StepRatio),
            2 => Some(crate::ModSeqSyncParam::StepMs),
            _ => None,
        }
    }

    pub fn clear_saved_modseq_step_sync(&self) {
        for slot in &self.saved_modseq_step_sync {
            slot.store(0, Ordering::Relaxed);
        }
    }

    pub fn set_active_tile_idx(&self, idx: usize) {
        self.active_stamp.store(
            idx.min(MODSEQ_PALETTE_TILES.len() - 1) as u8,
            Ordering::Relaxed,
        );
    }

    pub fn set_active_tab(&self, tab: BottomTab) {
        self.active_bottom_tab
            .store(bottom_tab_tag(tab), Ordering::Relaxed);
    }

    pub fn set_modseq_subtab(&self, sub: ModSeqSubTab) {
        let (code, src) = match sub {
            ModSeqSubTab::MSeq(i) => {
                let idx = i.min(7);
                (idx as u8, ModMatrixSource::MODSEQS[idx])
            }
            ModSeqSubTab::Env(i) => {
                let idx = i.min(7);
                (8 + idx as u8, ModMatrixSource::ENVS[idx])
            }
        };
        self.active_modseq_subtab.store(code, Ordering::Relaxed);
        self.set_active_mod_source(src);
    }

    #[inline]
    pub fn active_mod_source(&self) -> ModMatrixSource {
        ModMatrixSource::from_u8(self.active_mod_source.load(Ordering::Relaxed))
    }

    pub fn set_active_mod_source(&self, src: ModMatrixSource) {
        if src != ModMatrixSource::None {
            self.active_mod_source.store(src as u8, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn is_modseq_bottom_tab_active(&self) -> bool {
        self.active_bottom_tab.load(Ordering::Relaxed) == bottom_tab_tag(BottomTab::ModSeq)
    }

    #[inline]
    pub fn is_source_tab_active(&self, src: ModMatrixSource) -> bool {
        if !self.is_modseq_bottom_tab_active() {
            return false;
        }
        let code = self.active_modseq_subtab.load(Ordering::Relaxed);
        match src {
            ModMatrixSource::ModSeq1 => code == 0,
            ModMatrixSource::ModSeq2 => code == 1,
            ModMatrixSource::ModSeq3 => code == 2,
            ModMatrixSource::ModSeq4 => code == 3,
            ModMatrixSource::ModSeq5 => code == 4,
            ModMatrixSource::ModSeq6 => code == 5,
            ModMatrixSource::ModSeq7 => code == 6,
            ModMatrixSource::ModSeq8 => code == 7,
            ModMatrixSource::Env1 => code == 8,
            ModMatrixSource::Env2 => code == 9,
            ModMatrixSource::Env3 => code == 10,
            ModMatrixSource::Env4 => code == 11,
            ModMatrixSource::Env5 => code == 12,
            ModMatrixSource::Env6 => code == 13,
            ModMatrixSource::Env7 => code == 14,
            ModMatrixSource::Env8 => code == 15,
            _ => false,
        }
    }

    #[inline]
    pub fn dragging_source(&self) -> ModMatrixSource {
        ModMatrixSource::from_u8(self.dragging_source.load(Ordering::Relaxed))
    }

    pub fn start_drag(&self, src: ModMatrixSource) {
        self.dragging_source.store(src as u8, Ordering::Relaxed);
        self.set_active_mod_source(src);
        self.hover_dest.store(UNSET_DEST, Ordering::Relaxed);
    }

    pub fn clear_drag(&self) {
        self.drag_moved.store(false, Ordering::Relaxed);
        self.dragging_source.store(0, Ordering::Relaxed);
        self.hover_dest.store(UNSET_DEST, Ordering::Relaxed);
    }

    #[inline]
    pub fn is_drop_target(&self, dest: ModDestination) -> bool {
        self.dragging_source() != ModMatrixSource::None
            && self.hover_dest.load(Ordering::Relaxed) == (dest.index() as u16)
    }

    pub fn register_drop_rect(&self, dest: ModDestination, tab_tag: u8, bounds: BoundingBox) {
        if let Ok(mut rects) = self.drop_rects.lock() {
            rects[dest.index()] = (bounds.x, bounds.y, bounds.w, bounds.h, tab_tag);
        }
    }

    pub fn unregister_drop_rect(&self, dest: ModDestination) {
        if let Ok(mut rects) = self.drop_rects.lock() {
            rects[dest.index()] = (0.0, 0.0, 0.0, 0.0, UNSET_U8);
        }
    }

    pub fn set_view_mode(&self, mode: u8) {
        self.active_view_mode.store(mode, Ordering::Relaxed);
    }

    #[inline]
    pub fn fx_eq_subtab(&self, bus: usize, slot: usize) -> bool {
        let b = bus.min(NUM_FX_BUSES - 1);
        let s = slot.min(NUM_FX_SLOTS - 1) as u32;
        ((self.fx_eq_mask[b].load(Ordering::Relaxed) >> s) & 1) != 0
    }

    pub fn set_fx_eq_subtab(&self, bus: usize, slot: usize, is_eq: bool) {
        let b = bus.min(NUM_FX_BUSES - 1);
        let bit = 1_u32 << (slot.min(NUM_FX_SLOTS - 1) as u32);
        if is_eq {
            self.fx_eq_mask[b].fetch_or(bit, Ordering::Relaxed);
        } else {
            self.fx_eq_mask[b].fetch_and(!bit, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn fx_collapsed(&self, bus: usize, slot: usize) -> bool {
        let b = bus.min(NUM_FX_BUSES - 1);
        let s = slot.min(NUM_FX_SLOTS - 1) as u32;
        ((self.params.fx_collapsed_mask.snapshot()[b] >> s) & 1) != 0
    }

    pub fn set_fx_collapsed(&self, bus: usize, slot: usize, collapsed: bool) {
        let b = bus.min(NUM_FX_BUSES - 1);
        let bit = 1_u32 << (slot.min(NUM_FX_SLOTS - 1) as u32);
        let mut masks = self.params.fx_collapsed_mask.snapshot();
        if collapsed {
            masks[b] |= bit;
        } else {
            masks[b] &= !bit;
        }
        self.params.fx_collapsed_mask.store_value(masks);
    }

    pub fn toggle_fx_collapsed(&self, bus: usize, slot: usize) -> bool {
        let collapsed = !self.fx_collapsed(bus, slot);
        self.set_fx_collapsed(bus, slot, collapsed);
        collapsed
    }

    pub fn set_lane_collapsed(&self, bus: usize, collapsed: bool) {
        let b = bus.min(NUM_FX_BUSES - 1);
        let mask = if collapsed {
            (1u32 << (NUM_FX_SLOTS as u32)) - 1
        } else {
            0
        };
        let mut masks = self.params.fx_collapsed_mask.snapshot();
        masks[b] = mask;
        self.params.fx_collapsed_mask.store_value(masks);
    }

    #[inline]
    pub fn fx_mb_tab(&self, bus: usize, slot: usize) -> u8 {
        self.mb_dist_tab[bus.min(NUM_FX_BUSES - 1)][slot.min(NUM_FX_SLOTS - 1)]
            .load(Ordering::Relaxed)
            .min(5)
    }

    pub fn set_fx_mb_tab(&self, bus: usize, slot: usize, tab: u8) {
        self.mb_dist_tab[bus.min(NUM_FX_BUSES - 1)][slot.min(NUM_FX_SLOTS - 1)]
            .store(tab.min(5), Ordering::Relaxed);
    }

    pub fn copy_fx_ui_state(
        &self,
        from_bus: usize,
        from_slot: usize,
        to_bus: usize,
        to_slot: usize,
    ) {
        self.set_fx_eq_subtab(to_bus, to_slot, self.fx_eq_subtab(from_bus, from_slot));
        self.set_fx_collapsed(to_bus, to_slot, self.fx_collapsed(from_bus, from_slot));
        self.set_fx_mb_tab(to_bus, to_slot, self.fx_mb_tab(from_bus, from_slot));
    }

    fn hit_test_cursor(&self, x: f32, y: f32) -> Option<usize> {
        if self.active_view_mode.load(Ordering::Relaxed) != 0 {
            return None;
        }
        let active_tab = self.active_bottom_tab.load(Ordering::Relaxed);
        let rects = self.drop_rects.lock().ok()?;
        let knobs = self.popout_knobs.lock().ok()?;
        for (dest, b) in knobs.values() {
            if x >= b.x && x <= b.right() && y >= b.y && y <= b.bottom() {
                return Some(dest.index());
            }
        }
        let modal = !knobs.is_empty() || rects.iter().any(|r| r.4 == POPOUT_MOD_TAG);
        for (idx, &(rx, ry, rw, rh, tag)) in rects.iter().enumerate() {
            if rw <= 1.0 || rh <= 1.0 {
                continue;
            }
            if !drop_target_visible(tag, active_tab, modal) {
                continue;
            }
            if x >= rx && x <= rx + rw && y >= ry && y <= ry + rh {
                return Some(idx);
            }
        }
        None
    }

    // Vizia mouse events and canvas bounds both use physical pixels.
    pub fn update_drag_cursor(&self, x: f32, y: f32, moved: bool) {
        if let Ok(mut cursor) = self.drag_cursor.lock() {
            *cursor = (x, y);
        }
        self.drag_moved.store(moved, Ordering::Relaxed);
        let target = if moved {
            self.hit_test_cursor(x, y)
        } else {
            None
        };
        self.hover_dest.store(
            target.map_or(UNSET_DEST, |idx| idx as u16),
            Ordering::Relaxed,
        );
    }

    pub fn drag_cursor(&self) -> Option<(f32, f32)> {
        if !self.drag_moved.load(Ordering::Relaxed) {
            return None;
        }
        self.drag_cursor.lock().ok().map(|pos| *pos)
    }

    pub fn has_drop_target(&self) -> bool {
        self.hover_dest.load(Ordering::Relaxed) != UNSET_DEST
    }

    /// Completes a drag-drop onto any hovered destination; returns `true` if matrix state changed.
    pub fn finish_drop_at_cursor(&self, x: f32, y: f32) -> bool {
        let src = self.dragging_source();
        let target_idx = self.hit_test_cursor(x, y);
        self.clear_drag();
        if let (Some(dest), false) = (
            target_idx.and_then(ModDestination::from_index),
            src == ModMatrixSource::None,
        ) {
            return self.assign_drop(src, dest).is_some();
        }
        false
    }

    pub fn assign_drop(&self, src: ModMatrixSource, dest: ModDestination) -> Option<usize> {
        let mut mat = self.params.mod_matrix.snapshot();
        let slot_idx = mat.assign_or_update(src, dest, 0.25)?;
        self.params.mod_matrix.store_value(mat);
        self.set_active_mod_source(src);
        self.inspected_dest
            .store(dest.index() as u16, Ordering::Relaxed);
        self.inspected_slot.store(slot_idx as u8, Ordering::Relaxed);
        Some(slot_idx)
    }

    /// Collects up to 4 active modulation slots targeting `dest` for ring/bar rendering.
    pub fn slots_for_dest(&self, dest: ModDestination) -> ([ModSlot; 4], [usize; 4], usize) {
        let mat = self.params.mod_matrix.0.load();
        let mut out_slots = [ModSlot::default(); 4];
        let mut out_indices = [0usize; 4];
        let mut count = 0usize;
        for (idx, slot) in mat.slots.iter().enumerate() {
            if slot.enabled && slot.source != ModMatrixSource::None && slot.destination == dest {
                if count < 4 {
                    out_slots[count] = *slot;
                    out_indices[count] = idx;
                    count += 1;
                } else {
                    break;
                }
            }
        }
        (out_slots, out_indices, count)
    }

    #[inline]
    pub fn has_slots_for_dest(&self, dest: ModDestination) -> bool {
        let mat = self.params.mod_matrix.0.load();
        mat.slots
            .iter()
            .any(|s| s.enabled && s.source != ModMatrixSource::None && s.destination == dest)
    }

    /// Returns the active modulation slot targeting `dest` for the currently focused source pill.
    pub fn active_slot_for_dest(&self, dest: ModDestination) -> Option<(usize, ModSlot)> {
        let active_src = self.active_mod_source();
        if active_src == ModMatrixSource::None {
            return None;
        }
        let mat = self.params.mod_matrix.0.load();
        mat.slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.enabled && s.source == active_src && s.destination == dest)
            .map(|(idx, s)| (idx, *s))
    }

    pub fn primary_slot_for_dest(&self, dest: ModDestination) -> Option<(usize, ModSlot)> {
        self.active_slot_for_dest(dest)
    }

    pub fn focus_slot(&self, dest: ModDestination, slot_idx: usize) {
        self.inspected_dest
            .store(dest.index() as u16, Ordering::Relaxed);
        self.inspected_slot.store(slot_idx as u8, Ordering::Relaxed);
    }

    pub fn adjust_slot_depth(&self, slot_idx: usize, new_depth: f32) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].depth = new_depth.clamp(-1.0, 1.0);
            self.params.mod_matrix.store_value(mat);
            self.focus_slot(mat.slots[slot_idx].destination, slot_idx);
        }
    }

    pub fn remove_primary_slot_for_dest(&self, dest: ModDestination) -> bool {
        let Some((idx, _)) = self.primary_slot_for_dest(dest) else {
            return false;
        };
        let mut mat = self.params.mod_matrix.snapshot();
        mat.clear_slot(idx);
        self.params.mod_matrix.store_value(mat);

        if let Some((next_idx, _)) =
            mat.slots.iter().enumerate().find(|(_, s)| {
                s.enabled && s.source != ModMatrixSource::None && s.destination == dest
            })
        {
            self.focus_slot(dest, next_idx);
        } else {
            self.inspected_slot.store(UNSET_U8, Ordering::Relaxed);
            self.inspected_dest.store(UNSET_DEST, Ordering::Relaxed);
        }
        true
    }

    pub fn remove_all_slots_for_dest(&self, dest: ModDestination) -> bool {
        let mut mat = self.params.mod_matrix.snapshot();
        let mut cleared = false;
        for idx in 0..NUM_MOD_SLOTS {
            let s = mat.slots[idx];
            if s.enabled && s.source != ModMatrixSource::None && s.destination == dest {
                mat.clear_slot(idx);
                cleared = true;
            }
        }
        if cleared {
            self.params.mod_matrix.store_value(mat);
            if self.inspected_dest.load(Ordering::Relaxed) as usize == dest.index() {
                self.inspected_slot.store(UNSET_U8, Ordering::Relaxed);
                self.inspected_dest.store(UNSET_DEST, Ordering::Relaxed);
            }
        }
        cleared
    }

    pub fn active_slot_count(&self) -> usize {
        let mat = self.params.mod_matrix.load();
        mat.slots
            .iter()
            .filter(|s| s.enabled && s.source != ModMatrixSource::None)
            .count()
    }

    pub fn active_entries(&self) -> Vec<(usize, ModSlot)> {
        let mat = self.params.mod_matrix.load();
        mat.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.enabled && s.source != ModMatrixSource::None)
            .map(|(idx, s)| (idx, *s))
            .collect()
    }

    pub fn toggle_slot_bipolar_at(&self, slot_idx: usize) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].bipolar = !mat.slots[slot_idx].bipolar;
            self.params.mod_matrix.store_value(mat);
            self.focus_slot(mat.slots[slot_idx].destination, slot_idx);
        }
    }

    pub fn remove_slot_at(&self, slot_idx: usize) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        let old_dest = mat.slots[slot_idx].destination;
        mat.clear_slot(slot_idx);
        self.params.mod_matrix.store_value(mat);
        if self.inspected_slot.load(Ordering::Relaxed) as usize == slot_idx {
            if let Some((next_idx, _)) = mat.slots.iter().enumerate().find(|(_, s)| {
                s.enabled && s.source != ModMatrixSource::None && s.destination == old_dest
            }) {
                self.focus_slot(old_dest, next_idx);
            } else {
                self.inspected_slot.store(UNSET_U8, Ordering::Relaxed);
                self.inspected_dest.store(UNSET_DEST, Ordering::Relaxed);
            }
        }
    }

    pub fn toggle_slot_bypass_at(&self, slot_idx: usize) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].bypassed = !mat.slots[slot_idx].bypassed;
            mat.rebuild_index();
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn all_slots_for_dest(&self, dest: ModDestination) -> Vec<(usize, ModSlot)> {
        let mat = self.params.mod_matrix.load();
        mat.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.enabled && s.source != ModMatrixSource::None && s.destination == dest
            })
            .map(|(i, s)| (i, *s))
            .collect()
    }

    pub fn add_matrix_slot(&self) -> Option<usize> {
        let mut mat = self.params.mod_matrix.snapshot();
        let idx = mat
            .slots
            .iter()
            .position(|slot| !slot.enabled || slot.source == ModMatrixSource::None)?;
        let source = match self.active_mod_source() {
            ModMatrixSource::None => ModMatrixSource::ModSeq1,
            src => src,
        };
        mat.slots[idx] = ModSlot {
            source,
            destination: ModDestination::GlobalCoarse,
            bipolar: source.is_audio_rate(),
            depth: 0.25,
            enabled: true,
            ..ModSlot::default()
        };
        mat.rebuild_index();
        self.params.mod_matrix.store_value(mat);
        Some(idx)
    }

    pub fn clear_all_slots(&self) {
        let mut mat = self.params.mod_matrix.snapshot();
        for idx in 0..NUM_MOD_SLOTS {
            mat.clear_slot(idx);
        }
        self.params.mod_matrix.store_value(mat);
        self.inspected_slot.store(UNSET_U8, Ordering::Relaxed);
        self.inspected_dest.store(UNSET_DEST, Ordering::Relaxed);
    }

    pub fn source_display_name(&self, src: ModMatrixSource) -> String {
        let macro_idx = match src {
            ModMatrixSource::Macro1 => Some(0),
            ModMatrixSource::Macro2 => Some(1),
            ModMatrixSource::Macro3 => Some(2),
            ModMatrixSource::Macro4 => Some(3),
            ModMatrixSource::Macro5 => Some(4),
            ModMatrixSource::Macro6 => Some(5),
            ModMatrixSource::Macro7 => Some(6),
            ModMatrixSource::Macro8 => Some(7),
            _ => None,
        };
        if let Some(i) = macro_idx {
            if let Ok(guard) = self.params.macro_names.lock() {
                let trimmed = guard[i].trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        src.full_label().to_string()
    }

    pub fn aux_short_label(&self, src: ModMatrixSource) -> String {
        if src == ModMatrixSource::None {
            return "NONE".to_string();
        }
        let macro_idx = match src {
            ModMatrixSource::Macro1 => Some(0),
            ModMatrixSource::Macro2 => Some(1),
            ModMatrixSource::Macro3 => Some(2),
            ModMatrixSource::Macro4 => Some(3),
            ModMatrixSource::Macro5 => Some(4),
            ModMatrixSource::Macro6 => Some(5),
            ModMatrixSource::Macro7 => Some(6),
            ModMatrixSource::Macro8 => Some(7),
            _ => None,
        };
        if let Some(i) = macro_idx {
            if let Ok(guard) = self.params.macro_names.lock() {
                let trimmed = guard[i].trim();
                if !trimmed.is_empty() {
                    return trimmed.chars().take(7).collect();
                }
            }
        }
        src.short_label().to_string()
    }

    pub fn set_slot_depth_at(&self, slot_idx: usize, depth: f32) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].depth = depth.clamp(-1.0, 1.0);
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn set_slot_curve_at(&self, slot_idx: usize, curve: f32) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].curve = curve;
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn set_slot_source_at(&self, slot_idx: usize, source: ModMatrixSource) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            if source.is_audio_rate() && !mat.slots[slot_idx].source.is_audio_rate() {
                mat.slots[slot_idx].bipolar = true;
            }
            mat.slots[slot_idx].source = source;
            mat.rebuild_index();
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn set_slot_destination_at(&self, slot_idx: usize, destination: ModDestination) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].destination = destination;
            mat.rebuild_index();
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn set_slot_aux_at(&self, slot_idx: usize, aux: ModMatrixSource) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        if mat.slots[slot_idx].enabled {
            mat.slots[slot_idx].aux_source = aux;
            mat.rebuild_index();
            self.params.mod_matrix.store_value(mat);
        }
    }

    pub fn move_active_slot(&self, slot_idx: usize, dir: isize) {
        if slot_idx >= NUM_MOD_SLOTS {
            return;
        }
        let mut mat = self.params.mod_matrix.snapshot();
        let active: Vec<usize> = mat
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.enabled && s.source != ModMatrixSource::None).then_some(i))
            .collect();
        let Some(pos) = active.iter().position(|&i| i == slot_idx) else {
            return;
        };
        let target_pos = pos as isize + dir;
        if target_pos < 0 || target_pos >= active.len() as isize {
            return;
        }
        let other_idx = active[target_pos as usize];
        mat.swap_slots(slot_idx, other_idx);
        self.params.mod_matrix.store_value(mat);
    }
}

impl ModUiHost for ModUiState {
    #[inline]
    fn dragging_source(&self) -> ModMatrixSource {
        ModUiState::dragging_source(self)
    }

    #[inline]
    fn active_mod_source(&self) -> ModMatrixSource {
        ModUiState::active_mod_source(self)
    }

    #[inline]
    fn is_drop_target(&self, dest: ModDestination) -> bool {
        ModUiState::is_drop_target(self, dest)
    }

    fn register_popout_knob(&self, id: usize, dest: ModDestination, bounds: BoundingBox) {
        if let Ok(mut knobs) = self.popout_knobs.lock() {
            knobs.insert(id, (dest, bounds));
        }
    }

    fn unregister_popout_knob(&self, id: usize) {
        if let Ok(mut knobs) = self.popout_knobs.lock() {
            knobs.remove(&id);
        }
    }

    fn register_drop_rect(&self, dest: ModDestination, tab_tag: u8, bounds: BoundingBox) {
        ModUiState::register_drop_rect(self, dest, tab_tag, bounds);
    }

    fn unregister_drop_rect(&self, dest: ModDestination) {
        ModUiState::unregister_drop_rect(self, dest);
    }

    fn slots_for_dest(&self, dest: ModDestination) -> ([ModSlot; 4], [usize; 4], usize) {
        ModUiState::slots_for_dest(self, dest)
    }

    #[inline]
    fn has_slots_for_dest(&self, dest: ModDestination) -> bool {
        ModUiState::has_slots_for_dest(self, dest)
    }

    fn active_slot_for_dest(&self, dest: ModDestination) -> Option<(usize, ModSlot)> {
        ModUiState::active_slot_for_dest(self, dest)
    }

    fn primary_slot_for_dest(&self, dest: ModDestination) -> Option<(usize, ModSlot)> {
        ModUiState::primary_slot_for_dest(self, dest)
    }

    fn focus_slot(&self, dest: ModDestination, slot_idx: usize) {
        ModUiState::focus_slot(self, dest, slot_idx);
    }

    fn adjust_slot_depth(&self, slot_idx: usize, new_depth: f32) {
        ModUiState::adjust_slot_depth(self, slot_idx, new_depth);
    }

    fn remove_primary_slot_for_dest(&self, dest: ModDestination) -> bool {
        ModUiState::remove_primary_slot_for_dest(self, dest)
    }

    #[inline]
    fn dest_offset(&self, dest: ModDestination) -> f32 {
        self.telemetry.dest_offset(dest)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Data)]
pub(crate) struct FrameSyncToken {
    pub external_sync_rev: u64,
    pub mod_curve_dirty_rev: u64,
    pub preset_dirty_rev: u64,
    pub enabled_mask: u64,
    pub drag_scroll_tick: u64,
    pub conv_ui_rev: u64,
    #[cfg(feature = "ui-inspector")]
    pub inspector_req_tick: u64,
}

pub(crate) use super::mod_pill::ModSourcePill;

/// Zero-sized, non-hoverable per-window view whose `draw()` runs at 60 Hz on the UI thread in
/// `vizia_baseview` to drain retired FX engines and tick drag auto-scroll while dragging.
pub(super) struct FrameSyncView {
    mod_ui: Arc<ModUiState>,
}

impl FrameSyncView {
    fn new(cx: &mut Context, mod_ui: Arc<ModUiState>) -> Handle<'_, Self> {
        Self { mod_ui }
            .build(cx, |_| {})
            .position_type(PositionType::SelfDirected)
            .left(Pixels(0.0))
            .top(Pixels(0.0))
            .width(Pixels(0.0))
            .height(Pixels(0.0))
            .hoverable(false)
    }
}

impl View for FrameSyncView {
    fn element(&self) -> Option<&'static str> {
        Some("frame-sync")
    }

    fn draw(&self, _cx: &mut DrawContext, _canvas: &mut Canvas) {
        self.mod_ui.fx_swap_queue.drain_garbage();
        if self.mod_ui.fx_drag.is_active() {
            self.mod_ui.bump_drag_scroll_tick();
        }
    }
}

/// Mounts the per-window 60 Hz UI-thread sync observer (`FrameSyncView` + reactive `Binding`).
///
/// `vizia_baseview` never calls `cx.process_timers()`, so `cx.add_timer(...)` never fires in
/// VST3/CLAP hosts. Instead, `vizia_baseview` runs `binding_system` and `draw_system` every 60 Hz
/// frame per window: `FrameSyncView::draw()` drains retired FX engines and ticks active FX drags,
/// while the zero-child `Binding` observes `FrameSyncToken` and emits events directly into this
/// window's own `cx.event_queue` (zero idle overhead, 100% multi-instance isolated).
pub(crate) fn mount_ui_frame_sync(cx: &mut Context, mod_ui: Arc<ModUiState>) {
    FrameSyncView::new(cx, mod_ui.clone());
    Binding::new(
        cx,
        UiData::mod_ui.map(|m| m.frame_sync_token()),
        move |cx, _| {
            if mod_ui.poll_enabled_mask_changed() {
                cx.emit(UiEvent::ModUiChanged);
            }
            if mod_ui.poll_external_sync_changed() {
                cx.emit(UiEvent::SyncExternalState);
            }
            let rev = mod_ui.mod_curve_dirty_rev.load(Ordering::Acquire);
            if mod_ui.last_mod_curve_dirty_rev.swap(rev, Ordering::Relaxed) != rev {
                cx.emit(UiEvent::ModCurveDirtyChanged);
            }
            if mod_ui.poll_preset_dirty_changed() {
                cx.emit(UiEvent::PresetDirtyChanged);
            }
            if mod_ui.poll_conv_ui_changed() {
                cx.emit(UiEvent::ModValChanged);
            }
            if let Some((scroll_entity, dy)) = mod_ui.fx_drag.edge_scroll_target(cx.scale_factor())
            {
                cx.emit_to(scroll_entity, WindowEvent::MouseScroll(0.0, dy));
            }
            #[cfg(feature = "ui-inspector")]
            mod_ui.service_inspector_requests(cx);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fx_collapsed_mask_persists_across_mod_ui_recreation_and_state_roundtrip() {
        use nih_plug::prelude::Params;
        let params = Arc::new(JishynPluginParams::default());
        crate::presets::set_persisted_preset_state(&params, "Test", false);
        let open = || {
            ModUiState::new(
                params.clone(),
                Arc::new(ModUiTelemetry::new()),
                Arc::new(FxEngineSwapQueue::new(48_000.0)),
            )
        };
        let ui = open();
        ui.capture_preset_baseline();
        assert!(ui.toggle_fx_collapsed(0, 2));
        ui.set_lane_collapsed(1, true);
        ui.set_fx_collapsed(1, 0, false);
        ui.preset_dirty.poll_frame();
        assert!(!*params.preset_dirty.lock().unwrap());
        drop(ui);

        let reopened = open();
        assert!(reopened.fx_collapsed(0, 2));
        assert!(!reopened.fx_collapsed(1, 0));
        assert!(reopened.fx_collapsed(1, NUM_FX_SLOTS - 1));
        assert!(!reopened.fx_collapsed(2, 2));

        let fields = params.serialize_fields();
        assert!(fields.contains_key("fx_collapsed_mask"));
        // Restore only the layout while the editor stays open.
        params.fx_collapsed_mask.store_value([0; NUM_FX_BUSES]);
        assert!(reopened.poll_enabled_mask_changed());
        let expanded = reopened.frame_sync_token();
        params.deserialize_fields(&fields);
        assert_ne!(
            expanded.enabled_mask,
            reopened.frame_sync_token().enabled_mask
        );
        assert!(reopened.poll_enabled_mask_changed());
        assert!(!reopened.poll_enabled_mask_changed());
        assert!(reopened.fx_collapsed(0, 2));

        let restored = JishynPluginParams::default();
        restored.deserialize_fields(&fields);
        assert_eq!(
            restored.fx_collapsed_mask.snapshot(),
            params.fx_collapsed_mask.snapshot()
        );
        assert!(!*restored.preset_dirty.lock().unwrap());
    }

    #[test]
    fn talk_wah_bright_changes_the_frame_sync_mask() {
        use nih_plug::prelude::{BoolParam, EnumParam};

        let mut params = JishynPluginParams::default();
        params.fx_slots[0].fx_type = EnumParam::new("Type", crate::FxTypeParam::TalkWah);
        let off = ModUiState::compute_enabled_mask(&params);
        params.fx_slots[0].talk_wah_bright = BoolParam::new("Talk-Wah Bright", true);
        assert_ne!(off, ModUiState::compute_enabled_mask(&params));
        params.fx_slots[0].talk_wah_bright = BoolParam::new("Talk-Wah Bright", false);
        assert_eq!(off, ModUiState::compute_enabled_mask(&params));
    }

    #[test]
    fn add_matrix_slot_allocates_free_slots_until_full() {
        let ui = ModUiState::new(
            Arc::new(JishynPluginParams::default()),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(FxEngineSwapQueue::new(48_000.0)),
        );
        ui.set_active_mod_source(ModMatrixSource::Env2);
        for i in 0..NUM_MOD_SLOTS {
            assert_eq!(ui.add_matrix_slot(), Some(i));
        }
        assert_eq!(ui.add_matrix_slot(), None);
        let mat = ui.params.mod_matrix.snapshot();
        assert!(mat.is_source_routed(ModMatrixSource::Env2));
        for slot in &mat.slots {
            assert_eq!(slot.source, ModMatrixSource::Env2);
            assert_eq!(slot.destination, ModDestination::GlobalCoarse);
            assert_eq!(slot.depth, 0.25);
            assert!(slot.enabled && !slot.bipolar && !slot.bypassed);
            assert_eq!(slot.aux_source, ModMatrixSource::None);
            assert_eq!(slot.curve, 0.0);
        }
        ui.remove_slot_at(7);
        assert_eq!(ui.add_matrix_slot(), Some(7));
    }

    #[test]
    fn active_mod_source_filters_visible_and_editable_arc_cleanly() {
        let params = Arc::new(JishynPluginParams::default());
        let telemetry = Arc::new(ModUiTelemetry::new());
        let swap_queue = Arc::new(FxEngineSwapQueue::new(48_000.0));
        let ui = ModUiState::new(params, telemetry, swap_queue);

        // Assign two different sources (Env2 + ModSeq1) to the same destination
        ui.assign_drop(ModMatrixSource::Env2, ModDestination::Filter1Cutoff)
            .expect("assign Env2");
        ui.assign_drop(ModMatrixSource::ModSeq1, ModDestination::Filter1Cutoff)
            .expect("assign ModSeq1");

        // Last drop (ModSeq1) is active
        assert_eq!(ui.active_mod_source(), ModMatrixSource::ModSeq1);
        let (_, active_ms1) = ui
            .active_slot_for_dest(ModDestination::Filter1Cutoff)
            .expect("ModSeq1 slot active");
        assert_eq!(active_ms1.source, ModMatrixSource::ModSeq1);
        assert_eq!(
            ui.primary_slot_for_dest(ModDestination::Filter1Cutoff)
                .map(|(_, s)| s.source),
            Some(ModMatrixSource::ModSeq1)
        );

        // Switching active pill to Env2 switches arc & collar editing to Env2
        ui.set_active_mod_source(ModMatrixSource::Env2);
        let (_, active_e2) = ui
            .active_slot_for_dest(ModDestination::Filter1Cutoff)
            .expect("Env2 slot active");
        assert_eq!(active_e2.source, ModMatrixSource::Env2);

        // Switching to an unrouted pill (Macro1) keeps has_slots_for_dest true (Option A track+dot)
        // while returning None for active_slot_for_dest / primary_slot_for_dest
        ui.set_active_mod_source(ModMatrixSource::Macro1);
        assert!(ui.has_slots_for_dest(ModDestination::Filter1Cutoff));
        assert!(
            ui.active_slot_for_dest(ModDestination::Filter1Cutoff)
                .is_none()
        );
        assert!(
            ui.primary_slot_for_dest(ModDestination::Filter1Cutoff)
                .is_none()
        );
    }

    #[test]
    fn curve_results_wake_frame_sync_and_drain_once() {
        let ui = ModUiState::new(
            Arc::new(JishynPluginParams::default()),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(FxEngineSwapQueue::new(48_000.0)),
        );
        let preset = ModCurvePresetFile::from_lfo("Curve", jishyn_dsp::MsegCurve::default());
        ui.queue_pending_mod_curve_load(PendingModCurveLoad {
            seq_idx: 7,
            preset: preset.clone(),
            display_name: "Curve".into(),
        });
        assert!(ui.poll_external_sync_changed());
        assert!(!ui.take_external_dirs_dirty());
        let load = ui.take_pending_mod_curve_load().unwrap();
        assert_eq!(load.seq_idx, 7);
        assert_eq!(load.preset, preset);
        assert!(ui.take_pending_mod_curve_load().is_none());

        ui.notify_mod_curve_saved(3, ModCurvePresetKind::ModSeq, "Pattern".into());
        assert!(ui.poll_external_sync_changed());
        assert!(ui.take_external_dirs_dirty());
        assert_eq!(
            ui.take_pending_mod_curve_saved(),
            Some((3, ModCurvePresetKind::ModSeq, "Pattern".into()))
        );
        assert!(ui.take_pending_mod_curve_saved().is_none());
    }

    #[test]
    fn pending_patch_and_wt_custom_queue_and_drain_cleanly() {
        let params = Arc::new(JishynPluginParams::default());
        let telemetry = Arc::new(ModUiTelemetry::new());
        let swap_queue = Arc::new(FxEngineSwapQueue::new(48_000.0));
        let ui = ModUiState::new(params.clone(), telemetry, swap_queue);

        assert!(!ui.poll_external_sync_changed());
        assert!(ui.take_pending_patch().is_none());
        assert!(ui.take_pending_wt_custom(0).is_none());

        let patch = crate::presets::JishynPatch::capture("TestPatch", &params);
        ui.queue_pending_patch(patch, "TestPatch".to_string());
        assert!(ui.poll_external_sync_changed());
        assert!(!ui.poll_external_sync_changed());
        assert!(!ui.take_external_dirs_dirty());
        let pending = ui.take_pending_patch().expect("pending patch queued");
        assert_eq!(pending.name, "TestPatch");
        assert!(ui.take_pending_patch().is_none());

        // Per-instance monotonic wt_load_gen + fetch_max prevents out-of-order clobber
        let g1 = ui.next_wt_load_gen(2);
        let g2 = ui.next_wt_load_gen(2);
        assert!(g2 > g1);
        ui.queue_pending_wt_custom(2, g2);
        ui.queue_pending_wt_custom(2, g1);
        assert!(ui.poll_external_sync_changed());
        assert!(!ui.take_external_dirs_dirty());
        assert_eq!(ui.take_pending_wt_custom(2), Some(g2));
        assert!(ui.take_pending_wt_custom(2).is_none());
        assert!(ui.take_pending_wt_custom(99).is_none());

        // Patch load/init cancellation invalidates in-flight and queued wavetable loads
        let g3 = ui.next_wt_load_gen(0);
        ui.queue_pending_wt_custom(0, g3);
        ui.cancel_all_wt_loads();
        assert!(ui.current_wt_load_gen(0) > g3);
        assert!(ui.take_pending_wt_custom(0).is_none());

        // Directory/config sync sets external_dirs_dirty explicitly
        ui.notify_external_sync(Some((
            "Saved".to_string(),
            Some(std::path::PathBuf::from("/tmp/Saved.json")),
        )));
        assert!(ui.poll_external_sync_changed());
        assert!(ui.take_external_dirs_dirty());
        assert!(!ui.take_external_dirs_dirty());
        assert_eq!(
            ui.take_pending_preset_saved(),
            Some((
                "Saved".to_string(),
                Some(std::path::PathBuf::from("/tmp/Saved.json")),
            ))
        );
    }

    #[test]
    fn deck_and_drawer_can_share_a_drop_destination() {
        let ui = ModUiState::new(
            Arc::new(JishynPluginParams::default()),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(FxEngineSwapQueue::new(48_000.0)),
        );
        let dest = ModDestination::fx_bus_slot_param(0, 0, 3);
        for id in 0..2 {
            ui.register_popout_knob(
                id,
                dest,
                BoundingBox {
                    x: id as f32 * 50.,
                    y: 0.,
                    w: 30.,
                    h: 30.,
                },
            );
        }
        assert_eq!(ui.hit_test_cursor(10., 10.), Some(dest.index()));
        assert_eq!(ui.hit_test_cursor(60., 10.), Some(dest.index()));
        ui.unregister_popout_knob(1);
        assert_eq!(ui.hit_test_cursor(60., 10.), None);
        assert_eq!(ui.hit_test_cursor(10., 10.), Some(dest.index()));
    }

    #[test]
    fn drag_badge_tracks_motion_and_clears_on_cancel_or_drop() {
        let ui = ModUiState::new(
            Arc::new(JishynPluginParams::default()),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(FxEngineSwapQueue::new(48_000.0)),
        );
        let dest = ModDestination::Filter1Cutoff;
        ui.register_drop_rect(
            dest,
            0,
            BoundingBox {
                x: 0.0,
                y: 0.0,
                w: 30.0,
                h: 30.0,
            },
        );
        ui.start_drag(ModMatrixSource::Env1);
        ui.update_drag_cursor(2.0, 3.0, false);
        assert!(!ui.has_drop_target());
        assert_eq!(ui.drag_cursor(), None);
        ui.update_drag_cursor(10.5, 12.0, true);
        assert_eq!(ui.drag_cursor(), Some((10.5, 12.0)));
        assert!(ui.is_drop_target(dest));
        ui.clear_drag();
        assert!(!ui.has_drop_target());
        assert_eq!(ui.drag_cursor(), None);
        ui.start_drag(ModMatrixSource::ModSeq1);
        ui.update_drag_cursor(-1.0, -1.0, true);
        assert!(!ui.has_drop_target());
        ui.update_drag_cursor(12.0, 12.0, true);
        assert!(ui.finish_drop_at_cursor(12.0, 12.0));
        assert_eq!(
            ui.active_slot_for_dest(dest).unwrap().1.source,
            ModMatrixSource::ModSeq1
        );
        assert_eq!(ui.drag_cursor(), None);
        assert!(!ui.has_drop_target());
    }

    #[test]
    fn frame_sync_token_advances_once_on_curve_edit() {
        let params = Arc::new(JishynPluginParams::default());
        let ui = ModUiState::new(
            params.clone(),
            Arc::new(ModUiTelemetry::new()),
            Arc::new(FxEngineSwapQueue::new(48_000.0)),
        );
        ui.capture_mod_curve_baseline(0, ModCurvePresetKind::ModSeq, "Sequence");
        let before = ui.frame_sync_token();
        let mut bank = params.modseq_steps.snapshot();
        bank.seqs[0][0].start_level = 0.37;
        params.modseq_steps.store_value(bank);
        let after = ui.frame_sync_token();
        assert_eq!(after.mod_curve_dirty_rev, before.mod_curve_dirty_rev + 1);
        assert_eq!(after, ui.frame_sync_token());
    }

    #[test]
    fn frame_sync_token_tracks_async_sync_drag_ticks_and_stays_stable_when_idle() {
        let params = Arc::new(JishynPluginParams::default());
        let telemetry = Arc::new(ModUiTelemetry::new());
        let swap_queue = Arc::new(FxEngineSwapQueue::new(48_000.0));
        let ui = ModUiState::new(params.clone(), telemetry, swap_queue);

        let t0 = ui.frame_sync_token();
        assert_eq!(t0, ui.frame_sync_token(), "token must stay equal when idle");

        let g = ui.next_wt_load_gen(0);
        ui.queue_pending_wt_custom(0, g);
        let t1 = ui.frame_sync_token();
        assert_ne!(
            t1, t0,
            "custom wavetable handoff must advance frame_sync_token"
        );
        assert!(ui.poll_external_sync_changed());

        let patch = crate::presets::JishynPatch::capture("FrameSyncPatch", &params);
        ui.queue_pending_patch(patch, "FrameSyncPatch".to_string());
        let t2 = ui.frame_sync_token();
        assert_ne!(
            t2, t1,
            "pending patch handoff must advance frame_sync_token"
        );
        assert!(ui.poll_external_sync_changed());

        ui.notify_external_sync(None);
        let t3 = ui.frame_sync_token();
        assert_ne!(
            t3, t2,
            "external directory sync must advance frame_sync_token"
        );

        ui.bump_drag_scroll_tick();
        let t4 = ui.frame_sync_token();
        assert_ne!(t4, t3, "active drag tick must advance frame_sync_token");
        assert_eq!(
            t4,
            ui.frame_sync_token(),
            "token must stabilize after changes"
        );

        // Editing a clean named preset advances frame_sync_token via preset_dirty_rev once.
        crate::presets::set_persisted_preset_state(&params, "FrameSyncPreset", false);
        ui.capture_preset_baseline();
        assert_eq!(
            t4,
            ui.frame_sync_token(),
            "clean baseline must not advance token"
        );
        assert!(!ui.poll_preset_dirty_changed());
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[0] = "EDITED".to_string();
        }
        let t5 = ui.frame_sync_token();
        assert_ne!(t5, t4, "dirty transition must advance frame_sync_token");
        assert!(ui.poll_preset_dirty_changed());
        assert!(!ui.poll_preset_dirty_changed());
        assert_eq!(t5, ui.frame_sync_token(), "token must stabilize once dirty");
    }

    #[test]
    fn modseq_step_sync_stash_restores_and_clears_cleanly() {
        let params = Arc::new(JishynPluginParams::default());
        let telemetry = Arc::new(ModUiTelemetry::new());
        let fx_swap_queue = Arc::new(FxEngineSwapQueue::new(48_000.0));
        let ui = ModUiState::new(params.clone(), telemetry, fx_swap_queue);

        assert_eq!(ui.take_saved_modseq_step_sync(0), None);

        ui.stash_modseq_step_sync(0, crate::ModSeqSyncParam::StepRatio);
        ui.stash_modseq_step_sync(1, crate::ModSeqSyncParam::StepMs);
        assert_eq!(
            ui.take_saved_modseq_step_sync(0),
            Some(crate::ModSeqSyncParam::StepRatio)
        );
        assert_eq!(ui.take_saved_modseq_step_sync(0), None);
        assert_eq!(
            ui.take_saved_modseq_step_sync(1),
            Some(crate::ModSeqSyncParam::StepMs)
        );

        // Stashing a shared LFO/MODSEQ sync mode clears any prior step-sync stash.
        ui.stash_modseq_step_sync(2, crate::ModSeqSyncParam::StepRatio);
        ui.stash_modseq_step_sync(2, crate::ModSeqSyncParam::Straight);
        assert_eq!(ui.take_saved_modseq_step_sync(2), None);

        // Draining a pending patch (which may be a cancelled async load) must not prematurely
        // clear the stash; explicit clear (called on commit_loaded_patch / apply_init_patch) does.
        ui.stash_modseq_step_sync(3, crate::ModSeqSyncParam::StepMs);
        let patch = crate::presets::JishynPatch::capture("ResetStash", &params);
        ui.queue_pending_patch(patch, "ResetStash".to_string());
        assert!(ui.take_pending_patch().is_some());
        assert_eq!(
            ui.take_saved_modseq_step_sync(3),
            Some(crate::ModSeqSyncParam::StepMs)
        );

        ui.stash_modseq_step_sync(3, crate::ModSeqSyncParam::StepMs);
        ui.clear_saved_modseq_step_sync();
        assert_eq!(ui.take_saved_modseq_step_sync(3), None);
    }
}
