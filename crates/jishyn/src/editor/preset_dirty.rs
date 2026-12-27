//! Zero-allocation preset dirty-state tracking via FNV-1a state fingerprinting.
//!
//! Stores the active session baseline hash on [`JishynPluginParams`] so closing and
//! reopening the editor still detects edits made via DAW host UI or automation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use nih_plug::prelude::{ParamPtr, Params};

use crate::JishynPluginParams;
use crate::presets::{self, ModCurvePresetKind};
use jishyn_dsp::{ModSeqStep, MsegCurve, NUM_MODSEQS};

const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
#[inline]
fn mix_u64(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(FNV_PRIME);
}
#[inline]
fn mix_f32(h: &mut u64, v: f32) {
    let bits = if v == 0.0 { 0 } else { v.to_bits() };
    mix_u64(h, bits as u64);
}

fn compute_modseq_slot_hash(mut h: u64, row: &[ModSeqStep]) -> u64 {
    for step in row {
        mix_f32(&mut h, step.start_level);
        mix_f32(&mut h, step.end_level);
        mix_f32(&mut h, step.tension);
        mix_u64(&mut h, step.shape as u64);
        mix_u64(&mut h, step.span as u64);
    }
    h
}

fn compute_lfo_slot_hash(mut h: u64, curve: &MsegCurve) -> u64 {
    mix_u64(&mut h, curve.num_nodes as u64);
    for node in &curve.nodes[..curve.num_nodes.min(curve.nodes.len())] {
        mix_f32(&mut h, node.time_x);
        mix_f32(&mut h, node.level_y);
        mix_f32(&mut h, node.tension);
    }
    h
}

impl JishynPluginParams {
    fn curve_baselines(
        &self,
        kind: ModCurvePresetKind,
    ) -> (&[AtomicBool; NUM_MODSEQS], &[AtomicU64; NUM_MODSEQS]) {
        match kind {
            ModCurvePresetKind::ModSeq => (&self.modseq_has_baseline, &self.modseq_baseline_hashes),
            ModCurvePresetKind::Lfo => (&self.lfo_has_baseline, &self.lfo_baseline_hashes),
        }
    }

    fn curve_hash(&self, slot: usize, kind: ModCurvePresetKind) -> u64 {
        let bank = self.modseq_steps.load();
        match kind {
            ModCurvePresetKind::ModSeq => compute_modseq_slot_hash(FNV_OFFSET, &bank.seqs[slot]),
            ModCurvePresetKind::Lfo => compute_lfo_slot_hash(FNV_OFFSET, &bank.msegs[slot]),
        }
    }

    pub(super) fn capture_mod_curve_baseline(
        &self,
        slot: usize,
        kind: ModCurvePresetKind,
        name: &str,
    ) {
        let (valid, hashes) = self.curve_baselines(kind);
        presets::set_persisted_mod_curve_state(self, slot, kind, name, false);
        if name != "INIT" {
            hashes[slot].store(self.curve_hash(slot, kind), Ordering::Release);
        }
        valid[slot].store(name != "INIT", Ordering::Release);
    }

    pub(super) fn clear_all_mod_curve_baselines(&self) {
        for kind in ModCurvePresetKind::ALL {
            for flag in self.curve_baselines(kind).0 {
                flag.store(false, Ordering::Release);
            }
        }
        presets::reset_persisted_mod_curve_states(self);
    }

    pub(super) fn sync_mod_curves_on_editor_open(&self) {
        self.mod_curve_restored.store(false, Ordering::Release);
        self.check_mod_curves(true);
    }

    pub(super) fn poll_mod_curve_dirty_frame(&self) -> bool {
        let restored = self.mod_curve_restored.swap(false, Ordering::AcqRel);
        self.check_mod_curves(restored) || restored
    }

