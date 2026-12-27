//! `nih-plug` parameter definitions, nested racks, and persisted plugin state.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use jishyn_dsp::{
    FxRackOrder, FxType, ModMatrixState, ModSeqStepBank, NUM_FX_BUSES, NUM_FX_SLOTS, NUM_MOD_ENVS,
    NUM_MODSEQS,
};
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;
use serde::{Serialize, de::DeserializeOwned};

use crate::editor;

pub mod fx;
pub mod mod_params;
pub mod osc;

pub use fx::*;
pub use mod_params::*;
pub use osc::*;

/// Lock-free `ArcSwap<T>` wrapper persisted by `nih-plug` via JSON (`#[persist = "..."]`).
pub struct PersistedArcSwap<T>(pub Arc<ArcSwap<T>>, Arc<Mutex<Vec<Arc<T>>>>);

impl<T> Clone for PersistedArcSwap<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0), self.1.clone())
    }
}

impl<T: Default> Default for PersistedArcSwap<T> {
    fn default() -> Self {
        Self(
            Arc::new(ArcSwap::from_pointee(T::default())),
            Default::default(),
        )
    }
}

impl<T: Clone> PersistedArcSwap<T> {
    #[inline]
    pub fn load(&self) -> arc_swap::Guard<Arc<T>> {
        self.0.load()
    }

    #[inline]
    pub fn snapshot(&self) -> T {
        let guard = self.0.load();
        (**guard).clone()
    }

    #[inline]
    pub fn store_value(&self, val: T) {
        // Retain snapshots still borrowed by an audio callback. Only writers reclaim them.
        let previous = self.0.swap(Arc::new(val));
        let mut retired = self.1.lock().unwrap();
        retired.push(previous);
        retired.retain(|snapshot| Arc::strong_count(snapshot) > 1);
    }
}

impl<'a, T> PersistentField<'a, T> for PersistedArcSwap<T>
where
    T: Clone + Default + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn set(&self, new_value: T) {
        self.store_value(new_value);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&T) -> R,
    {
        let guard = self.0.load();
        f(&**guard)
    }
}

/// Persisted `Mutex<T>` field that invalidates the session preset dirty-tracking baseline
/// whenever `nih-plug` deserializes state in-place (`VST3::setState` / `clap_plugin_state::load`).
pub struct PersistedPresetField<T> {
    value: Arc<Mutex<T>>,
    preset_has_baseline: Arc<AtomicBool>,
}

impl<T> PersistedPresetField<T> {
    pub fn new(initial: T, preset_has_baseline: Arc<AtomicBool>) -> Self {
        Self {
            value: Arc::new(Mutex::new(initial)),
            preset_has_baseline,
        }
    }

    pub fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, T>> {
        self.value.lock()
    }
}

impl<'a, T> PersistentField<'a, T> for PersistedPresetField<T>
where
    T: Serialize + DeserializeOwned + Send + 'static,
{
    fn set(&self, new_value: T) {
        if let Ok(mut guard) = self.value.lock() {
            *guard = new_value;
        }
        self.preset_has_baseline.store(false, Ordering::Release);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&T) -> R,
    {
        let guard = self.value.lock().unwrap_or_else(|e| e.into_inner());
        f(&guard)
    }
}

/// DAW restores replace a whole array, invalidating every baseline of this kind.
pub struct PersistedCurvePresetField<T> {
    value: Mutex<T>,
    baselines: Arc<[AtomicBool; NUM_MODSEQS]>,
    restored: Arc<AtomicBool>,
}

