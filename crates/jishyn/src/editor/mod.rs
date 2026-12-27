//! Warm dark-mode skeuomorphic Vizia GUI for `JISHYN`.
//!
//! Maintainability and readability for both humans and AI are top priorities in this layout:
//! - [`mod@self`] holds top-level UI state (`UiData`, `BottomTab`, `CenterStageTab`, `UiEvent`),
//!   macOS `baseview` resize notification, and the 3-Wing `1568 × 882` layout builders
//!   (`create`, `build_header_bar`, `build_left_wing`, `build_center_wing`, `build_right_wing`).
//! - [`controls`] centralizes shared label typography, dropdowns, readouts, knob/pill cells, and
//!   module chrome (`bold_label`, `build_dropdown_trigger_labels`, `build_param_readout_box`, etc.).
//! - [`widgets`] implements custom `femtovg` / `ParamWidgetBase` controls (`RotaryKnob`,
//!   `LedToggleSwitch`, `ParamStepPill`).
//! - [`scope`] draws the live single-cycle `WavetableScope` preview canvas.
//! - [`osc_panel`] builds each `OSC 1` – `OSC 4` hardware strip.
//! - [`noise_panel`] builds the per-voice stereo `NOISE` strip below `OSC 4`.
//! - [`filter_panel`] builds `FILTER 1` and `FILTER 2` with live frequency response curves.
//! - [`mod_bar`] provides draggable modulation source pills, 60 Hz redraw ticker,
//!   and the inline modulation slot inspector (`UNI/BIP`, remove, cycle).
//! - [`modseq_tab`] builds the `MODSEQ` bottom tab (`MSEQ 1`–`MSEQ 4` curves + `ENV 2`–`ENV 4`).
//! - [`routing_tab`] builds the `ROUTING` bottom tab (Filter sends, Topology, Feedback, Insert).

use std::sync::Arc;

use jishyn_dsp::mod_matrix::{ModMatrixSource, ModUiTelemetry};
use jishyn_dsp::{FxEngineSwapQueue, WavetableBank};
use nih_plug::prelude::{Editor, GuiContext};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::{ViziaState, ViziaTheming, create_vizia_editor};

pub(crate) use jishyn_ui::{UiKitEvent, UiShellState, theme, tokens, widgets};

use crate::JishynPluginParams;

mod context_menu;
mod controls;
mod filter_panel;
use jishyn_ui::fx_rack::{
    FxRackEvent, FxRackLayoutMode, build_fx_rack_wing, drag_overlay as fx_drag_overlay,
    picker_menu as fx_picker_menu,
};

mod fx_rack;
mod fx_scopes;
mod header_bar;
mod insert_panel;
#[cfg(feature = "ui-inspector")]
mod inspector_bridge;
mod macros_tab;
mod matrix_tab;
mod mod_bar;
mod mod_dest_format;
mod mod_drag_overlay;
mod mod_pill;
mod modseq;
mod noise_panel;
mod osc_panel;
mod preset_dirty;
mod preset_loader;
mod routing_tab;
mod scope;
mod settings_view;
mod voice_tab;

use crate::presets::ModCurvePresetKind;
use context_menu::build_mod_context_menu_overlay;
use controls::build_center_tab_button;
use filter_panel::build_dual_filter_section;
use fx_drag_overlay::FxDragOverlay;
use fx_picker_menu::{FxOverlayMenuKind, FxOverlayMenuState, build_fx_overlay_menu};
use fx_rack::JishynFxRackHost;
use header_bar::build_header_bar;
use insert_panel::build_insert_card;
use jishyn_dsp::NUM_MODSEQS;
use macros_tab::build_macros_tab;
use mod_bar::{ModSourcePill, ModUiState};
use modseq::{ModSeqSubTab, build_modseq_tab};
use noise_panel::build_noise_panel;
use osc_panel::build_osc_panel;
use preset_loader::CachedDirTree;
use routing_tab::build_routing_tab;

pub const BASE_WIDTH: u32 = tokens::WINDOW_W;
pub const BASE_HEIGHT: u32 = tokens::WINDOW_H;

pub(super) const AMBER_RGB: (u8, u8, u8) = (245, 179, 73);
pub(super) const CORAL_RGB: (u8, u8, u8) = (235, 140, 85);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MainViewMode {
    Main,
    Matrix,
    Settings,
}