    // Only seed missing baselines on open or after a host state restore.
    fn check_mod_curves(&self, seed: bool) -> bool {
        let mut changed = false;
        for kind in ModCurvePresetKind::ALL {
            let (valid, hashes) = self.curve_baselines(kind);
            if !seed && !valid.iter().any(|flag| flag.load(Ordering::Acquire)) {
                continue;
            }
            let (names, dirty) = kind.fields(self);
            let names = names.lock();
            let mut dirty = dirty.lock();
            for slot in 0..NUM_MODSEQS {
                if dirty[slot] || names[slot] == "INIT" {
                    continue;
                }
                if valid[slot].load(Ordering::Acquire) {
                    if hashes[slot].load(Ordering::Acquire) != self.curve_hash(slot, kind) {
                        dirty[slot] = true;
                        changed = true;
                    }
                } else if seed {
                    hashes[slot].store(self.curve_hash(slot, kind), Ordering::Release);
                    valid[slot].store(true, Ordering::Release);
                }
            }
        }
        changed
    }

    pub(super) fn curve_labels(&self, kind: ModCurvePresetKind) -> [String; NUM_MODSEQS] {
        std::array::from_fn(|slot| {
            let (name, dirty) = presets::read_persisted_mod_curve_state(self, slot, kind);
            presets::format_preset_display_name(&name, dirty)
        })
    }
}

pub(crate) struct PresetDirtyTracker {
    params: Arc<JishynPluginParams>,
    param_ptrs: Vec<ParamPtr>,
}

impl PresetDirtyTracker {
    pub fn new(params: Arc<JishynPluginParams>) -> Self {
        let param_ptrs = Params::param_map(params.as_ref())
            .into_iter()
            .map(|(_, ptr, _)| ptr)
            .collect();
        Self { params, param_ptrs }
    }

    pub fn compute_patch_state_hash(&self) -> u64 {
        #[inline]
        fn mix_str(h: &mut u64, s: &str) {
            mix_u64(h, s.len() as u64);
            for &b in s.as_bytes() {
                mix_u64(h, b as u64);
            }
        }

        let mut h = FNV_OFFSET;
        for &ptr in &self.param_ptrs {
            // SAFETY: `ptr` comes from `self.params.param_map()` on a live `JishynPluginParams`.
            let norm = unsafe { ptr.unmodulated_normalized_value() };
            mix_f32(&mut h, norm);
        }
        let mat = self.params.mod_matrix.snapshot();
        for slot in &mat.slots {
            mix_u64(&mut h, slot.source as u64);
            mix_u64(&mut h, slot.destination.index() as u64);
            mix_f32(&mut h, slot.depth);
            mix_u64(&mut h, slot.bipolar as u64);
            mix_u64(&mut h, slot.enabled as u64);
            mix_u64(&mut h, slot.bypassed as u64);
            mix_u64(&mut h, slot.aux_source as u64);
            mix_f32(&mut h, slot.curve);
        }
        let seqs = self.params.modseq_steps.snapshot();
        for row in &seqs.seqs {
            h = compute_modseq_slot_hash(h, row);
        }
        for curve in &seqs.msegs {
            h = compute_lfo_slot_hash(h, curve);
        }
        let curves = self.params.fx_curve_bank.load();
        let eq = self.params.fx_eq_bank.load();
        for bus in 0..jishyn_dsp::NUM_FX_BUSES {
            for slot in 0..jishyn_dsp::NUM_FX_SLOTS {
                for b in curves.bands(bus, slot) {
                    for v in [
                        b.mode as u64,
                        b.polarity as u64,
                        b.filter as u64,
                        b.enabled as u64,
                        b.solo as u64,
                        b.mute as u64,
                        b.dc as u64,
                        b.curve.floor as u64,
                    ] {
                        mix_u64(&mut h, v);
                    }
                    for v in b.values {
                        mix_u64(&mut h, v.to_bits() as u64);
                    }
                    h = compute_lfo_slot_hash(h, &b.curve.pos);
                    h = compute_lfo_slot_hash(h, &b.curve.neg);
                }
                let curve = curves.slot(bus, slot);
                mix_u64(&mut h, curve.floor as u64);
                h = compute_lfo_slot_hash(h, &curve.pos);
                h = compute_lfo_slot_hash(h, &curve.neg);
                let config = eq.slot(bus, slot);
                mix_u64(&mut h, config.phase_mode as u64);
                for b in &config.bands {
                    for v in [
                        b.used as u64,
                        b.enabled as u64,
                        b.solo as u64,
                        b.shape as u64,
                        b.slope as u64,
                        b.placement as u64,
                    ] {
                        mix_u64(&mut h, v);
                    }
                    for v in [b.freq_hz, b.gain_db, b.q] {
                        mix_f32(&mut h, v);
                    }
                }
            }
        }
        let order = self.params.reconciled_fx_rack_order();
        for lane in &order.lanes {
            for &slot in lane {
                mix_u64(&mut h, slot as u64);
            }
        }
        if let Ok(guard) = self.params.macro_names.lock() {
            for name in guard.iter() {
                mix_str(&mut h, name);
            }
        }
        if let Ok(guard) = self.params.wavetable_paths.lock() {
            for path in guard.iter() {
                mix_str(&mut h, path);
            }
        }
        h
    }