impl<T> PersistedCurvePresetField<T> {
    fn new(
        initial: T,
        baselines: &Arc<[AtomicBool; NUM_MODSEQS]>,
        restored: &Arc<AtomicBool>,
    ) -> Self {
        Self {
            value: Mutex::new(initial),
            baselines: baselines.clone(),
            restored: restored.clone(),
        }
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        self.value.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl<'a, T: Serialize + DeserializeOwned + Send + 'static> PersistentField<'a, T>
    for PersistedCurvePresetField<T>
{
    fn set(&self, value: T) {
        let mut guard = self.lock();
        *guard = value;
        for flag in self.baselines.iter() {
            flag.store(false, Ordering::Release);
        }
        self.restored.store(true, Ordering::Release);
    }

    fn map<F: Fn(&T) -> R, R>(&self, f: F) -> R {
        f(&self.lock())
    }
}

pub(super) fn env_time_param(name: &str, default_val: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default_val,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_unit(" s")
    .with_value_to_string(formatters::v2s_f32_rounded(3))
}

pub(super) fn percentage_param(name: &str, default_val: f32) -> FloatParam {
    FloatParam::new(name, default_val, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

#[derive(Params)]
pub struct JishynPluginParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,
    pub(crate) scope_rate: jishyn_ui::scopes::ScopeSampleRate,

    #[persist = "wavetable_paths"]
    pub wavetable_paths: Arc<Mutex<[String; 4]>>,

    #[persist = "fx_conv_ir_paths"]
    pub fx_conv_ir_paths: Arc<Mutex<BTreeMap<String, String>>>,

    #[persist = "mod_matrix"]
    pub mod_matrix: PersistedArcSwap<ModMatrixState>,

    #[persist = "modseq_steps"]
    pub modseq_steps: PersistedArcSwap<ModSeqStepBank>,

    #[persist = "fx_curve_bank"]
    pub fx_curve_bank: PersistedArcSwap<jishyn_dsp::FxCurveBank>,
    #[persist = "fx_eq_bank"]
    pub fx_eq_bank: PersistedArcSwap<jishyn_dsp::FxEqBank>,
    #[persist = "fx_rack_order"]
    pub fx_rack_order: PersistedArcSwap<FxRackOrder>,

    #[persist = "fx_collapsed_mask"]
    pub fx_collapsed_mask: PersistedArcSwap<[u32; NUM_FX_BUSES]>,

    #[id = "master_vol"]
    pub master_volume_db: FloatParam,

    #[id = "dc_blocker"]
    pub dc_blocker: BoolParam,

    #[id = "master_limiter"]
    pub master_limiter: BoolParam,

    #[id = "modseq_swing"]
    pub modseq_swing: BoolParam,

    #[id = "hq_mode"]
    pub hq_mode: BoolParam,
    #[id = "audio_mod_smooth"]
    pub audio_mod_smooth: BoolParam,

    #[id = "mono_legato"]
    pub mono_legato: BoolParam,

    #[id = "glide_ms"]
    pub glide_ms: FloatParam,

    #[id = "pb_range"]
    pub pitch_bend_range: IntParam,

    #[id = "mpe_en"]
    pub mpe_enabled: BoolParam,

    #[id = "mpe_pb"]
    pub mpe_pitch_bend_range: IntParam,

    #[id = "amp_atk"]
    pub amp_attack: FloatParam,

    #[id = "amp_dec"]
    pub amp_decay: FloatParam,

    #[id = "amp_sus"]
    pub amp_sustain: FloatParam,

    #[id = "amp_rel"]
    pub amp_release: FloatParam,

    #[nested(array, group = "Oscillators")]
    pub oscs: [OscPluginParams; 4],

    #[nested(group = "Noise")]
    pub noise: NoisePluginParams,

    #[nested(array, group = "Filters")]
    pub filters: [FilterPluginParams; 2],

    #[nested(group = "Routing")]
    pub routing: RoutingPluginParams,

    #[nested(array, group = "Mod Envelopes")]
    pub mod_envs: [ModEnvPluginParams; NUM_MOD_ENVS],

    #[nested(array, group = "Mod Sequencers")]
    pub modseqs: [ModSeqPluginParams; NUM_MODSEQS],

    #[nested(array, group = "Master FX")]
    pub fx_slots: [Box<FxSlotPluginParams>; NUM_FX_SLOTS],

    #[id = "bus_a_en"]
    pub bus_a_enabled: BoolParam,

    #[id = "bus_a_mute"]
    pub bus_a_muted: BoolParam,

    #[id = "bus_a_lvl"]
    pub bus_a_level: FloatParam,

    #[id = "bus_a_pan"]
    pub bus_a_pan: FloatParam,

    #[nested(id_prefix = "bus_b", group = "Bus B FX")]
    pub fx_bus_b: Box<FxBusPluginParams>,

    #[nested(id_prefix = "bus_c", group = "Bus C FX")]
    pub fx_bus_c: Box<FxBusPluginParams>,

    #[id = "fx_bus_topo"]
    pub fx_bus_topology: EnumParam<FxBusTopologyParam>,

    #[nested(id_prefix = "sub", group = "Sub Bus")]
    pub sub_bus: SubBusPluginParams,

    #[nested(array, group = "Macros")]
    pub macros: [MacroPluginParams; 8],

    #[persist = "macro_names"]
    pub macro_names: Arc<Mutex<[String; 8]>>,

    #[persist = "current_preset_name"]
    pub current_preset_name: PersistedPresetField<String>,

    #[persist = "preset_dirty"]
    pub preset_dirty: PersistedPresetField<bool>,

    pub mod_curve_restored: Arc<AtomicBool>,

    #[persist = "modseq_preset_names"]
    pub modseq_preset_names: PersistedCurvePresetField<[String; NUM_MODSEQS]>,
    #[persist = "modseq_preset_dirty"]
    pub modseq_preset_dirty: PersistedCurvePresetField<[bool; NUM_MODSEQS]>,
    pub modseq_baseline_hashes: Arc<[AtomicU64; NUM_MODSEQS]>,
    pub modseq_has_baseline: Arc<[AtomicBool; NUM_MODSEQS]>,

    #[persist = "lfo_preset_names"]
    pub lfo_preset_names: PersistedCurvePresetField<[String; NUM_MODSEQS]>,
    #[persist = "lfo_preset_dirty"]
    pub lfo_preset_dirty: PersistedCurvePresetField<[bool; NUM_MODSEQS]>,
    pub lfo_baseline_hashes: Arc<[AtomicU64; NUM_MODSEQS]>,
    pub lfo_has_baseline: Arc<[AtomicBool; NUM_MODSEQS]>,

    pub preset_baseline_hash: Arc<AtomicU64>,
    pub preset_has_baseline: Arc<AtomicBool>,
    pub preset_loading: Arc<AtomicBool>,
    pub preset_load_epoch: Arc<AtomicU64>,
}

impl JishynPluginParams {
    #[inline]
    pub fn fx_bus_slots(&self, bus: usize) -> &[Box<FxSlotPluginParams>; NUM_FX_SLOTS] {
        match bus {
            0 => &self.fx_slots,
            1 => &self.fx_bus_b.slots,
            _ => &self.fx_bus_c.slots,
        }
    }

    #[inline]
    pub fn fx_bus_enabled_param(&self, bus: usize) -> &BoolParam {
        match bus {
            0 => &self.bus_a_enabled,
            1 => &self.fx_bus_b.enabled,
            _ => &self.fx_bus_c.enabled,
        }
    }

    #[inline]
    pub fn fx_bus_muted_param(&self, bus: usize) -> &BoolParam {
        match bus {
            0 => &self.bus_a_muted,
            1 => &self.fx_bus_b.muted,
            _ => &self.fx_bus_c.muted,
        }
    }

    #[inline]
    pub fn fx_bus_level_param(&self, bus: usize) -> &FloatParam {
        match bus {
            0 => &self.bus_a_level,
            1 => &self.fx_bus_b.level,
            _ => &self.fx_bus_c.level,
        }
    }

    #[inline]
    pub fn fx_bus_pan_param(&self, bus: usize) -> &FloatParam {
        match bus {
            0 => &self.bus_a_pan,
            1 => &self.fx_bus_b.pan,
            _ => &self.fx_bus_c.pan,
        }
    }

    /// Computes per-bus bitmasks of slots whose `fx_type != Off`.
    #[inline]
    pub fn fx_active_masks(&self) -> [u32; NUM_FX_BUSES] {
        let mut masks = [0u32; NUM_FX_BUSES];
        for (bus, mask) in masks.iter_mut().enumerate() {
            for (slot_idx, slot) in self.fx_bus_slots(bus).iter().enumerate() {
                if FxType::from(slot.fx_type.value()) != FxType::Off {
                    *mask |= 1u32 << (slot_idx as u32);
                }
            }
        }
        masks
    }

    /// Returns an explicit `FxRackOrder` reconciled with currently active (`fx_type != Off`) slots.
    /// Keep reads local. A host may still report Off for a newly inserted FX Unit
    /// until it processes the parameter change, so writing back would lose its position.
    pub fn reconciled_fx_rack_order(&self) -> FxRackOrder {
        let masks = self.fx_active_masks();
        let mut order = self.fx_rack_order.snapshot();
        order.reconcile_with_active_mask(masks);
        order
    }
}

#[derive(Params)]
pub struct MacroPluginParams {
    #[id = "val"]
    pub value: FloatParam,
}

impl MacroPluginParams {
    pub fn new(idx: usize) -> Self {
        Self {
            value: FloatParam::new(
                format!("Macro {}", idx + 1),
                0.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),
        }
    }
}

impl Default for JishynPluginParams {
    fn default() -> Self {
        let mod_curve_restored = Arc::new(AtomicBool::new(false));
        let modseq_has_baseline = Arc::new(Default::default());
        let lfo_has_baseline = Arc::new(Default::default());
        let preset_has_baseline = Arc::new(AtomicBool::new(false));
        Self {
            editor_state: editor::default_state(),
            scope_rate: Default::default(),
            wavetable_paths: Arc::new(Mutex::new([
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ])),
            fx_conv_ir_paths: Arc::new(Mutex::new(BTreeMap::new())),
            fx_curve_bank: Default::default(),
            fx_eq_bank: Default::default(),
            mod_matrix: PersistedArcSwap::default(),
            modseq_steps: PersistedArcSwap::default(),
            fx_collapsed_mask: PersistedArcSwap::default(),
            fx_rack_order: PersistedArcSwap(
                Arc::new(ArcSwap::from_pointee(FxRackOrder::empty_explicit())),
                Default::default(),
            ),
            master_volume_db: FloatParam::new(
                "Master Vol",
                0.0,
                FloatRange::Linear {
                    min: -24.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            dc_blocker: BoolParam::new("DC Blocker", false),
            master_limiter: BoolParam::new("Safety Limiter", false),
            modseq_swing: BoolParam::new("ModSeq Groove Swing", false),

            audio_mod_smooth: BoolParam::new("Audio Mod Smooth", true),
            hq_mode: BoolParam::new("HQ Mode", false),
            mono_legato: BoolParam::new("Mono Legato", false),

            glide_ms: FloatParam::new(
                "Glide",
                0.0,
                FloatRange::Skewed {
                    min: 0.0,
                    max: 500.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            pitch_bend_range: IntParam::new("PB Range", 2, IntRange::Linear { min: 1, max: 24 })
                .with_unit(" st"),

            mpe_enabled: BoolParam::new("MPE Enabled", false),

            mpe_pitch_bend_range: IntParam::new(
                "MPE PB Range",
                48,
                IntRange::Linear { min: 1, max: 96 },
            )
            .with_unit(" st"),

            amp_attack: env_time_param("Attack", 0.005, 0.001, 5.0),
            amp_decay: env_time_param("Decay", 0.25, 0.002, 5.0),
            amp_sustain: percentage_param("Sustain", 1.0),
            amp_release: env_time_param("Release", 0.20, 0.002, 8.0),

            oscs: [
                OscPluginParams::new(0),
                OscPluginParams::new(1),
                OscPluginParams::new(2),
                OscPluginParams::new(3),
            ],
            noise: NoisePluginParams::default(),
            filters: [FilterPluginParams::new(0), FilterPluginParams::new(1)],
            routing: RoutingPluginParams::default(),
            mod_envs: std::array::from_fn(|_| ModEnvPluginParams::default()),
            modseqs: std::array::from_fn(|_| ModSeqPluginParams::default()),
            fx_slots: std::array::from_fn(|i| Box::new(FxSlotPluginParams::new_slot(i))),
            bus_a_enabled: BoolParam::new("Bus A Enabled", true),
            bus_a_muted: BoolParam::new("Bus A Mute", false),
            bus_a_level: fx_level_param("Bus A Level"),
            bus_a_pan: bipolar_percentage_param("Bus A Pan", 0.0),
            fx_bus_b: Box::new(FxBusPluginParams::new_bus_b()),
            fx_bus_c: Box::new(FxBusPluginParams::new_bus_c()),
            fx_bus_topology: EnumParam::new("FX Bus Routing", FxBusTopologyParam::SerialAll),
            sub_bus: SubBusPluginParams::default(),
            macros: std::array::from_fn(MacroPluginParams::new),
            macro_names: Arc::new(Mutex::new(std::array::from_fn(|i| {
                format!("MACRO {}", i + 1)
            }))),
            current_preset_name: PersistedPresetField::new(
                "INIT".to_string(),
                Arc::clone(&preset_has_baseline),
            ),
            preset_dirty: PersistedPresetField::new(false, Arc::clone(&preset_has_baseline)),
            modseq_preset_names: PersistedCurvePresetField::new(
                std::array::from_fn(|_| "INIT".into()),
                &modseq_has_baseline,
                &mod_curve_restored,
            ),
            modseq_preset_dirty: PersistedCurvePresetField::new(
                [false; NUM_MODSEQS],
                &modseq_has_baseline,
                &mod_curve_restored,
            ),
            modseq_baseline_hashes: Arc::new(Default::default()),
            modseq_has_baseline,
            lfo_preset_names: PersistedCurvePresetField::new(
                std::array::from_fn(|_| "INIT".into()),
                &lfo_has_baseline,
                &mod_curve_restored,
            ),
            lfo_preset_dirty: PersistedCurvePresetField::new(
                [false; NUM_MODSEQS],
                &lfo_has_baseline,
                &mod_curve_restored,
            ),
            lfo_baseline_hashes: Arc::new(Default::default()),
            lfo_has_baseline,
            mod_curve_restored,
            preset_baseline_hash: Arc::new(AtomicU64::new(0)),
            preset_has_baseline,
            preset_loading: Arc::new(AtomicBool::new(false)),
            preset_load_epoch: Arc::new(AtomicU64::new(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_bus_topology_routes_b_to_c() {
        let topology = jishyn_dsp::FxBusTopology::default();
        assert_eq!(topology, jishyn_dsp::FxBusTopology::SerialAll);
        assert_eq!(topology.bus_a_target(), 1);
        assert_eq!(topology.bus_b_target(), 2);
        let params = JishynPluginParams::default();
        assert_eq!(
            params.fx_bus_topology.value(),
            FxBusTopologyParam::SerialAll
        );
    }
}
