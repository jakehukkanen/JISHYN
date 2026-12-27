//! Local configuration (`presets_dir` / `wavetables_dir`), directory scanning, and JSON patch
//! serialization/deserialization for `JISHYN`.

mod config;
mod migrate;
mod mod_presets;
mod wt_cache;

pub use config::*;
pub use mod_presets::*;
pub use wt_cache::{load_wavetable_cached, lookup_wavetable_cached};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jishyn_dsp::{
    FxEngineSwapQueue, FxRackOrder, FxType, ModMatrixState, ModSeqStepBank, NUM_FX_BUSES,
    NUM_FX_SLOTS, Wavetable, WavetableBank,
};
use nih_plug::params::internals::ParamPtr;
use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};

use self::config::scan_extension;
use self::migrate::{migrate_mod_matrix_for_patch, resolve_patch_param_norm};
use crate::{JishynPluginParams, WavetableChoice};

pub const CURRENT_PATCH_VERSION: u32 = 19;
pub const MAX_PATCH_FILE_BYTES: u64 = 16 * 1024 * 1024;

pub type ParamIndex = Vec<(String, ParamPtr)>;

pub fn build_param_index(params: &JishynPluginParams) -> ParamIndex {
    params
        .param_map()
        .into_iter()
        .map(|(id, ptr, _)| (id, ptr))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JishynPatch {
    #[serde(default = "default_patch_version")]
    pub version: u32,
    #[serde(deserialize_with = "jishyn_dsp::serde_lenient::default_on_null")]
    pub name: String,
    #[serde(
        default,
        deserialize_with = "jishyn_dsp::serde_lenient::default_on_null",
        skip_serializing_if = "String::is_empty"
    )]
    pub plugin_version: String,
    /// Normalized `[0.0, 1.0]` values for backward compatibility and fallback recall.
    #[serde(deserialize_with = "jishyn_dsp::serde_lenient::default_on_null")]
    pub params: BTreeMap<String, f32>,
    /// Unnormalized plain values (`Hz`, `dB`, `%`, integer counts, enum indices) so future
    /// parameter range or step-count expansions preserve existing presets.
    #[serde(
        default,
        deserialize_with = "jishyn_dsp::serde_lenient::default_on_null",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub plain_params: BTreeMap<String, f32>,
    /// Canonical `#[name]` variant strings for `EnumParam`s so adding or reordering variants
    /// never shifts saved presets.
    #[serde(
        default,
        deserialize_with = "jishyn_dsp::serde_lenient::default_on_null",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub enum_names: BTreeMap<String, String>,
    #[serde(deserialize_with = "jishyn_dsp::serde_lenient::default_on_null")]
    pub mod_matrix: ModMatrixState,
    #[serde(deserialize_with = "jishyn_dsp::serde_lenient::default_on_null")]
    pub modseq_steps: ModSeqStepBank,
    #[serde(
        default,
        deserialize_with = "jishyn_dsp::serde_lenient::default_on_null"
    )]
    pub fx_rack_order: FxRackOrder,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fx_eq_configs: BTreeMap<String, jishyn_dsp::EqSlotConfig>,
    #[serde(default)]
    pub fx_curve_bank: jishyn_dsp::FxCurveBank,
    #[serde(
        default = "default_macro_names",
        deserialize_with = "deserialize_macro_names"
    )]
    pub macro_names: [String; 8],
    #[serde(deserialize_with = "jishyn_dsp::serde_lenient::fixed_array")]
    pub wavetable_paths: [String; 4],
    #[serde(
        default,
        deserialize_with = "jishyn_dsp::serde_lenient::default_on_null",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub fx_conv_ir_paths: BTreeMap<String, String>,
}

impl Default for JishynPatch {
    fn default() -> Self {
        Self {
            version: default_patch_version(),
            name: String::new(),
            plugin_version: String::new(),
            params: BTreeMap::new(),
            plain_params: BTreeMap::new(),
            enum_names: BTreeMap::new(),
            mod_matrix: ModMatrixState::default(),
            modseq_steps: ModSeqStepBank::default(),
            fx_rack_order: FxRackOrder::default(),
            fx_curve_bank: Default::default(),
            fx_eq_configs: Default::default(),
            macro_names: default_macro_names(),
            wavetable_paths: Default::default(),
            fx_conv_ir_paths: BTreeMap::new(),
        }
    }
}

fn default_patch_version() -> u32 {
    // Missing `"version"` implies legacy v1 so old normalized-enum migrations still run.
    1
}

fn default_macro_names() -> [String; 8] {
    std::array::from_fn(|i| format!("MACRO {}", i + 1))
}

fn deserialize_macro_names<'de, D>(deserializer: D) -> Result<[String; 8], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut names: [String; 8] = jishyn_dsp::serde_lenient::fixed_array(deserializer)?;
    for (i, slot) in names.iter_mut().enumerate() {
        if slot.trim().is_empty() {
            *slot = format!("MACRO {}", i + 1);
        }
    }
    Ok(names)
}

/// Resolves a stored custom wavetable path, falling back to `wavetables_dir` filename lookup
/// when sharing presets across computers or moved libraries.
pub fn resolve_wavetable_path(path_str: &str) -> Option<PathBuf> {
    let cfg = JishynConfig::load();
    resolve_wavetable_path_in_dir(path_str, cfg.wavetables_dir.as_deref())
}

/// Resolves a stored custom convolution IR path, falling back to `impulses_dir` filename lookup
/// when sharing presets across computers or moved libraries.
pub fn resolve_impulse_path(path_str: &str) -> Option<PathBuf> {
    let cfg = JishynConfig::load();
    resolve_wavetable_path_in_dir(path_str, cfg.impulses_dir.as_deref())
}

/// Resolves a stored custom convolution IR path using an already-scanned impulse entry list.
pub fn resolve_impulse_path_with_entries(
    path_str: &str,
    entries: &[DirectoryFileEntry],
) -> Option<PathBuf> {
    resolve_wavetable_path_with_entries(path_str, entries)
}