impl Data for MainViewMode {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BottomTab {
    VoiceEnv,
    ModSeq,
    Routing,
}

impl Data for BottomTab {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OscCardTab {
    Main,
    Uni,
    Wt,
}

impl Data for OscCardTab {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CenterStageTab {
    Mod(ModSeqSubTab),
    Voice,
    Routing,
}

impl Data for CenterStageTab {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct ModContextMenuState {
    pub visible: bool,
    pub dest_idx: usize,
    pub osc_pitch_idx: Option<usize>,
    pub always_show_actions: bool,
    pub show_mod_picker: bool,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub rev: u64,
}

impl Data for ModContextMenuState {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

fn format_dir_display(dir: Option<&str>) -> String {
    match dir.filter(|s| !s.trim().is_empty()) {
        Some(s) => s.to_string(),
        None => "(Not Set)".to_string(),
    }
}

pub(crate) enum UiEvent {
    SelectViewMode(MainViewMode),
    SelectTab(BottomTab),
    SelectModSeqSubTab(ModSeqSubTab),
    SelectOscTab(usize, OscCardTab),
    SetCurveFloor(jishyn_dsp::CurveFloorDb),
    SetOscWtTab(bool),
    ToggleHeaderOscScopes(bool),
    SetFilterDriveDb(bool),
    SetOscWarpDriveDb(bool),
    ModUiChanged,
    ModValChanged,
    SetMacroName(usize, String),
    InitPatch,
    SaveModCurvePreset(usize, ModCurvePresetKind),
    LoadModCurvePresetDialog(usize, ModCurvePresetKind),
    LoadModCurvePresetPath(usize, ModCurvePresetKind, std::path::PathBuf, String),
    ModCurveDirtyChanged,
    ClearModCurvePresetLabel(usize, ModCurvePresetKind),
    ToggleModSeqPresetFolder(String),
    OpenModSeqPresetFolder(String),
    ToggleLfoPresetFolder(String),
    OpenLfoPresetFolder(String),
    SavePatch,
    LoadPatchDialog,
    LoadPresetPath(std::path::PathBuf, String),
    StepPreset(isize),
    PickPresetsDir,
    PickWavetablesDir,
    PickImpulsesDir,
    ClearPresetsDir,
    ClearWavetablesDir,
    ClearImpulsesDir,
    ResetDefaultDirs,
    RescanDirectories,
    ToggleWtFolder(String),
    TogglePresetFolder(String),
    OpenWtFolder(String),
    OpenPresetFolder(String),
    SyncExternalState,
    PresetDirtyChanged,
    ToggleModMenuPicker,
    HideModContextMenu,
    ModMenuRefresh,
}

#[derive(Lens)]
pub(crate) struct UiData {
    pub params: Arc<JishynPluginParams>,
    pub mod_ui: Arc<ModUiState>,
    #[lens(ignore)]
    pub gui_context: Arc<dyn GuiContext>,
    #[lens(ignore)]
    pub bank: Arc<WavetableBank>,
    pub view_mode: MainViewMode,
    pub active_tab: BottomTab,
    pub modseq_subtab: ModSeqSubTab,
    pub center_tab: CenterStageTab,
    pub osc_tabs: [OscCardTab; 4],
    pub default_curve_floor_db: jishyn_dsp::CurveFloorDb,
    pub show_osc_wt_tab: bool,
    pub show_header_osc_scopes: bool,
    pub filter_drive_db: bool,
    pub osc_warp_drive_db: bool,
    #[lens(ignore)]
    pub filter_drive_db_flag: Arc<std::sync::atomic::AtomicBool>,
    #[lens(ignore)]
    pub osc_warp_drive_db_flag: Arc<std::sync::atomic::AtomicBool>,
    pub mod_ui_rev: u64,
    pub mod_val_rev: u64,
    pub macro_names: [String; 8],
    pub current_preset_name: String,
    pub current_preset_display_name: String,
    #[lens(ignore)]
    pub current_preset_path: Option<std::path::PathBuf>,
    #[lens(ignore)]
    pub pending_preset_cursor: Option<(std::path::PathBuf, String)>,
    pub presets_dir_rev: u64,
    pub wavetables_dir_rev: u64,
    pub impulses_dir_rev: u64,
    pub modseq_presets_rev: u64,
    pub cached_modseq_presets_tree: CachedDirTree,
    pub expanded_modseq_preset_folder: Option<String>,
    pub modseq_preset_names: [String; NUM_MODSEQS],
    pub lfo_presets_rev: u64,
    pub cached_lfo_presets_tree: CachedDirTree,
    pub expanded_lfo_preset_folder: Option<String>,
    pub lfo_preset_names: [String; NUM_MODSEQS],
    pub cached_presets_tree: CachedDirTree,
    #[lens(ignore)]
    pub cached_presets_flat: Arc<Vec<crate::presets::DirectoryFileEntry>>,
    pub cached_wavetables_tree: CachedDirTree,
    #[lens(ignore)]
    pub cached_wavetables_flat: Arc<Vec<crate::presets::DirectoryFileEntry>>,
    pub expanded_preset_folder: Option<String>,
    pub expanded_wt_folder: Option<String>,
    pub presets_dir_display: String,
    pub wavetables_dir_display: String,
    pub impulses_dir_display: String,
    pub mod_menu: ModContextMenuState,
    pub fx_menu: FxOverlayMenuState,
    pub fx_popout: jishyn_ui::fx_rack::popout::FxPopoutState,
}

impl UiData {
    pub(crate) fn set_preset_state(&mut self, name: String, dirty: bool) {
        let dirty = dirty && name != "INIT";
        crate::presets::set_persisted_preset_state(&self.params, &name, dirty);
        self.current_preset_display_name = crate::presets::format_preset_display_name(&name, dirty);
        self.current_preset_name = name;
    }