    pub fn capture_baseline(&self) {
        let hash = self.compute_patch_state_hash();
        self.params
            .preset_baseline_hash
            .store(hash, Ordering::Release);
        self.params
            .preset_has_baseline
            .store(true, Ordering::Release);
        if let Ok(mut guard) = self.params.preset_dirty.lock() {
            *guard = false;
        }
    }

    pub fn clear_baseline(&self) {
        self.params
            .preset_has_baseline
            .store(false, Ordering::Release);
        if let Ok(mut guard) = self.params.preset_dirty.lock() {
            *guard = false;
        }
    }

    /// Reconciles preset dirty state when an editor window opens:
    /// - If a session baseline already exists on [`JishynPluginParams`], compares the live state
    ///   against it so edits made while the editor was closed mark the preset dirty immediately.
    /// - Otherwise (fresh DAW session load on a clean named preset), captures the initial baseline.
    pub fn sync_on_editor_open(&self) -> (String, bool) {
        let (name, dirty) = crate::presets::read_persisted_preset_state(&self.params);
        if !dirty && name != "INIT" {
            if self.params.preset_has_baseline.load(Ordering::Acquire) {
                let _ = self.check_dirty_now();
            } else {
                self.capture_baseline();
            }
        }
        crate::presets::read_persisted_preset_state(&self.params)
    }

    pub fn check_dirty_now(&self) -> bool {
        if !self.params.preset_has_baseline.load(Ordering::Acquire) {
            return false;
        }
        let is_init = self
            .params
            .current_preset_name
            .lock()
            .map(|g| g.as_str() == "INIT")
            .unwrap_or(true);
        if is_init {
            return false;
        }
        let already_dirty = self.params.preset_dirty.lock().map(|g| *g).unwrap_or(false);
        if already_dirty {
            return false;
        }
        let baseline = self.params.preset_baseline_hash.load(Ordering::Acquire);
        if self.compute_patch_state_hash() != baseline {
            if let Ok(mut guard) = self.params.preset_dirty.lock() {
                *guard = true;
            }
            return true;
        }
        false
    }