/// Resolves a stored custom wavetable path using an already-scanned wavetable entry list
/// (zero filesystem walk when falling back by filename).
pub fn resolve_wavetable_path_with_entries(
    path_str: &str,
    cached_entries: &[DirectoryFileEntry],
) -> Option<PathBuf> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let fname = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())?;
    cached_entries
        .iter()
        .find(|entry| {
            entry
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(fname))
        })
        .map(|entry| entry.path.clone())
}

fn resolve_wavetable_path_in_dir(path_str: &str, wavetables_dir: Option<&str>) -> Option<PathBuf> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let entries = scan_extension(wavetables_dir, "wav");
    resolve_wavetable_path_with_entries(trimmed, &entries)
}

/// Parses a parameter ID belonging to an FX slot (`bus 0..3`, `slot 0..30`).
fn parse_fx_slot_param_coords(id: &str) -> Option<(usize, usize)> {
    let (bus, rest) = if let Some(r) = id.strip_prefix("bus_b_") {
        (1usize, r)
    } else if let Some(r) = id.strip_prefix("bus_c_") {
        (2usize, r)
    } else {
        (0usize, id)
    };
    if !rest.starts_with("fx_")
        && !rest.starts_with("mb_")
        && !rest.starts_with("cmp_")
        && !rest.starts_with("mbc_")
    {
        return None;
    }
    let idx_str = rest.rsplit('_').next()?;
    let one_based = idx_str.parse::<usize>().ok()?;
    if (1..=NUM_FX_SLOTS).contains(&one_based) {
        Some((bus, one_based - 1))
    } else {
        None
    }
}

/// Parses a `fx_type_<n>` / `bus_b_fx_type_<n>` / `bus_c_fx_type_<n>` parameter ID.
fn parse_fx_type_param_coords(id: &str) -> Option<(usize, usize)> {
    let (bus, num_str) = if let Some(r) = id.strip_prefix("fx_type_") {
        (0usize, r)
    } else if let Some(r) = id.strip_prefix("bus_b_fx_type_") {
        (1usize, r)
    } else {
        let r = id.strip_prefix("bus_c_fx_type_")?;
        (2usize, r)
    };
    let one_based = num_str.parse::<usize>().ok()?;
    if (1..=NUM_FX_SLOTS).contains(&one_based) {
        Some((bus, one_based - 1))
    } else {
        None
    }
}

/// Provisions only FX slots that were active before or are active after a preset change,
/// skipping `Off -> Off` slots so the wait-free swap ring isn't flooded.
pub fn provision_changed_fx(
    params: &JishynPluginParams,
    swap_queue: &FxEngineSwapQueue,
    prev_active_masks: [u32; NUM_FX_BUSES],
) {
    let new_active_masks = params.fx_active_masks();
    for bus in 0..NUM_FX_BUSES {
        let dirty_mask = prev_active_masks[bus] | new_active_masks[bus];
        if dirty_mask == 0 {
            continue;
        }
        for (slot_idx, slot) in params.fx_bus_slots(bus).iter().enumerate() {
            if ((dirty_mask >> (slot_idx as u32)) & 1) == 0 {
                continue;
            }
            let fx_type = FxType::from(slot.fx_type.value());
            let stack = slot.stack.value().clamp(1, 4) as usize;
            swap_queue.provision_slot(bus, slot_idx, fx_type, stack);
        }
    }
}

/// Provisions all active FX engines off the RT thread (full scan fallback).
pub fn provision_active_fx(params: &JishynPluginParams, swap_queue: &FxEngineSwapQueue) {
    provision_changed_fx(params, swap_queue, [u32::MAX; NUM_FX_BUSES]);
}

#[inline]
unsafe fn should_write_param(ptr: ParamPtr, target_norm: f32) -> bool {
    let cur = unsafe { ptr.unmodulated_normalized_value() };
    match ptr {
        ParamPtr::FloatParam(_) => (cur - target_norm).abs() > 1e-6,
        ParamPtr::BoolParam(_) | ParamPtr::IntParam(_) | ParamPtr::EnumParam(_) => {
            cur.to_bits() != target_norm.to_bits() && (cur - target_norm).abs() > 1e-6
        }
    }
}