    pub(crate) fn refresh_impulses_cache(&mut self, dir: Option<&str>) {
        let tree = crate::presets::scan_impulse_tree(dir);
        self.mod_ui.set_impulses_tree(tree);
    }
}

impl Model for UiData {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|kit_event, meta| match kit_event {
            UiKitEvent::ModUiChanged => {
                self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                self.mod_val_rev = self.mod_val_rev.wrapping_add(1);
                meta.consume();
            }
            UiKitEvent::ModValChanged => {
                self.mod_val_rev = self.mod_val_rev.wrapping_add(1);
                meta.consume();
            }
            UiKitEvent::ShowModContextMenu(dest, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.fx_menu.kind = FxOverlayMenuKind::None;
                self.mod_menu = ModContextMenuState {
                    visible: true,
                    dest_idx: dest.index(),
                    osc_pitch_idx: None,
                    always_show_actions: false,
                    show_mod_picker: false,
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.mod_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            UiKitEvent::ShowActionModContextMenu(dest, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.fx_menu.kind = FxOverlayMenuKind::None;
                self.mod_menu = ModContextMenuState {
                    visible: true,
                    dest_idx: dest.index(),
                    osc_pitch_idx: None,
                    always_show_actions: true,
                    show_mod_picker: false,
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.mod_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            UiKitEvent::ShowPitchContextMenu(osc_idx, dest, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.fx_menu.kind = FxOverlayMenuKind::None;
                self.mod_menu = ModContextMenuState {
                    visible: true,
                    dest_idx: dest.index(),
                    osc_pitch_idx: Some(*osc_idx),
                    always_show_actions: true,
                    show_mod_picker: false,
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.mod_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            _ => {}
        });

        event.map(|ui_event, meta| match ui_event {
            UiEvent::SelectViewMode(mode) => {
                self.view_mode = *mode;
                self.mod_ui.set_view_mode(match mode {
                    MainViewMode::Main => 0,
                    MainViewMode::Matrix => 2,
                    MainViewMode::Settings => 3,
                });
                cx.emit(UiKitEvent::HideTooltip);
                self.fx_menu.kind = FxOverlayMenuKind::None;
                self.mod_ui.clear_drag();
                self.mod_ui.fx_drag.cancel_drag();
                meta.consume();
            }
            UiEvent::SelectTab(tab) => {
                self.active_tab = *tab;
                self.mod_ui.set_active_tab(*tab);
                self.center_tab = match *tab {
                    BottomTab::VoiceEnv => CenterStageTab::Voice,
                    BottomTab::Routing => CenterStageTab::Routing,
                    BottomTab::ModSeq => CenterStageTab::Mod(self.modseq_subtab),
                };
                cx.emit(UiKitEvent::HideTooltip);
                meta.consume();
            }
            UiEvent::SelectModSeqSubTab(sub) => {
                self.modseq_subtab = *sub;
                self.mod_ui.set_modseq_subtab(*sub);
                if self.active_tab == BottomTab::ModSeq {
                    self.center_tab = CenterStageTab::Mod(*sub);
                }
                cx.emit(UiKitEvent::HideTooltip);
                meta.consume();
            }
            UiEvent::SelectOscTab(osc_idx, tab) => {
                if *osc_idx < 4 {
                    let target = if *tab == OscCardTab::Wt && !self.show_osc_wt_tab {
                        OscCardTab::Main
                    } else {
                        *tab
                    };
                    self.osc_tabs[*osc_idx] = target;
                    cx.emit(UiKitEvent::HideTooltip);
                }
                meta.consume();
            }
            UiEvent::ToggleHeaderOscScopes(value) => {
                self.show_header_osc_scopes = *value;
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.show_header_osc_scopes = *value;
                let _ = cfg.save();
                meta.consume();
            }
            UiEvent::SetCurveFloor(floor) => {
                self.default_curve_floor_db = *floor;
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.default_curve_floor_db = *floor;
                let _ = cfg.save();
            }
            UiEvent::SetOscWtTab(value) => {
                self.show_osc_wt_tab = *value;
                if !self.show_osc_wt_tab {
                    for tab in &mut self.osc_tabs {
                        if *tab == OscCardTab::Wt {
                            *tab = OscCardTab::Main;
                        }
                    }
                }
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.show_osc_wt_tab = self.show_osc_wt_tab;
                let _ = cfg.save();
                meta.consume();
            }
            UiEvent::SetFilterDriveDb(value) => {
                self.filter_drive_db = *value;
                self.filter_drive_db_flag
                    .store(self.filter_drive_db, std::sync::atomic::Ordering::Relaxed);
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.filter_drive_db = self.filter_drive_db;
                let _ = cfg.save();
                meta.consume();
            }
            UiEvent::SetOscWarpDriveDb(value) => {
                self.osc_warp_drive_db = *value;
                self.osc_warp_drive_db_flag
                    .store(self.osc_warp_drive_db, std::sync::atomic::Ordering::Relaxed);
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.osc_warp_drive_db = self.osc_warp_drive_db;
                let _ = cfg.save();
                meta.consume();
            }
            UiEvent::ModUiChanged => {
                self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                self.mod_val_rev = self.mod_val_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::ModValChanged => {
                self.mod_val_rev = self.mod_val_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::SetMacroName(idx, name) => {
                if *idx < 8 {
                    let trimmed = if name.trim().is_empty() {
                        format!("MACRO {}", idx + 1)
                    } else {
                        name.clone()
                    };
                    self.macro_names[*idx] = name.clone();
                    if let Ok(mut guard) = self.params.macro_names.lock() {
                        guard[*idx] = trimmed;
                    }
                    self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::InitPatch => {
                self.apply_init_patch();
                self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::SaveModCurvePreset(slot, kind)
            | UiEvent::LoadModCurvePresetDialog(slot, kind) => {
                self.mod_curve_dialog(
                    *slot,
                    *kind,
                    matches!(ui_event, UiEvent::SaveModCurvePreset(..)),
                );
                meta.consume();
            }
            UiEvent::LoadModCurvePresetPath(slot, kind, path, name) => {
                match mod_bar::PendingModCurveLoad::read(*slot, *kind, path) {
                    Ok(load) => {
                        self.apply_mod_curve(load);
                        cx.needs_redraw();
                    }
                    Err(err) => eprintln!("Cannot load curve preset {name}: {err}"),
                }
                meta.consume();
            }
            UiEvent::ModCurveDirtyChanged => {
                self.modseq_preset_names = self.params.curve_labels(ModCurvePresetKind::ModSeq);
                self.lfo_preset_names = self.params.curve_labels(ModCurvePresetKind::Lfo);
                meta.consume();
            }
            UiEvent::ClearModCurvePresetLabel(slot, kind) => {
                self.mod_ui.clear_mod_curve_baseline(*slot, *kind);
                self.set_mod_curve_label(*slot, *kind, "INIT".into());
                meta.consume();
            }
            UiEvent::ToggleModSeqPresetFolder(folder)
            | UiEvent::OpenModSeqPresetFolder(folder)
            | UiEvent::ToggleLfoPresetFolder(folder)
            | UiEvent::OpenLfoPresetFolder(folder) => {
                let (expanded, rev) = match ui_event {
                    UiEvent::ToggleModSeqPresetFolder(_) | UiEvent::OpenModSeqPresetFolder(_) => (
                        &mut self.expanded_modseq_preset_folder,
                        &mut self.modseq_presets_rev,
                    ),
                    _ => (
                        &mut self.expanded_lfo_preset_folder,
                        &mut self.lfo_presets_rev,
                    ),
                };
                if expanded.as_ref() != Some(folder) {
                    *expanded = Some(folder.clone());
                    *rev = rev.wrapping_add(1);
                } else if matches!(
                    ui_event,
                    UiEvent::ToggleModSeqPresetFolder(_) | UiEvent::ToggleLfoPresetFolder(_)
                ) {
                    *expanded = folder.rsplit_once('/').map(|(parent, _)| parent.to_owned());
                    *rev = rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::SavePatch => {
                let params = self.params.clone();
                let mod_ui = self.mod_ui.clone();
                let default_name = if self.current_preset_name == "INIT" {
                    "New Patch.json".to_string()
                } else {
                    format!("{}.json", self.current_preset_name)
                };
                let start_dir = crate::presets::JishynConfig::load().presets_dir;
                std::thread::spawn(move || {
                    let mut dlg = rfd::FileDialog::new()
                        .add_filter("JISHYN Patch", &["json"])
                        .set_file_name(&default_name);
                    if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(path) = dlg.save_file() {
                        let stem = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Patch")
                            .to_string();
                        let patch = crate::presets::JishynPatch::capture(&stem, &params);
                        if patch.save_to_file(&path).is_ok() {
                            mod_ui.notify_external_sync(Some((stem, Some(path))));
                        }
                    }
                });
                meta.consume();
            }
            UiEvent::LoadPatchDialog => {
                let mod_ui = self.mod_ui.clone();
                let start_dir = crate::presets::JishynConfig::load().presets_dir;
                std::thread::spawn(move || {
                    let mut dlg = rfd::FileDialog::new().add_filter("JISHYN Patch", &["json"]);
                    if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(path) = dlg.pick_file() {
                        if let Ok(patch) = crate::presets::JishynPatch::load_from_file(&path) {
                            let name = if patch.name.trim().is_empty() {
                                path.file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Patch")
                                    .to_string()
                            } else {
                                patch.name.clone()
                            };
                            // Apply parameter edits on the UI thread via SyncExternalState.
                            mod_ui.queue_pending_patch_with_path(patch, name, Some(path));
                        }
                    }
                });
                meta.consume();
            }
            UiEvent::LoadPresetPath(path, name) => {
                if let Ok(patch) = crate::presets::JishynPatch::load_from_file(path) {
                    if self.begin_load_patch(patch, name.clone(), Some(path.clone())) {
                        self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                    }
                }
                meta.consume();
            }
            UiEvent::StepPreset(dir) => {
                if self.step_preset(*dir) {
                    self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::PickPresetsDir => {
                let mod_ui = self.mod_ui.clone();
                let start_dir = crate::presets::JishynConfig::load().presets_dir;
                std::thread::spawn(move || {
                    let mut dlg = rfd::FileDialog::new();
                    if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(folder) = dlg.pick_folder() {
                        let mut cfg = crate::presets::JishynConfig::load();
                        cfg.presets_dir = Some(folder.to_string_lossy().into_owned());
                        let _ = cfg.save();
                        mod_ui.notify_external_sync(None);
                    }
                });
                meta.consume();
            }
            UiEvent::PickWavetablesDir => {
                let mod_ui = self.mod_ui.clone();
                let start_dir = crate::presets::JishynConfig::load().wavetables_dir;
                std::thread::spawn(move || {
                    let mut dlg = rfd::FileDialog::new();
                    if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(folder) = dlg.pick_folder() {
                        let mut cfg = crate::presets::JishynConfig::load();
                        cfg.wavetables_dir = Some(folder.to_string_lossy().into_owned());
                        let _ = cfg.save();
                        mod_ui.notify_external_sync(None);
                    }
                });
                meta.consume();
            }
            UiEvent::ClearPresetsDir => {
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.presets_dir = None;
                cfg.folders_initialized = true;
                let _ = cfg.save();
                self.presets_dir_display = "(Not Set)".to_string();
                self.expanded_preset_folder = None;
                self.pending_preset_cursor = None;
                self.refresh_presets_cache(None);
                self.presets_dir_rev = self.presets_dir_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::ClearWavetablesDir => {
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.wavetables_dir = None;
                cfg.folders_initialized = true;
                let _ = cfg.save();
                self.wavetables_dir_display = "(Not Set)".to_string();
                self.expanded_wt_folder = None;
                self.refresh_wavetables_cache(None);
                self.wavetables_dir_rev = self.wavetables_dir_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::PickImpulsesDir => {
                fx_rack::convolution_ops::pick_impulses_dir(self);
                meta.consume();
            }
            UiEvent::ClearImpulsesDir => {
                fx_rack::convolution_ops::clear_impulses_dir(self);
                meta.consume();
            }
            UiEvent::ResetDefaultDirs | UiEvent::RescanDirectories => {
                let mut cfg = crate::presets::JishynConfig::load();
                if matches!(ui_event, UiEvent::ResetDefaultDirs) && cfg.reset_default_folders() {
                    let _ = cfg.save();
                    self.pending_preset_cursor = None;
                }
                self.presets_dir_display = format_dir_display(cfg.presets_dir.as_deref());
                self.wavetables_dir_display = format_dir_display(cfg.wavetables_dir.as_deref());
                self.impulses_dir_display = format_dir_display(cfg.impulses_dir.as_deref());
                self.refresh_presets_cache(cfg.presets_dir.as_deref());
                self.refresh_wavetables_cache(cfg.wavetables_dir.as_deref());
                self.refresh_impulses_cache(cfg.impulses_dir.as_deref());
                self.refresh_mod_curve_presets_cache();
                self.expanded_preset_folder = None;
                self.expanded_wt_folder = None;
                self.mod_ui.set_expanded_ir_folder(None);
                self.presets_dir_rev = self.presets_dir_rev.wrapping_add(1);
                self.wavetables_dir_rev = self.wavetables_dir_rev.wrapping_add(1);
                self.impulses_dir_rev = self.impulses_dir_rev.wrapping_add(1);
                cx.emit(UiKitEvent::ReloadThemes);
                meta.consume();
            }
            UiEvent::ToggleWtFolder(folder) => {
                if self.expanded_wt_folder.as_deref() == Some(folder.as_str()) {
                    self.expanded_wt_folder = folder
                        .rsplit_once('/')
                        .map(|(parent, _)| parent.to_string());
                } else {
                    self.expanded_wt_folder = Some(folder.clone());
                }
                self.wavetables_dir_rev = self.wavetables_dir_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::OpenWtFolder(folder) => {
                if self.expanded_wt_folder.as_deref() != Some(folder.as_str()) {
                    self.expanded_wt_folder = Some(folder.clone());
                    self.wavetables_dir_rev = self.wavetables_dir_rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::TogglePresetFolder(folder) => {
                if self.expanded_preset_folder.as_deref() == Some(folder.as_str()) {
                    self.expanded_preset_folder = folder
                        .rsplit_once('/')
                        .map(|(parent, _)| parent.to_string());
                } else {
                    self.expanded_preset_folder = Some(folder.clone());
                }
                self.presets_dir_rev = self.presets_dir_rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::OpenPresetFolder(folder) => {
                if self.expanded_preset_folder.as_deref() != Some(folder.as_str()) {
                    self.expanded_preset_folder = Some(folder.clone());
                    self.presets_dir_rev = self.presets_dir_rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::SyncExternalState => {
                let mut needs_mod_ui_rev = false;
                if let Some(load) = self.mod_ui.take_pending_mod_curve_load() {
                    self.apply_mod_curve(load);
                    cx.needs_redraw();
                }
                if let Some((slot, kind, name)) = self.mod_ui.take_pending_mod_curve_saved() {
                    self.mod_ui.capture_mod_curve_baseline(slot, kind, &name);
                    self.set_mod_curve_label(slot, kind, name);
                }
                if let Some(pending) = self.mod_ui.take_pending_patch() {
                    match pending.load_gen {
                        Some(load_gen) => {
                            if load_gen == self.mod_ui.current_preset_load_gen() {
                                self.commit_loaded_patch(
                                    pending.patch,
                                    pending.name,
                                    pending.path,
                                    pending.preloaded_wts.unwrap_or([None, None, None, None]),
                                );
                                needs_mod_ui_rev = true;
                            }
                        }
                        None => {
                            if self.begin_load_patch(pending.patch, pending.name, pending.path) {
                                needs_mod_ui_rev = true;
                            }
                        }
                    }
                }
                for osc_idx in 0..4 {
                    if let Some(load_gen) = self.mod_ui.take_pending_wt_custom(osc_idx) {
                        if load_gen == self.mod_ui.current_wt_load_gen(osc_idx) {
                            controls::set_wavetable_choice(
                                &self.params,
                                &self.gui_context,
                                osc_idx,
                                crate::WavetableChoice::Custom,
                            );
                        }
                    }
                }
                if self.mod_ui.take_external_dirs_dirty() {
                    if let Some((name, saved_path)) = self.mod_ui.take_pending_preset_saved() {
                        self.pending_preset_cursor = None;
                        self.current_preset_path = saved_path;
                        self.set_preset_state(name, false);
                        self.mod_ui.capture_preset_baseline();
                    }
                    if let Ok(guard) = self.params.macro_names.lock() {
                        self.macro_names = guard.clone();
                    }
                    let cfg = crate::presets::JishynConfig::load();
                    self.presets_dir_display = format_dir_display(cfg.presets_dir.as_deref());
                    self.wavetables_dir_display = format_dir_display(cfg.wavetables_dir.as_deref());
                    self.impulses_dir_display = format_dir_display(cfg.impulses_dir.as_deref());
                    self.refresh_presets_cache(cfg.presets_dir.as_deref());
                    self.refresh_wavetables_cache(cfg.wavetables_dir.as_deref());
                    self.refresh_impulses_cache(cfg.impulses_dir.as_deref());
                    self.refresh_mod_curve_presets_cache();
                    self.presets_dir_rev = self.presets_dir_rev.wrapping_add(1);
                    self.wavetables_dir_rev = self.wavetables_dir_rev.wrapping_add(1);
                    self.impulses_dir_rev = self.impulses_dir_rev.wrapping_add(1);
                    needs_mod_ui_rev = true;
                }
                if needs_mod_ui_rev {
                    self.mod_ui_rev = self.mod_ui_rev.wrapping_add(1);
                }
                meta.consume();
            }
            UiEvent::PresetDirtyChanged => {
                let (name, dirty) = crate::presets::read_persisted_preset_state(&self.params);
                self.set_preset_state(name, dirty);
                meta.consume();
            }
            UiEvent::ToggleModMenuPicker => {
                self.mod_menu.show_mod_picker = !self.mod_menu.show_mod_picker;
                self.mod_menu.rev = self.mod_menu.rev.wrapping_add(1);
                meta.consume();
            }
            UiEvent::HideModContextMenu => {
                self.mod_menu.visible = false;
                self.mod_menu.show_mod_picker = false;
                meta.consume();
            }
            UiEvent::ModMenuRefresh => {
                self.mod_menu.rev = self.mod_menu.rev.wrapping_add(1);
                meta.consume();
            }
        });
        event.map(|event, meta| match event {
            FxRackEvent::OpenFxPopout(bus, slot) => {
                self.fx_popout.0 = Some(jishyn_ui::fx_rack::popout::FxPopoutTarget {
                    bus: *bus,
                    slot: *slot,
                    fx_type: self.params.fx_bus_slots(*bus)[*slot].fx_type.value().into(),
                });
                meta.consume();
            }
            FxRackEvent::CloseFxPopout => {
                self.fx_popout.0 = Option::None;
                meta.consume();
            }
            FxRackEvent::ToggleIrFolder(folder) => {
                fx_rack::convolution_ops::toggle_ir_folder(self, folder);
                meta.consume();
            }
            FxRackEvent::OpenIrFolder(folder) => {
                fx_rack::convolution_ops::open_ir_folder(self, folder);
                meta.consume();
            }
            FxRackEvent::SetConvIr(bus_idx, slot_idx, path_str) => {
                fx_rack::convolution_ops::set_conv_ir(self, *bus_idx, *slot_idx, path_str);
                meta.consume();
            }
            FxRackEvent::ClearConvIr(bus_idx, slot_idx) => {
                fx_rack::convolution_ops::clear_conv_ir(self, *bus_idx, *slot_idx);
                meta.consume();
            }
            FxRackEvent::BrowseConvIr(bus_idx, slot_idx) => {
                fx_rack::convolution_ops::browse_conv_ir(self, *bus_idx, *slot_idx);
                meta.consume();
            }
            FxRackEvent::StepConvIr(bus_idx, slot_idx, delta) => {
                fx_rack::convolution_ops::step_conv_ir(self, *bus_idx, *slot_idx, *delta);
                meta.consume();
            }
            FxRackEvent::ShowFxPicker(bus, target, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.mod_menu.visible = false;
                self.fx_menu = FxOverlayMenuState {
                    kind: FxOverlayMenuKind::Picker {
                        bus: *bus,
                        target: *target,
                    },
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.fx_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            FxRackEvent::ShowFxUnitMenu(bus, pos, slot, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.mod_menu.visible = false;
                self.fx_menu = FxOverlayMenuState {
                    kind: FxOverlayMenuKind::UnitContext {
                        bus: *bus,
                        pos: *pos,
                        slot: *slot,
                    },
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.fx_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            FxRackEvent::ShowFxLaneMenu(bus, x, y) => {
                cx.emit(UiKitEvent::HideTooltip);
                self.mod_menu.visible = false;
                self.fx_menu = FxOverlayMenuState {
                    kind: FxOverlayMenuKind::LaneContext { bus: *bus },
                    anchor_x: *x,
                    anchor_y: *y,
                    rev: self.fx_menu.rev.wrapping_add(1),
                };
                meta.consume();
            }
            FxRackEvent::HideFxOverlayMenu => {
                self.fx_menu.kind = FxOverlayMenuKind::None;
                meta.consume();
            }
        });
    }
}

pub(crate) fn default_state() -> Arc<ViziaState> {
    let cfg = crate::presets::JishynConfig::load();
    let scale = (cfg.ui_scale.clamp(85, 200) as f64) / 100.0;
    ViziaState::new_with_default_scale_factor(|| (BASE_WIDTH, BASE_HEIGHT), scale)
}

fn build_left_wing(
    cx: &mut Context,
    bank: Arc<WavetableBank>,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    VStack::new(cx, move |cx| {
        for idx in 0..4 {
            build_osc_panel(
                cx,
                idx,
                bank.clone(),
                params.clone(),
                gui_context.clone(),
                mod_ui.clone(),
            );
        }

        HStack::new(cx, move |cx| {
            build_noise_panel(cx, params.clone(), gui_context.clone(), mod_ui.clone());
            build_insert_card(
                cx,
                0,
                "INS 1",
                params.clone(),
                gui_context.clone(),
                mod_ui.clone(),
            );
            build_insert_card(cx, 1, "INS 2", params, gui_context, mod_ui);
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.0))
        .height(Pixels(tokens::LEFT_DOCK_H));
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Pixels(tokens::LEFT_WING_W))
    .height(Stretch(1.0));
}

fn build_center_wing(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    mod_ui: Arc<ModUiState>,
) {
    VStack::new(cx, move |cx| {
        build_dual_filter_section(cx, params.clone(), gui_context.clone(), mod_ui.clone());

        let p_stage = params;
        let g_stage = gui_context;
        let u_stage = mod_ui.clone();
        let u_tabs = mod_ui.clone();
        VStack::new(cx, move |cx| {
            let u_row1 = u_tabs.clone();
            let u_row2 = u_tabs;
            VStack::new(cx, move |cx| {
                HStack::new(cx, move |cx| {
                    build_center_tab_button(cx, CenterStageTab::Voice, "VOICE", 1.);
                    build_center_tab_button(cx, CenterStageTab::Routing, "ROUTE", 1.);
                })
                .class("center-tabs")
                .height(Pixels(tokens::CENTER_TAB_H))
                .width(Stretch(1.))
                .col_between(Pixels(tokens::SPACE_XS));
                HStack::new(cx, move |cx| {
                    for &src in &ModMatrixSource::MODSEQS {
                        ModSourcePill::new(cx, src, u_row1.clone())
                            .width(Stretch(1.0))
                            .height(Stretch(1.0));
                    }
                })
                .col_between(Pixels(tokens::SPACE_XS))
                .width(Stretch(1.0))
                .height(Stretch(1.0));

                HStack::new(cx, move |cx| {
                    for &src in &ModMatrixSource::ENVS {
                        ModSourcePill::new(cx, src, u_row2.clone())
                            .width(Stretch(1.0))
                            .height(Stretch(1.0));
                    }
                })
                .col_between(Pixels(tokens::SPACE_XS))
                .width(Stretch(1.0))
                .height(Stretch(1.0));
            })
            .class("tab-bar")
            .row_between(Pixels(tokens::SPACE_XS))
            .height(Pixels(tokens::CENTER_TABS_H))
            .width(Stretch(1.0));

            Binding::new(cx, UiData::active_tab, move |cx, active| {
                match active.get(cx) {
                    BottomTab::VoiceEnv => {
                        voice_tab::build_voice_tab(cx, p_stage.clone(), u_stage.clone());
                    }
                    BottomTab::ModSeq => {
                        build_modseq_tab(cx, p_stage.clone(), g_stage.clone(), u_stage.clone());
                    }
                    BottomTab::Routing => {
                        build_routing_tab(cx, p_stage.clone(), g_stage.clone(), u_stage.clone());
                    }
                }
            });
        })
        .row_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Stretch(1.0));

        build_macros_tab(cx, mod_ui);
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

fn build_right_wing(cx: &mut Context, gui_context: Arc<dyn GuiContext>, mod_ui: Arc<ModUiState>) {
    VStack::new(cx, move |cx| {
        build_fx_rack_wing(
            cx,
            gui_context,
            Arc::new(JishynFxRackHost(mod_ui)),
            FxRackLayoutMode::ThreeLane,
        );
    })
    .width(Pixels(tokens::RIGHT_WING_W))
    .height(Stretch(1.0));
}

pub fn build_jishyn_ui(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    bank: Arc<WavetableBank>,
    telemetry: Arc<ModUiTelemetry>,
    fx_swap_queue: Arc<FxEngineSwapQueue>,
    initial_theme: theme::ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    build_jishyn_ui_inner(
        cx,
        params,
        gui_context,
        bank,
        telemetry,
        fx_swap_queue,
        Arc::new(jishyn_dsp::ConvolutionBank::new(
            jishyn_dsp::NUM_FX_BUSES * jishyn_dsp::NUM_FX_SLOTS,
        )),
        initial_theme,
        initial_scale_pct,
        persist_settings,
        #[cfg(feature = "ui-inspector")]
        Arc::new(std::sync::atomic::AtomicU32::new(0)),
    );
}

#[allow(clippy::too_many_arguments)]
fn build_jishyn_ui_inner(
    cx: &mut Context,
    params: Arc<JishynPluginParams>,
    gui_context: Arc<dyn GuiContext>,
    bank: Arc<WavetableBank>,
    telemetry: Arc<ModUiTelemetry>,
    fx_swap_queue: Arc<FxEngineSwapQueue>,
    conv_bank: Arc<jishyn_dsp::ConvolutionBank>,
    initial_theme: theme::ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
    #[cfg(feature = "ui-inspector")] parent_window_id: Arc<std::sync::atomic::AtomicU32>,
) {
    let mut initial_cfg = crate::presets::JishynConfig::load();
    if persist_settings && initial_cfg.ensure_default_folders() {
        let _ = initial_cfg.save();
    }

    let mut shell = UiShellState::new(initial_theme, initial_scale_pct);
    if persist_settings {
        shell = shell
            .with_theme_callback(|name| {
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.theme = name.to_string();
                let _ = cfg.save();
            })
            .with_scale_callback(|pct| {
                let mut cfg = crate::presets::JishynConfig::load();
                cfg.ui_scale = pct;
                let _ = cfg.save();
            });
    }
    shell.install(cx);

    let mod_ui =
        ModUiState::new(params.clone(), telemetry, fx_swap_queue).with_conv_bank(conv_bank);
    mod_ui.set_impulses_tree(crate::presets::scan_impulse_tree(
        initial_cfg.impulses_dir.as_deref(),
    ));
    #[cfg(feature = "ui-inspector")]
    let mod_ui = mod_ui.with_parent_window_id(parent_window_id);
    let mod_ui = Arc::new(mod_ui);
    let initial_macro_names = params
        .macro_names
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| std::array::from_fn(|i| format!("MACRO {}", i + 1)));
    mod_ui.sync_mod_curves_on_editor_open();
    let modseq_preset_names = params.curve_labels(ModCurvePresetKind::ModSeq);
    let lfo_preset_names = params.curve_labels(ModCurvePresetKind::Lfo);
    let (initial_preset_name, initial_preset_dirty) = mod_ui.sync_preset_on_editor_open();
    let initial_preset_display_name =
        crate::presets::format_preset_display_name(&initial_preset_name, initial_preset_dirty);
    let initial_presets_tree = crate::presets::scan_preset_tree(initial_cfg.presets_dir.as_deref());
    let initial_presets_flat = crate::presets::flatten_directory_tree(&initial_presets_tree);
    let initial_wavetables_tree =
        crate::presets::scan_wavetable_tree(initial_cfg.wavetables_dir.as_deref());
    let initial_wavetables_flat = crate::presets::flatten_directory_tree(&initial_wavetables_tree);
    UiData {
        params: params.clone(),
        mod_ui: mod_ui.clone(),
        gui_context: gui_context.clone(),
        bank: bank.clone(),
        view_mode: MainViewMode::Main,
        active_tab: BottomTab::ModSeq,
        modseq_subtab: ModSeqSubTab::MSeq(0),
        center_tab: CenterStageTab::Mod(ModSeqSubTab::MSeq(0)),
        osc_tabs: [OscCardTab::Main; 4],
        default_curve_floor_db: initial_cfg.default_curve_floor_db,
        show_osc_wt_tab: initial_cfg.show_osc_wt_tab,
        show_header_osc_scopes: initial_cfg.show_header_osc_scopes,
        filter_drive_db: initial_cfg.filter_drive_db,
        osc_warp_drive_db: initial_cfg.osc_warp_drive_db,
        filter_drive_db_flag: Arc::new(std::sync::atomic::AtomicBool::new(
            initial_cfg.filter_drive_db,
        )),
        osc_warp_drive_db_flag: Arc::new(std::sync::atomic::AtomicBool::new(
            initial_cfg.osc_warp_drive_db,
        )),
        mod_ui_rev: 0,
        mod_val_rev: 0,
        macro_names: initial_macro_names,
        current_preset_name: initial_preset_name,
        current_preset_display_name: initial_preset_display_name,
        current_preset_path: None,
        pending_preset_cursor: None,
        presets_dir_rev: 0,
        wavetables_dir_rev: 0,
        impulses_dir_rev: 0,
        modseq_presets_rev: 0,
        cached_modseq_presets_tree: CachedDirTree(Arc::new(
            crate::presets::scan_modseq_preset_tree(),
        )),
        expanded_modseq_preset_folder: None,
        modseq_preset_names,
        lfo_presets_rev: 0,
        cached_lfo_presets_tree: CachedDirTree(Arc::new(crate::presets::scan_lfo_preset_tree())),
        expanded_lfo_preset_folder: None,
        lfo_preset_names,
        cached_presets_tree: CachedDirTree(Arc::new(initial_presets_tree)),
        cached_presets_flat: Arc::new(initial_presets_flat),
        cached_wavetables_tree: CachedDirTree(Arc::new(initial_wavetables_tree)),
        cached_wavetables_flat: Arc::new(initial_wavetables_flat),
        expanded_preset_folder: None,
        expanded_wt_folder: None,
        presets_dir_display: format_dir_display(initial_cfg.presets_dir.as_deref()),
        wavetables_dir_display: format_dir_display(initial_cfg.wavetables_dir.as_deref()),
        impulses_dir_display: format_dir_display(initial_cfg.impulses_dir.as_deref()),
        mod_menu: ModContextMenuState::default(),
        fx_menu: Default::default(),
        fx_popout: Default::default(),
    }
    .build(cx);
    jishyn_ui::fx_rack::popout::mount_fx_popout_models(cx);

    let bank_for_ui = bank;
    let params_for_ui = params;
    let gui_ctx_for_ui = gui_context;
    let params_menu = params_for_ui.clone();
    let gui_ctx_menu = gui_ctx_for_ui.clone();
    let gui_ctx_fx_menu = gui_ctx_for_ui.clone();
    let mod_ui_for_ui = mod_ui.clone();
    let mod_ui_fx_menu = mod_ui.clone();
    let mod_ui_esc = mod_ui.clone();
    let fx_drag_overlay_state = mod_ui.fx_drag.clone();

    VStack::new(cx, move |cx| {
        // Prevent Spacebar (e.g. DAW transport play/stop) from triggering focused buttons,
        // and let Esc cancel active FX drags or close floating menus.
        cx.add_listener(move |_view: &mut VStack, cx, event| {
            event.map(|window_event, meta| match window_event {
                WindowEvent::KeyDown(Code::Space, _)
                | WindowEvent::KeyUp(Code::Space, _)
                | WindowEvent::Press { mouse: false }
                | WindowEvent::PressDown { mouse: false } => {
                    meta.consume();
                }
                WindowEvent::KeyDown(Code::Escape, _) => {
                    if mod_ui_esc.fx_drag.cancel_drag() {
                        cx.emit(UiEvent::ModValChanged);
                        cx.needs_redraw();
                    }
                    cx.emit(FxRackEvent::HideFxOverlayMenu);
                    cx.emit(FxRackEvent::CloseFxPopout);
                    cx.emit(UiEvent::HideModContextMenu);
                    meta.consume();
                }
                _ => {}
            });
        });

        mod_bar::mount_ui_frame_sync(cx, mod_ui_for_ui.clone());

        build_header_bar(
            cx,
            mod_ui_for_ui.clone(),
            bank_for_ui.clone(),
            gui_ctx_for_ui.clone(),
        );

        // Main chassis: 3-Wing Widescreen Layout (Left Oscs + Noise, Center Synth Core, Right 3-Lane FX),
        // MATRIX Overview, or Settings.
        VStack::new(cx, move |cx| {
            VStack::new(cx, move |cx| {
                let bank_m = bank_for_ui.clone();
                let params_m = params_for_ui.clone();
                let gui_m = gui_ctx_for_ui.clone();
                let mod_ui_m = mod_ui_for_ui.clone();

                Binding::new(cx, UiData::view_mode, move |cx, mode| match mode.get(cx) {
                    MainViewMode::Main => {
                        let bank_c = bank_m.clone();
                        let params_c = params_m.clone();
                        let gui_c = gui_m.clone();
                        let mod_ui_c = mod_ui_m.clone();
                        HStack::new(cx, move |cx| {
                            build_left_wing(
                                cx,
                                bank_c,
                                params_c.clone(),
                                gui_c.clone(),
                                mod_ui_c.clone(),
                            );
                            build_center_wing(
                                cx,
                                params_c.clone(),
                                gui_c.clone(),
                                mod_ui_c.clone(),
                            );
                            build_right_wing(cx, gui_c, mod_ui_c);
                        })
                        .col_between(Pixels(tokens::SPACE_MD))
                        .width(Stretch(1.0))
                        .height(Stretch(1.0));
                    }
                    MainViewMode::Matrix => {
                        matrix_tab::build_matrix_view(cx, mod_ui_m.clone());
                    }
                    MainViewMode::Settings => {
                        settings_view::build_settings_view(cx, params_m.clone(), gui_m.clone());
                    }
                });
            })
            .class("section-panel")
            .width(Stretch(1.0))
            .height(Stretch(1.0));
        })
        .class("main-chassis")
        .width(Stretch(1.0))
        .height(Stretch(1.0));

        // Global floating value tooltip overlay
        jishyn_ui::fx_rack::popout::build_fx_popout_overlay(
            cx,
            Arc::new(JishynFxRackHost(mod_ui_fx_menu.clone())),
            gui_ctx_fx_menu.clone(),
        );
        jishyn_ui::build_tooltip_overlay(cx, BASE_WIDTH as f32, BASE_HEIGHT as f32);

        build_mod_context_menu_overlay(cx, mod_ui.clone(), params_menu, gui_ctx_menu);
        build_fx_overlay_menu(
            cx,
            Arc::new(JishynFxRackHost(mod_ui_fx_menu)),
            gui_ctx_fx_menu,
        );
        FxDragOverlay::new(cx, fx_drag_overlay_state);
        mod_drag_overlay::ModDragOverlay::new(cx, mod_ui);
    })
    .class("plugin-root")
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

pub(crate) fn create(
    params: Arc<JishynPluginParams>,
    editor_state: Arc<ViziaState>,
    bank: Arc<WavetableBank>,
    telemetry: Arc<ModUiTelemetry>,
    fx_swap_queue: Arc<FxEngineSwapQueue>,
    conv_bank: Arc<jishyn_dsp::ConvolutionBank>,
) -> Option<Box<dyn Editor>> {
    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let parent_window_id = Arc::new(std::sync::atomic::AtomicU32::new(0));
    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let parent_window_id_ui = parent_window_id.clone();

    let editor = create_vizia_editor(
        editor_state,
        ViziaTheming::Builtin,
        move |cx, gui_context| {
            #[cfg(target_os = "linux")]
            jishyn_ui::editor_window::install_cursor(cx, &parent_window_id_ui);
            let initial_cfg = crate::presets::JishynConfig::load();
            let initial_scale_pct = initial_cfg.ui_scale.clamp(85, 200);
            let initial_theme = theme::find_theme_by_name(&initial_cfg.theme);
            build_jishyn_ui_inner(
                cx,
                params.clone(),
                gui_context,
                bank.clone(),
                telemetry.clone(),
                fx_swap_queue.clone(),
                conv_bank.clone(),
                initial_theme,
                initial_scale_pct,
                true,
                #[cfg(feature = "ui-inspector")]
                parent_window_id_ui.clone(),
            );
        },
    );

    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let editor = jishyn_ui::editor_window::wrap_editor(editor, parent_window_id);

    editor
}