    pub fn poll_frame(&self) -> bool {
        if !self.params.preset_has_baseline.load(Ordering::Acquire) {
            return false;
        }
        self.check_dirty_now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ModCurvePresetKind::{Lfo, ModSeq};
    use nih_plug::params::persist::PersistentField;

    #[test]
    fn legacy_state_clears_previous_curve_labels_in_place() {
        use nih_plug::prelude::{Plugin, PluginState};
        let p = JishynPluginParams::default();
        p.capture_mod_curve_baseline(0, ModSeq, "One");
        p.capture_mod_curve_baseline(7, Lfo, "Curve");
        let mut legacy = PluginState {
            version: String::new(),
            params: Default::default(),
            fields: Default::default(),
        };
        crate::JishynPlugin::filter_state(&mut legacy);
        p.deserialize_fields(&legacy.fields);
        assert!(p.poll_mod_curve_dirty_frame());
        assert_eq!(p.curve_labels(ModSeq)[0], "INIT");
        assert_eq!(p.curve_labels(Lfo)[7], "INIT");
        assert!(!p.poll_mod_curve_dirty_frame());
    }

    #[test]
    fn mod_curve_dirty_detection_tracks_named_slots_independently_and_ignores_init() {
        let mut p = JishynPluginParams::default();
        p.capture_mod_curve_baseline(0, ModSeq, "One");
        p.capture_mod_curve_baseline(1, ModSeq, "Two");
        p.capture_mod_curve_baseline(0, Lfo, "Curve");
        p.modseqs[0].rate = crate::params::percentage_param("Rate", 0.7);
        p.modseqs[0].smooth = crate::params::percentage_param("Smooth", 0.3);
        let mut bank = p.modseq_steps.snapshot();
        bank.seqs[2][0].start_level = 0.25;
        p.modseq_steps.store_value(bank);
        assert!(!p.poll_mod_curve_dirty_frame());
        assert_eq!(p.curve_labels(ModSeq)[2], "INIT");
        bank.seqs[0][31].tension = 0.42;
        p.modseq_steps.store_value(bank);
        assert!(p.poll_mod_curve_dirty_frame());
        assert!(!p.poll_mod_curve_dirty_frame());
        assert_eq!(p.curve_labels(ModSeq)[0], "One *");
        assert_eq!(p.curve_labels(ModSeq)[1], "Two");
        assert_eq!(p.curve_labels(Lfo)[0], "Curve");
        p.capture_mod_curve_baseline(0, ModSeq, "Saved");
        assert_eq!(p.curve_labels(ModSeq)[0], "Saved");
        assert!(!p.poll_mod_curve_dirty_frame());
        bank.msegs[0].nodes[0].tension = 0.33;
        p.modseq_steps.store_value(bank);
        assert!(p.poll_mod_curve_dirty_frame());
        assert_eq!(p.curve_labels(Lfo)[0], "Curve *");
        p.capture_mod_curve_baseline(0, Lfo, "INIT");
        assert!(!p.lfo_has_baseline[0].load(Ordering::Acquire));
        assert!(!p.lfo_preset_dirty.lock()[0]);
        p.clear_all_mod_curve_baselines();
        for kind in ModCurvePresetKind::ALL {
            assert!(p.curve_labels(kind).iter().all(|n| n == "INIT"));
            assert!(
                p.curve_baselines(kind)
                    .0
                    .iter()
                    .all(|v| !v.load(Ordering::Acquire))
            );
        }
    }

    #[test]
    fn mod_curve_baseline_persists_across_editor_reopen_and_invalidates_on_set_state() {
        let p = JishynPluginParams::default();
        p.capture_mod_curve_baseline(0, ModSeq, "One");
        p.capture_mod_curve_baseline(7, ModSeq, "Eight");
        p.capture_mod_curve_baseline(0, Lfo, "Curve");
        let mut bank = p.modseq_steps.snapshot();
        bank.seqs[0][0].end_level = 0.23;
        p.modseq_steps.store_value(bank);
        p.sync_mod_curves_on_editor_open();
        assert_eq!(p.curve_labels(ModSeq)[0], "One *");
        p.sync_mod_curves_on_editor_open();
        assert_eq!(p.curve_labels(ModSeq)[0], "One *");
        let restored = JishynPluginParams::default();
        restored.deserialize_fields(&p.serialize_fields());
        restored.sync_mod_curves_on_editor_open();
        assert_eq!(restored.curve_labels(ModSeq)[0], "One *");
        assert_eq!(restored.curve_labels(Lfo)[0], "Curve");
        p.modseq_preset_names
            .set(std::array::from_fn(|_| "New".into()));
        assert!(
            p.modseq_has_baseline
                .iter()
                .all(|v| !v.load(Ordering::Acquire))
        );
        assert!(p.lfo_has_baseline[0].load(Ordering::Acquire));
        p.modseq_preset_dirty.set([false; NUM_MODSEQS]);
        bank.seqs[7][0].end_level = 0.47;
        p.modseq_steps.store_value(bank);
        p.sync_mod_curves_on_editor_open();
        assert_eq!(p.curve_labels(ModSeq)[7], "New");
        assert!(!p.poll_mod_curve_dirty_frame());
        p.lfo_preset_dirty.set([false; NUM_MODSEQS]);
        assert!(!p.lfo_has_baseline[0].load(Ordering::Acquire));
    }

    #[test]
    fn preset_dirty_detection_tracks_changes_on_named_preset_only() {
        let params = Arc::new(JishynPluginParams::default());
        let tracker = PresetDirtyTracker::new(params.clone());

        // INIT never becomes dirty.
        crate::presets::set_persisted_preset_state(&params, "INIT", false);
        tracker.capture_baseline();
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[0] = "CHANGED".to_string();
        }
        assert!(!tracker.check_dirty_now());
        assert_eq!(
            crate::presets::read_persisted_preset_state(&params),
            ("INIT".to_string(), false)
        );

        // Named preset starts clean after baseline capture.
        crate::presets::set_persisted_preset_state(&params, "My Bass", false);
        tracker.capture_baseline();
        assert!(!tracker.check_dirty_now());
        assert_eq!(
            crate::presets::format_preset_display_name("My Bass", false),
            "My Bass"
        );

        // Editing mod matrix marks the named preset dirty once.
        let mut mat = params.mod_matrix.snapshot();
        mat.slots[0].depth = 0.42;
        mat.slots[0].enabled = true;
        params.mod_matrix.store_value(mat);

        assert!(tracker.check_dirty_now());
        assert!(!tracker.check_dirty_now(), "should not re-fire once dirty");
        let (name, dirty) = crate::presets::read_persisted_preset_state(&params);
        assert_eq!(name, "My Bass");
        assert!(dirty);
        assert_eq!(
            crate::presets::format_preset_display_name(&name, dirty),
            "My Bass *"
        );

        // Re-capturing baseline (e.g. Save) or resetting to INIT clears dirty.
        tracker.capture_baseline();
        assert_eq!(
            crate::presets::read_persisted_preset_state(&params),
            ("My Bass".to_string(), false)
        );
        crate::presets::set_persisted_preset_state(&params, "INIT", false);
        tracker.clear_baseline();
        assert_eq!(
            crate::presets::read_persisted_preset_state(&params),
            ("INIT".to_string(), false)
        );
    }