impl JishynPatch {
    pub fn capture(name: impl Into<String>, params: &Arc<JishynPluginParams>) -> Self {
        let active_masks = params.fx_active_masks();
        let mut param_values = BTreeMap::new();
        let mut plain_values = BTreeMap::new();
        let mut enum_names = BTreeMap::new();
        for (id, ptr, _) in params.param_map() {
            // Keep preset files compact: omit inactive extended slots (9..=30) whose type is Off.
            if let Some((bus, slot)) = parse_fx_slot_param_coords(&id) {
                if slot >= 8 && ((active_masks[bus] >> (slot as u32)) & 1) == 0 {
                    continue;
                }
            }
            // SAFETY: `ptr` comes from `params.param_map()` on a live `JishynPluginParams`.
            let (norm, plain, enum_name) = unsafe {
                let n = ptr.unmodulated_normalized_value();
                let p = ptr.unmodulated_plain_value();
                let en = matches!(ptr, ParamPtr::EnumParam(_))
                    .then(|| ptr.normalized_value_to_string(n, false));
                (n, p, en)
            };
            if norm.is_finite() {
                param_values.insert(id.clone(), norm);
            }
            if plain.is_finite() {
                plain_values.insert(id.clone(), plain);
            }
            if let Some(en) = enum_name {
                enum_names.insert(id, en);
            }
        }
        let macro_names = params
            .macro_names
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| default_macro_names());
        let wavetable_paths = params
            .wavetable_paths
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let fx_conv_ir_paths = params
            .fx_conv_ir_paths
            .lock()
            .map(|g| {
                g.iter()
                    .filter(|(_, v)| !v.trim().is_empty())
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();

        Self {
            version: CURRENT_PATCH_VERSION,
            name: name.into(),
            plugin_version: env!("CARGO_PKG_VERSION").to_string(),
            params: param_values,
            plain_params: plain_values,
            enum_names,
            mod_matrix: params.mod_matrix.snapshot(),
            modseq_steps: params.modseq_steps.snapshot(),
            fx_rack_order: params.reconciled_fx_rack_order(),
            fx_curve_bank: params.fx_curve_bank.snapshot(),
            fx_eq_configs: params.fx_eq_bank.snapshot().into(),
            macro_names,
            wavetable_paths,
            fx_conv_ir_paths,
        }
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize patch: {e}"))?;
        write_text_atomic(path, &json).map_err(|e| format!("Failed to write patch: {e}"))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("Failed to stat patch '{}': {e}", path.display()))?;
        if meta.len() > MAX_PATCH_FILE_BYTES {
            return Err(format!(
                "Patch '{}' exceeds max size ({} bytes > {} bytes)",
                path.display(),
                meta.len(),
                MAX_PATCH_FILE_BYTES
            ));
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read patch '{}': {e}", path.display()))?;
        let trimmed = raw.trim_start_matches('\u{feff}');
        serde_json::from_str(trimmed)
            .map_err(|e| format!("Failed to parse patch '{}': {e}", path.display()))
    }

    /// Resolves any custom wavetable `.wav` paths required by this patch before committing params.
    pub fn resolve_custom_wavetable_paths(
        &self,
        params: &JishynPluginParams,
        cached_entries: &[DirectoryFileEntry],
    ) -> [Option<PathBuf>; 4] {
        std::array::from_fn(|osc_idx| {
            let id = match osc_idx {
                0 => "wt_select_1",
                1 => "wt_select_2",
                2 => "wt_select_3",
                _ => "wt_select_4",
            };
            let ptr = params.oscs[osc_idx].wt_select.as_ptr();
            let norm = resolve_patch_param_norm(self, id, ptr);
            let choice = params.oscs[osc_idx].wt_select.preview_plain(norm);
            if choice == WavetableChoice::Custom {
                resolve_wavetable_path_with_entries(&self.wavetable_paths[osc_idx], cached_entries)
            } else {
                None
            }
        })
    }

    pub fn apply(
        &self,
        params: &Arc<JishynPluginParams>,
        gui_context: &Arc<dyn GuiContext>,
        bank: &Arc<WavetableBank>,
    ) -> [String; 8] {
        let param_index = build_param_index(params);
        self.apply_with_param_index(params, gui_context, bank, &param_index, None)
    }

    pub fn apply_with_param_index(
        &self,
        params: &Arc<JishynPluginParams>,
        gui_context: &Arc<dyn GuiContext>,
        bank: &Arc<WavetableBank>,
        param_index: &[(String, ParamPtr)],
        preloaded_wts: Option<[Option<(PathBuf, Arc<Wavetable>)>; 4]>,
    ) -> [String; 8] {
        let mut active_masks = [0u32; NUM_FX_BUSES];
        // Sparse patches omit entire slots. Avoid probing every historical effect
        // migration for each absent knob, but still reset changed host parameters.
        let mut present = [0u32; NUM_FX_BUSES];
        for id in self
            .params
            .keys()
            .chain(self.plain_params.keys())
            .chain(self.enum_names.keys())
        {
            if let Some((bus, slot)) = parse_fx_slot_param_coords(id) {
                present[bus] |= 1 << slot;
            }
        }
        for (id, ptr) in param_index {
            let ptr = *ptr;
            let norm = if matches!(ptr, ParamPtr::FloatParam(_))
                && parse_fx_slot_param_coords(id)
                    .is_some_and(|(bus, slot)| present[bus] & (1 << slot) == 0)
            {
                // SAFETY: The index was built from the live plugin parameters.
                unsafe { ptr.default_normalized_value() }
            } else {
                resolve_patch_param_norm(self, id, ptr)
            };
            if let Some((bus, slot)) = parse_fx_type_param_coords(id) {
                if norm > 1e-4 {
                    active_masks[bus] |= 1u32 << (slot as u32);
                }
            }
            // SAFETY: `ptr` belongs to `params` and is modified via `GuiContext`.
            unsafe {
                if should_write_param(ptr, norm) {
                    gui_context.raw_begin_set_parameter(ptr);
                    gui_context.raw_set_parameter_normalized(ptr, norm);
                    gui_context.raw_end_set_parameter(ptr);
                }
            }
        }
        params
            .mod_matrix
            .store_value(migrate_mod_matrix_for_patch(self));
        params.modseq_steps.store_value(self.modseq_steps);
        params.fx_curve_bank.store_value(self.fx_curve_bank.clone());
        params
            .fx_eq_bank
            .store_value(self.fx_eq_configs.clone().into());
        let mut order = self.fx_rack_order;
        order.reconcile_with_active_mask(active_masks);
        params.fx_rack_order.store_value(order);

        if let Ok(mut guard) = params.macro_names.lock() {
            *guard = self.macro_names.clone();
        }
        let mut resolved_paths: [String; 4] = Default::default();
        let use_preloaded = preloaded_wts.is_some();
        let mut preloaded = preloaded_wts.unwrap_or([None, None, None, None]);
        for osc_idx in 0..4 {
            let wt_choice = params.oscs[osc_idx].wt_select.value();
            if wt_choice == WavetableChoice::Custom {
                if let Some((found, wt)) = preloaded[osc_idx].take() {
                    bank.swap_custom(osc_idx, wt);
                    resolved_paths[osc_idx] = found.to_string_lossy().into_owned();
                    continue;
                }
                if !use_preloaded {
                    let raw_path = &self.wavetable_paths[osc_idx];
                    if let Some(found) = resolve_wavetable_path(raw_path) {
                        if let Ok(wt) = load_wavetable_cached(&found) {
                            bank.swap_custom(osc_idx, wt);
                            resolved_paths[osc_idx] = found.to_string_lossy().into_owned();
                            continue;
                        }
                    }
                }
            }
            let factory = wt_choice
                .factory_preset()
                .unwrap_or_else(|| jishyn_dsp::FactoryWavetable::from_index(0));
            bank.select_factory(osc_idx, factory);
        }
        if let Ok(mut guard) = params.wavetable_paths.lock() {
            *guard = resolved_paths;
        }
        if let Ok(mut guard) = params.fx_conv_ir_paths.lock() {
            *guard = self.fx_conv_ir_paths.clone();
        }
        self.macro_names.clone()
    }
}

pub fn init_patch(
    params: &Arc<JishynPluginParams>,
    gui_context: &Arc<dyn GuiContext>,
    bank: &Arc<WavetableBank>,
) -> [String; 8] {
    let param_index = build_param_index(params);
    init_patch_with_param_index(params, gui_context, bank, &param_index)
}

pub fn init_patch_with_param_index(
    params: &Arc<JishynPluginParams>,
    gui_context: &Arc<dyn GuiContext>,
    bank: &Arc<WavetableBank>,
    param_index: &[(String, ParamPtr)],
) -> [String; 8] {
    for &(_, ptr) in param_index {
        // SAFETY: `ptr` belongs to `params`.
        unsafe {
            let def = ptr.default_normalized_value();
            if should_write_param(ptr, def) {
                gui_context.raw_begin_set_parameter(ptr);
                gui_context.raw_set_parameter_normalized(ptr, def);
                gui_context.raw_end_set_parameter(ptr);
            }
        }
    }
    params.fx_collapsed_mask.store_value([0; NUM_FX_BUSES]);
    params.mod_matrix.store_value(ModMatrixState::default());
    params.modseq_steps.store_value(ModSeqStepBank::default());
    params.fx_curve_bank.store_value(Default::default());
    params.fx_eq_bank.store_value(Default::default());
    params
        .fx_rack_order
        .store_value(FxRackOrder::empty_explicit());

    let names = default_macro_names();
    if let Ok(mut guard) = params.macro_names.lock() {
        *guard = names.clone();
    }
    if let Ok(mut guard) = params.wavetable_paths.lock() {
        *guard = [String::new(), String::new(), String::new(), String::new()];
    }
    if let Ok(mut guard) = params.fx_conv_ir_paths.lock() {
        guard.clear();
    }
    for (osc_idx, osc) in params.oscs.iter().enumerate() {
        let factory = osc
            .wt_select
            .value()
            .factory_preset()
            .unwrap_or(jishyn_dsp::FactoryWavetable::BasicShapes);
        bank.select_factory(osc_idx, factory);
    }
    set_persisted_preset_state(params, "INIT", false);
    names
}

/// Finds and loads the next valid preset in `entries` starting from `current_path` (falling back
/// to `current_name`), skipping corrupt/unreadable files instead of dead-ending.
pub fn select_next_valid_preset(
    entries: &[DirectoryFileEntry],
    current_path: Option<&Path>,
    current_name: &str,
    dir: isize,
) -> Option<(JishynPatch, String, PathBuf)> {
    if entries.is_empty() {
        return None;
    }
    let cur_pos = current_path
        .and_then(|p| entries.iter().position(|e| e.path == p))
        .or_else(|| entries.iter().position(|e| e.name == current_name));
    let len = entries.len() as isize;
    let step = if dir >= 0 { 1isize } else { -1isize };
    let start_idx = match cur_pos {
        Some(idx) => (((idx as isize + dir) % len) + len) as usize % entries.len(),
        None => {
            if dir >= 0 {
                0
            } else {
                entries.len() - 1
            }
        }
    };
    for offset in 0..entries.len() {
        let idx =
            (((start_idx as isize + step * offset as isize) % len) + len) as usize % entries.len();
        let target = &entries[idx];
        if let Ok(patch) = JishynPatch::load_from_file(&target.path) {
            return Some((patch, target.name.clone(), target.path.clone()));
        }
    }
    None
}

pub fn set_persisted_preset_state(params: &JishynPluginParams, name: &str, dirty: bool) {
    if let Ok(mut guard) = params.current_preset_name.lock() {
        *guard = name.to_string();
    }
    if let Ok(mut guard) = params.preset_dirty.lock() {
        *guard = dirty;
    }
}

pub fn read_persisted_preset_state(params: &JishynPluginParams) -> (String, bool) {
    let name = params
        .current_preset_name
        .lock()
        .ok()
        .map(|g| g.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "INIT".to_string());
    let dirty = params.preset_dirty.lock().ok().map(|g| *g).unwrap_or(false) && name != "INIT";
    (name, dirty)
}

impl ModCurvePresetKind {
    pub(crate) const ALL: [Self; 2] = [Self::ModSeq, Self::Lfo];