    #[test]
    fn baseline_persists_across_editor_reopen_and_detects_host_edits() {
        let params = Arc::new(JishynPluginParams::default());
        crate::presets::set_persisted_preset_state(&params, "Lead", false);

        // First editor session captures baseline on open.
        {
            let tracker = PresetDirtyTracker::new(params.clone());
            assert_eq!(tracker.sync_on_editor_open(), ("Lead".to_string(), false));
        }

        // Reopening without edits stays clean.
        {
            let tracker = PresetDirtyTracker::new(params.clone());
            assert_eq!(tracker.sync_on_editor_open(), ("Lead".to_string(), false));
        }

        // Host/automation edit while editor is closed.
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[1] = "AUTOMATED".to_string();
        }

        // Reopening detects the edit against the session baseline on JishynPluginParams.
        {
            let tracker = PresetDirtyTracker::new(params.clone());
            assert_eq!(tracker.sync_on_editor_open(), ("Lead".to_string(), true));
        }
    }

    #[test]
    fn in_place_host_state_restore_invalidates_stale_baseline() {
        use nih_plug::params::persist::PersistentField;

        let params = Arc::new(JishynPluginParams::default());
        crate::presets::set_persisted_preset_state(&params, "Preset A", false);
        let tracker = PresetDirtyTracker::new(params.clone());
        assert_eq!(
            tracker.sync_on_editor_open(),
            ("Preset A".to_string(), false)
        );
        assert!(params.preset_has_baseline.load(Ordering::Acquire));

        // Simulate in-place DAW setState restoring a different clean preset ("Preset B").
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[0] = "PRESET B MACRO".to_string();
        }
        params.current_preset_name.set("Preset B".to_string());
        params.preset_dirty.set(false);

        assert!(!params.preset_has_baseline.load(Ordering::Acquire));
        assert!(
            !tracker.check_dirty_now(),
            "stale Preset A baseline must not falsely mark Preset B dirty"
        );

        // Reopening captures Preset B's baseline cleanly; subsequent edits mark Preset B dirty.
        let reopened = PresetDirtyTracker::new(params.clone());
        assert_eq!(
            reopened.sync_on_editor_open(),
            ("Preset B".to_string(), false)
        );
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[0] = "EDITED B".to_string();
        }
        assert!(reopened.check_dirty_now());
        assert_eq!(
            crate::presets::read_persisted_preset_state(&params),
            ("Preset B".to_string(), true)
        );
    }
}