    pub(crate) fn fields(
        self,
        params: &JishynPluginParams,
    ) -> (
        &crate::params::PersistedCurvePresetField<[String; jishyn_dsp::NUM_MODSEQS]>,
        &crate::params::PersistedCurvePresetField<[bool; jishyn_dsp::NUM_MODSEQS]>,
    ) {
        match self {
            Self::ModSeq => (&params.modseq_preset_names, &params.modseq_preset_dirty),
            Self::Lfo => (&params.lfo_preset_names, &params.lfo_preset_dirty),
        }
    }
}

pub fn read_persisted_mod_curve_state(
    params: &JishynPluginParams,
    slot: usize,
    kind: ModCurvePresetKind,
) -> (String, bool) {
    let (names, dirty) = kind.fields(params);
    let name = names.lock()[slot].clone();
    let dirty = name != "INIT" && dirty.lock()[slot];
    (name, dirty)
}

pub fn set_persisted_mod_curve_state(
    params: &JishynPluginParams,
    slot: usize,
    kind: ModCurvePresetKind,
    name: &str,
    dirty: bool,
) {
    let (names, flags) = kind.fields(params);
    names.lock()[slot] = name.to_owned();
    flags.lock()[slot] = dirty && name != "INIT";
}

pub fn reset_persisted_mod_curve_states(params: &JishynPluginParams) {
    for kind in ModCurvePresetKind::ALL {
        let (names, dirty) = kind.fields(params);
        names.lock().fill("INIT".into());
        dirty.lock().fill(false);
    }
}

pub fn format_preset_display_name(name: &str, dirty: bool) -> String {
    if dirty && name != "INIT" {
        format!("{name} *")
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_directory_tree_handles_subfolders_and_ignores_hidden_or_empty() {
        let base =
            std::env::temp_dir().join(format!("jishyn_scan_tree_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Analog")).unwrap();
        std::fs::create_dir_all(base.join("Bass/Reese")).unwrap();
        std::fs::create_dir_all(base.join("EmptyDir")).unwrap();
        std::fs::create_dir_all(base.join(".hidden_dir")).unwrap();

        std::fs::write(base.join("RootSaw.wav"), b"").unwrap();
        std::fs::write(base.join(".Hidden.wav"), b"").unwrap();
        std::fs::write(base.join("Analog/Juno.WAV"), b"").unwrap();
        std::fs::write(base.join("Analog/Arp.wav"), b"").unwrap();
        std::fs::write(base.join("Bass/Reese/Sub.wav"), b"").unwrap();
        std::fs::write(base.join(".hidden_dir/Ignore.wav"), b"").unwrap();
        std::fs::write(base.join("Analog/readme.txt"), b"").unwrap();

        let tree = scan_wavetable_tree(base.to_str());
        assert_eq!(tree.root_files.len(), 1);
        assert_eq!(tree.root_files[0].name, "RootSaw");

        assert_eq!(tree.folders.len(), 2);
        assert_eq!(tree.folders[0].name, "Analog");
        assert_eq!(
            tree.folders[0]
                .files
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Arp", "Juno"]
        );
        assert_eq!(tree.folders[1].name, "Bass");
        assert_eq!(tree.folders[1].rel_path, "Bass");
        assert_eq!(tree.folders[1].total_file_count(), 1);
        assert_eq!(tree.folders[1].subfolders.len(), 1);
        assert_eq!(tree.folders[1].subfolders[0].name, "Reese");
        assert_eq!(tree.folders[1].subfolders[0].rel_path, "Bass/Reese");
        assert_eq!(tree.folders[1].subfolders[0].files[0].name, "Sub");

        let flat = scan_wavetables(base.to_str());
        assert_eq!(flat.len(), 4);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn all_enum_and_plain_params_roundtrip_via_preset_primitives() {
        let params = Arc::new(JishynPluginParams::default());
        for (id, ptr, _) in params.param_map() {
            // SAFETY: `ptr` lives as long as `params`.
            unsafe {
                match ptr {
                    ParamPtr::EnumParam(_) => {
                        let steps = ptr.step_count().expect("enum has discrete steps");
                        for step in 0..=steps {
                            let expected = ptr.preview_normalized(step as f32);
                            let name = ptr.normalized_value_to_string(expected, false);
                            let by_name =
                                ptr.string_to_normalized_value(&name).unwrap_or_else(|| {
                                    panic!(
                                        "Enum {id} failed name roundtrip for {name:?} (step {step})"
                                    )
                                });
                            assert!(
                                (by_name - expected).abs() < 1e-4,
                                "Enum {id} name {name:?} mapped to {by_name}, expected {expected}"
                            );
                        }
                    }
                    ParamPtr::FloatParam(_) | ParamPtr::IntParam(_) | ParamPtr::BoolParam(_) => {
                        let norm = ptr.unmodulated_normalized_value();
                        let plain = ptr.unmodulated_plain_value();
                        let recovered = ptr.preview_normalized(plain);
                        assert!(
                            (recovered - norm).abs() < 1e-4,
                            "Param {id} plain={plain} roundtrip drifted: {norm} -> {recovered}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn legacy_v1_patches_migrate_fx_types_and_filter_modes_accurately() {
        let params = Arc::new(JishynPluginParams::default());
        let ptr_for = |target: &str| {
            params
                .param_map()
                .into_iter()
                .find(|(id, _, _)| id == target)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("Missing param {target}"))
        };

        // Simulate a v0.1 / v0.1.1 v1 patch: has `fx_diop_s_1`, lacks `fx_tr_flt_1`, 10 FxType variants (/9.0)
        let mut v01_patch = JishynPatch::default();
        v01_patch.version = 1;
        v01_patch.params.insert("fx_diop_s_1".into(), 0.5);
        v01_patch.params.insert("flt_slope_1".into(), 0.25);
        v01_patch.params.insert("fx_type_1".into(), 5.0 / 9.0); // Reverb
        v01_patch.params.insert("fx_type_2".into(), 6.0 / 9.0); // Clipper
        v01_patch.params.insert("fx_type_3".into(), 7.0 / 9.0); // Filter
        v01_patch.params.insert("fx_type_4".into(), 8.0 / 9.0); // Phaser
        v01_patch.params.insert("fx_type_5".into(), 9.0 / 9.0); // Dispersion
        v01_patch.params.insert("bus_b_fx_type_1".into(), 5.0 / 9.0); // Reverb on Bus B

        for (id, expected_label) in [
            ("fx_type_1", "Reverb"),
            ("fx_type_2", "Clipper"),
            ("fx_type_3", "Filter"),
            ("fx_type_4", "Phaser"),
            ("fx_type_5", "Dispersion"),
            ("bus_b_fx_type_1", "Reverb"),
        ] {
            let ptr = ptr_for(id);
            let n = resolve_patch_param_norm(&v01_patch, id, ptr);
            let label = unsafe { ptr.normalized_value_to_string(n, false) };
            assert_eq!(label, expected_label, "v0.1 migration mismatch on {id}");
        }

        // Simulate earliest pre-081fbb0 v1 patch: no `fx_diop_s_1`, no `flt_slope_1`
        let mut early_patch = JishynPatch::default();
        early_patch.version = 1;
        early_patch.params.insert("fx_type_1".into(), 7.0 / 7.0); // Filter (was variant 7 of 8)
        early_patch.params.insert("flt_mode_1".into(), 11.0 / 11.0); // Peak (was variant 11 of 12)
        let fx1 = resolve_patch_param_norm(&early_patch, "fx_type_1", ptr_for("fx_type_1"));
        let flt1 = resolve_patch_param_norm(&early_patch, "flt_mode_1", ptr_for("flt_mode_1"));
        assert_eq!(
            unsafe { ptr_for("fx_type_1").normalized_value_to_string(fx1, false) },
            "Filter"
        );
        assert_eq!(
            unsafe { ptr_for("flt_mode_1").normalized_value_to_string(flt1, false) },
            "Peak"
        );
    }

    #[test]
    fn future_and_malformed_patch_fields_deserialize_and_resolve_safely() {
        let params = Arc::new(JishynPluginParams::default());
        let ptr_for = |target: &str| {
            params
                .param_map()
                .into_iter()
                .find(|(id, _, _)| id == target)
                .map(|(_, ptr, _)| ptr)
                .unwrap()
        };

        let raw_json = "\u{feff}{
            \"version\": 99,
            \"name\": \"Future Patch\",
            \"plugin_version\": null,
            \"params\": {
                \"fx_type_1\": 0.99,
                \"fx_type_2\": 0.1,
                \"glide_ms\": 0.9,
                \"fx_stack_1\": 0.0,
                \"future_unknown_param\": 0.5
            },
            \"plain_params\": {
                \"fx_type_1\": 42.0,
                \"fx_type_2\": 99.0,
                \"glide_ms\": 125.0,
                \"fx_stack_1\": 3.0
            },
            \"enum_names\": {
                \"fx_type_1\": \"FutureSpectralGrain\",
                \"fx_type_2\": \"Reverb\"
            },
            \"macro_names\": [\"SUB\", \"\", \"GRIT\"],
            \"wavetable_paths\": [\"a.wav\", \"b.wav\", \"c.wav\", \"d.wav\", \"e.wav\"],
            \"mod_matrix\": {
                \"slots\": [
                    { \"source\": \"Macro1\", \"destination\": \"FutureDest\", \"depth\": 4.0, \"enabled\": true, \"curve\": 2.0 },
                    { \"source\": \"Env1\", \"destination\": \"Filter1Cutoff\", \"depth\": 0.5, \"enabled\": true, \"aux_source\": \"FutureAux\" }
                ]
            },
            \"modseq_steps\": {
                \"seqs\": [
                    [{ \"start_level\": 2.0, \"end_level\": -1.0, \"tension\": 9.0, \"shape\": \"FutureShape\" }]
                ],
                \"msegs\": [
                    { \"nodes\": [{ \"time_x\": 0.0, \"level_y\": 1.0, \"tension\": 0.0 }], \"num_nodes\": 1 }
                ]
            }
        }";

        let tmp =
            std::env::temp_dir().join(format!("jishyn_future_patch_{}.json", std::process::id()));
        std::fs::write(&tmp, raw_json).unwrap();
        let patch = JishynPatch::load_from_file(&tmp).expect("lenient patch load must succeed");
        let _ = std::fs::remove_file(&tmp);

        // Unknown future FX variant falls back to default (Empty), NOT clamped onto Tube Res.
        let fx1 = resolve_patch_param_norm(&patch, "fx_type_1", ptr_for("fx_type_1"));
        assert_eq!(
            unsafe { ptr_for("fx_type_1").normalized_value_to_string(fx1, false) },
            "Empty"
        );
        // Semantic `enum_names` beats stale index/normalized values
        let fx2 = resolve_patch_param_norm(&patch, "fx_type_2", ptr_for("fx_type_2"));
        assert_eq!(
            unsafe { ptr_for("fx_type_2").normalized_value_to_string(fx2, false) },
            "Reverb"
        );
        // `plain_params` beats normalized for Float/Int range changes
        let glide = resolve_patch_param_norm(&patch, "glide_ms", ptr_for("glide_ms"));
        assert!((unsafe { ptr_for("glide_ms").preview_plain(glide) } - 125.0).abs() < 0.01);
        let stack = resolve_patch_param_norm(&patch, "fx_stack_1", ptr_for("fx_stack_1"));
        assert_eq!(
            unsafe { ptr_for("fx_stack_1").preview_plain(stack) }.round(),
            3.0
        );

        // ModMatrix: unknown dest slot disabled & clamped; known slot preserves routing + drops unknown aux
        assert!(!patch.mod_matrix.slots[0].enabled);
        assert!((patch.mod_matrix.slots[0].depth - 1.0).abs() < 1e-6);
        assert!(patch.mod_matrix.slots[1].enabled);
        assert_eq!(
            patch.mod_matrix.slots[1].aux_source,
            jishyn_dsp::ModMatrixSource::None
        );

        // ModSeq & Mseg: clamped safely, unknown shape falls back to Linear, degenerate MSEG resets cleanly
        let s0 = patch.modseq_steps.seqs[0][0];
        assert!((s0.start_level - 1.0).abs() < 1e-6 && (s0.end_level - 0.0).abs() < 1e-6);
        assert_eq!(s0.shape, jishyn_dsp::ModSeqStepShape::Linear);
        assert_eq!(patch.modseq_steps.msegs[0].num_nodes, 4);

        // Missing parameter (`fx_tr_flt_1` omitted) resets cleanly to its default (true = 1.0)
        let tr_flt = resolve_patch_param_norm(&patch, "fx_tr_flt_1", ptr_for("fx_tr_flt_1"));
        assert!((tr_flt - 1.0).abs() < 1e-6);

        // Padded macro names & truncated wavetable paths
        assert_eq!(patch.macro_names[0], "SUB");
        assert_eq!(patch.macro_names[1], "MACRO 2");
        assert_eq!(patch.macro_names[7], "MACRO 8");
        assert_eq!(patch.wavetable_paths[3], "d.wav");

        // Cross-platform wavetable filename fallback (Windows path resolved inside configured dir)
        let wt_root =
            std::env::temp_dir().join(format!("jishyn_wt_resolve_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt_root);
        std::fs::create_dir_all(wt_root.join("Bass")).unwrap();
        let target_wt = wt_root.join("Bass/Reese.wav");
        std::fs::write(&target_wt, b"RIFF").unwrap();
        let resolved = resolve_wavetable_path_in_dir(
            r"C:\Users\Artist\Desktop\Tables\reese.wav",
            wt_root.to_str(),
        );
        assert_eq!(resolved.as_deref(), Some(target_wt.as_path()));
        let _ = std::fs::remove_dir_all(&wt_root);
    }

    #[test]
    fn legacy_distortion_quartile_patches_migrate_to_distortion_mode_and_neutral_bias() {
        let params_obj = JishynPluginParams::default();
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy.version = 2;
        for (slot, &(p1_val, expected_mode)) in [
            (0.10_f32, "Tube"),
            (0.35_f32, "Mech"),
            (0.60_f32, "Sine"),
            (0.85_f32, "Crush"),
        ]
        .iter()
        .enumerate()
        {
            let slot_num = slot + 1;
            let ty_id = format!("fx_type_{slot_num}");
            let p1_id = format!("fx_p1_{slot_num}");
            let dm_id = format!("fx_dist_m_{slot_num}");
            legacy
                .enum_names
                .insert(ty_id.clone(), "Distortion".to_string());
            legacy.params.insert(p1_id.clone(), p1_val);

            let resolved_mode = resolve_patch_param_norm(&legacy, &dm_id, ptr_for(&dm_id));
            assert_eq!(
                unsafe { ptr_for(&dm_id).normalized_value_to_string(resolved_mode, false) },
                *expected_mode
            );
            let resolved_bias = resolve_patch_param_norm(&legacy, &p1_id, ptr_for(&p1_id));
            assert!(
                (resolved_bias - 0.50).abs() < 1e-6,
                "legacy Distortion p1 ({p1_id}) should reset to 0.50 neutral Bias, got {resolved_bias}"
            );
        }

        // Modern patch with fx_dist_m_1 present preserves custom Bias
        let mut modern = JishynPatch::default();
        modern.version = 2;
        modern
            .enum_names
            .insert("fx_type_1".into(), "Distortion".into());
        modern
            .enum_names
            .insert("fx_dist_m_1".into(), "Classic B".into());
        modern.params.insert("fx_p1_1".into(), 0.72);
        let dm = resolve_patch_param_norm(&modern, "fx_dist_m_1", ptr_for("fx_dist_m_1"));
        assert_eq!(
            unsafe { ptr_for("fx_dist_m_1").normalized_value_to_string(dm, false) },
            "Classic B"
        );
        let bias = resolve_patch_param_norm(&modern, "fx_p1_1", ptr_for("fx_p1_1"));
        assert!((bias - 0.72).abs() < 1e-6);
    }

    #[test]
    fn legacy_insert_enum_names_alias_to_compact_labels() {
        let params_obj = JishynPluginParams::default();
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy
            .enum_names
            .insert("ins_mode_1".into(), "Tube -> Mech".into());
        legacy
            .enum_names
            .insert("ins_mode_2".into(), "Linear Fold".into());
        legacy
            .enum_names
            .insert("ins_pos_1".into(), "Pre-F1".into());
        legacy
            .enum_names
            .insert("ins_pos_2".into(), "Post-F2".into());

        for (id, expected) in [
            ("ins_mode_1", "T -> M"),
            ("ins_mode_2", "Lin Fold"),
            ("ins_pos_1", "| F1"),
            ("ins_pos_2", "| F2"),
        ] {
            let ptr = ptr_for(id);
            let norm = resolve_patch_param_norm(&legacy, id, ptr);
            assert_eq!(
                unsafe { ptr.normalized_value_to_string(norm, false) },
                expected
            );
        }
    }

    #[test]
    fn legacy_pm_enum_names_migrate_to_dual_warp() {
        let params_obj = Arc::new(JishynPluginParams::default());
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy.version = 3;
        legacy.enum_names.insert("mod_src_1".into(), "Osc 2".into());
        legacy.enum_names.insert("mod_type_1".into(), "PM".into());
        legacy.enum_names.insert("mod_src_2".into(), "Osc 1".into());
        legacy.enum_names.insert("mod_type_2".into(), "RM".into());

        for (id, expected) in [("warp2_mode_1", "FM 2"), ("warp2_mode_2", "RM 1")] {
            let ptr = ptr_for(id);
            let norm = resolve_patch_param_norm(&legacy, id, ptr);
            assert_eq!(
                unsafe { ptr.normalized_value_to_string(norm, false) },
                expected,
                "legacy PM/RM migration mismatch on {id}"
            );
        }

        let captured = JishynPatch::capture("Dual Warp Check", &params_obj);
        assert_eq!(
            captured.enum_names.get("warp_mode_1").map(String::as_str),
            Some("Off")
        );
        assert_eq!(
            captured.enum_names.get("warp2_mode_1").map(String::as_str),
            Some("Off")
        );
    }

    #[test]
    fn legacy_phaser_slot_migrates_rate_freq_bipolar_feedback_phase_poles_and_mod_matrix() {
        let params_obj = JishynPluginParams::default();
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy.version = 7;
        legacy
            .enum_names
            .insert("fx_type_1".into(), "Phaser".into());
        legacy.params.insert("fx_p1_1".into(), 0.30); // old Rate (~0.21 Hz)
        legacy.params.insert("fx_p2_1".into(), 0.70); // Depth
        legacy.params.insert("fx_p3_1".into(), 0.50); // old Feedback (0..88% -> 44%)
        legacy.params.insert("fx_p4_1".into(), 0.85); // Mix
        legacy.mod_matrix.slots[0] = jishyn_dsp::ModSlot {
            enabled: true,
            source: jishyn_dsp::ModMatrixSource::Env1,
            destination: jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 2),
            depth: 0.4,
            ..jishyn_dsp::ModSlot::default()
        };

        let p1 = resolve_patch_param_norm(&legacy, "fx_p1_1", ptr_for("fx_p1_1"));
        let expected_old_hz = 0.05 * 120.0_f32.powf(0.30);
        let new_hz = jishyn_dsp::phaser_rate_hz(p1);
        assert!((new_hz - expected_old_hz).abs() < 1e-3);

        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p2_1", ptr_for("fx_p2_1")) - 0.70).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p3_1", ptr_for("fx_p3_1")) - 0.50).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p4_1", ptr_for("fx_p4_1")) - 0.85).abs() < 1e-6
        );

        let p5 = resolve_patch_param_norm(&legacy, "fx_p5_1", ptr_for("fx_p5_1"));
        let expected_fb = 0.5 + 0.50 * (0.88 / 0.95) * 0.5;
        assert!((p5 - expected_fb).abs() < 1e-5);
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p6_1", ptr_for("fx_p6_1")) - 0.50).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p7_1", ptr_for("fx_p7_1")) - 0.00).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p8_1", ptr_for("fx_p8_1")) - 1.00).abs() < 1e-6
        );

        let poles_ptr = ptr_for("fx_ph_poles_1");
        let poles_norm = resolve_patch_param_norm(&legacy, "fx_ph_poles_1", poles_ptr);
        assert_eq!(
            unsafe { poles_ptr.normalized_value_to_string(poles_norm, false) },
            "6"
        );

        let mm = migrate_mod_matrix_for_patch(&legacy);
        assert_eq!(
            mm.slots[0].destination,
            jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 4)
        );
    }

    #[test]
    fn legacy_filter_slot_in_v6_patch_is_not_misdetected_as_phaser() {
        let params_obj = JishynPluginParams::default();
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy.version = 6;
        legacy
            .enum_names
            .insert("fx_type_1".into(), "Filter".into());
        legacy.plain_params.insert("fx_type_1".into(), 7.0);
        legacy.params.insert("fx_type_1".into(), 7.0 / 12.0);
        legacy.params.insert("fx_p1_1".into(), 0.22); // Cutoff
        legacy.params.insert("fx_p3_1".into(), 0.81); // Drive
        legacy.params.insert("fx_p5_1".into(), 0.64); // Freq 2
        legacy.mod_matrix.slots[0] = jishyn_dsp::ModSlot {
            enabled: true,
            source: jishyn_dsp::ModMatrixSource::Env1,
            destination: jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 2),
            depth: 0.4,
            ..jishyn_dsp::ModSlot::default()
        };

        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p1_1", ptr_for("fx_p1_1")) - 0.22).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p3_1", ptr_for("fx_p3_1")) - 0.81).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p5_1", ptr_for("fx_p5_1")) - 0.64).abs() < 1e-6
        );

        let mm = migrate_mod_matrix_for_patch(&legacy);
        assert_eq!(
            mm.slots[0].destination,
            jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 2)
        );
    }

    #[test]
    fn legacy_v8_reverb_slot_swaps_size_decay_converts_rt60_and_defaults_tank() {
        let params_obj = JishynPluginParams::default();
        let param_map = params_obj.param_map();
        let ptr_for = |id: &str| {
            *param_map
                .iter()
                .find(|(pid, _, _)| pid == id)
                .map(|(_, ptr, _)| ptr)
                .unwrap_or_else(|| panic!("missing param id {id}"))
        };

        let mut legacy = JishynPatch::default();
        legacy.version = 8;
        legacy
            .enum_names
            .insert("fx_type_1".into(), "Reverb".into());
        legacy.plain_params.insert("fx_type_1".into(), 5.0);
        legacy.params.insert("fx_p1_1".into(), 0.70); // old SIZE
        legacy.params.insert("fx_p2_1".into(), 0.80); // old DECAY %
        legacy.params.insert("fx_p3_1".into(), 0.33); // DAMP
        legacy.params.insert("fx_p5_1".into(), 0.24); // LOW CUT
        legacy.mod_matrix.slots[0] = jishyn_dsp::ModSlot {
            enabled: true,
            source: jishyn_dsp::ModMatrixSource::Env1,
            destination: jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 0), // old SIZE -> new 1
            depth: 0.4,
            ..jishyn_dsp::ModSlot::default()
        };
        legacy.mod_matrix.slots[1] = jishyn_dsp::ModSlot {
            enabled: true,
            source: jishyn_dsp::ModMatrixSource::Macro1,
            destination: jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 1), // old DECAY -> new 0
            depth: 0.5,
            ..jishyn_dsp::ModSlot::default()
        };

        let new_decay = resolve_patch_param_norm(&legacy, "fx_p1_1", ptr_for("fx_p1_1"));
        let new_size = resolve_patch_param_norm(&legacy, "fx_p2_1", ptr_for("fx_p2_1"));
        assert!((new_size - 0.70).abs() < 1e-6);
        assert!(
            new_decay > 0.3 && new_decay < 0.9,
            "unexpected migrated decay norm: {new_decay}"
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p3_1", ptr_for("fx_p3_1")) - 0.33).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p5_1", ptr_for("fx_p5_1")) - 0.24).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p9_1", ptr_for("fx_p9_1")) - 0.65).abs() < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p10_1", ptr_for("fx_p10_1")) - 0.25).abs()
                < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p11_1", ptr_for("fx_p11_1")) - 0.15).abs()
                < 1e-6
        );
        assert!(
            (resolve_patch_param_norm(&legacy, "fx_p12_1", ptr_for("fx_p12_1")) - 0.72).abs()
                < 1e-6
        );
        assert_eq!(
            resolve_patch_param_norm(&legacy, "fx_rev_frz_1", ptr_for("fx_rev_frz_1")),
            0.0
        );

        let mm = migrate_mod_matrix_for_patch(&legacy);
        assert_eq!(
            mm.slots[0].destination,
            jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 1)
        );
        assert_eq!(
            mm.slots[1].destination,
            jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 0)
        );
    }

    #[test]
    fn convolution_ir_paths_and_fallback_roundtrip() {
        let params = Arc::new(JishynPluginParams::default());
        if let Ok(mut g) = params.fx_conv_ir_paths.lock() {
            g.insert(
                crate::conv_slot_key(0, 2),
                "/missing/old/ConcertHall.wav".into(),
            );
            g.insert(crate::conv_slot_key(1, 0), "".into()); // empty entries omitted
        }
        let patch = JishynPatch::capture("ConvTest", &params);
        assert_eq!(patch.version, CURRENT_PATCH_VERSION);
        assert_eq!(patch.fx_conv_ir_paths.len(), 1);
        assert_eq!(
            patch.fx_conv_ir_paths.get("0_2").map(String::as_str),
            Some("/missing/old/ConcertHall.wav")
        );

        let json = serde_json::to_string(&patch).expect("serialize patch");
        let parsed: JishynPatch = serde_json::from_str(&json).expect("deserialize patch");
        assert_eq!(parsed.fx_conv_ir_paths, patch.fx_conv_ir_paths);

        // Filename fallback resolution when moved across machines.
        let entries = vec![DirectoryFileEntry {
            name: "ConcertHall".to_string(),
            path: PathBuf::from("/local/irs/Halls/ConcertHall.wav"),
        }];
        let resolved = resolve_impulse_path_with_entries("/missing/old/ConcertHall.wav", &entries);
        assert_eq!(
            resolved,
            Some(PathBuf::from("/local/irs/Halls/ConcertHall.wav"))
        );
    }
}
