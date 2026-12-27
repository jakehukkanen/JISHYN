//! `jishyn`: Zero-allocation 64-voice polyphonic wavetable synthesizer (VST3 + CLAP).

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use jishyn_dsp::{
    ConvolutionBank, EngineMode, FxBusParams, FxEngineSwapQueue, FxRackOrder, FxType,
    ImpulsePrepKey, NUM_FX_BUSES, NUM_FX_SLOTS, PolyMode, PreparedImpulse, RawImpulse, SynthEngine,
    SynthParams, Wavetable, WavetableBank,
};
use nih_plug::prelude::*;

pub mod editor;
mod params;
pub mod presets;

pub use params::*;

/// Plugin-owned `unpark()`-woken background thread for lazy wait-free FX engine provisioning
/// and garbage draining (including headless DAW automation / `pluginval` fuzzing).
/// Prefer this over `context.execute_background(...)` from `process()`, because `nih-plug`'s
/// shared `WorkerThread::drop` races with `Wrapper::destroy()` under `clap-validator` (`SendError`).
struct FxProvisionWorker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl FxProvisionWorker {
    fn spawn(
        params: Arc<JishynPluginParams>,
        swap_queue: Arc<FxEngineSwapQueue>,
        conv_bank: Arc<ConvolutionBank>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let handle = std::thread::Builder::new()
            .name("jishyn-fx-prov".to_string())
            .spawn(move || {
                let total_slots = NUM_FX_BUSES * NUM_FX_SLOTS;
                let mut raw_cache: HashMap<String, Arc<RawImpulse>> = HashMap::new();
                let mut prepared: Vec<Option<(String, ImpulsePrepKey)>> = vec![None; total_slots];

                while !stop_bg.load(Ordering::Acquire) {
                    let masks = swap_queue.take_provision_masks();
                    let mut did_work = false;
                    for (bus, &mask) in masks.iter().enumerate() {
                        if mask == 0 {
                            continue;
                        }
                        did_work = true;
                        let slots = params.fx_bus_slots(bus);
                        for (slot, slot_params) in slots.iter().enumerate() {
                            if ((mask >> (slot as u32)) & 1) != 0 {
                                let fx_type = FxType::from(slot_params.fx_type.value());
                                let stack = slot_params.stack.value().clamp(1, 4) as usize;
                                swap_queue.provision_slot(bus, slot, fx_type, stack);
                            }
                        }
                    }
                    swap_queue.drain_garbage();

                    // Sync active Convolution slots (loads/caches raw WAVs, re-prepares on
                    // SIZE/DECAY/REV/NORM/sample-rate changes, and drains retired Arcs off-RT).
                    let _ = conv_bank.take_sync_request();
                    let sr = swap_queue.sample_rate();
                    let mut has_active_conv = false;
                    let ir_paths_snapshot = params
                        .fx_conv_ir_paths
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();

                    for bus in 0..NUM_FX_BUSES {
                        let slots = params.fx_bus_slots(bus);
                        for (slot, slot_params) in slots.iter().enumerate() {
                            let flat = bus * NUM_FX_SLOTS + slot;
                            let fx_type = FxType::from(slot_params.fx_type.value());
                            if fx_type != FxType::Convolution {
                                if prepared[flat].is_some()
                                    && conv_bank.set_slot_impulse(flat, None)
                                {
                                    prepared[flat] = None;
                                    did_work = true;
                                }
                                continue;
                            }
                            has_active_conv = true;
                            let key = conv_slot_key(bus, slot);
                            let path_str = ir_paths_snapshot
                                .get(&key)
                                .map(String::as_str)
                                .unwrap_or("")
                                .trim();
                            if path_str.is_empty() {
                                if prepared[flat].is_some()
                                    && conv_bank.set_slot_impulse(flat, None)
                                {
                                    prepared[flat] = None;
                                    did_work = true;
                                }
                                continue;
                            }
                            let size_norm = slot_params.p1.value();
                            let decay_norm = slot_params.p2.value();
                            let reverse = slot_params.conv_reverse.value();
                            let normalize = slot_params.conv_normalize.value();
                            let prep_key =
                                ImpulsePrepKey::new(size_norm, decay_norm, reverse, normalize, sr);
                            let already_matches = prepared[flat]
                                .as_ref()
                                .is_some_and(|(p, k)| p == path_str && *k == prep_key);
                            if already_matches {
                                continue;
                            }

                            did_work = true;
                            let raw_opt = if let Some(cached) = raw_cache.get(path_str) {
                                Some(Arc::clone(cached))
                            } else if let Some(resolved) = presets::resolve_impulse_path(path_str) {
                                match RawImpulse::load_wav(&resolved) {
                                    Ok(raw) => {
                                        if raw_cache.len() >= 64 {
                                            raw_cache.clear();
                                        }
                                        let arc = Arc::new(raw);
                                        raw_cache.insert(path_str.to_string(), Arc::clone(&arc));
                                        Some(arc)
                                    }
                                    Err(_) => None,
                                }
                            } else {
                                None
                            };

                            if let Some(raw) = raw_opt {
                                let ir = PreparedImpulse::prepare(
                                    &raw, sr, size_norm, decay_norm, reverse, normalize,
                                );
                                if conv_bank.set_slot_impulse(flat, Some(Arc::new(ir))) {
                                    prepared[flat] = Some((path_str.to_string(), prep_key));
                                }
                            } else if conv_bank.set_slot_impulse(flat, None) {
                                prepared[flat] = Some((path_str.to_string(), prep_key));
                            }
                        }
                    }
                    conv_bank.drain_garbage();

                    if !did_work
                        && !conv_bank.has_sync_request()
                        && !stop_bg.load(Ordering::Acquire)
                    {
                        if has_active_conv {
                            std::thread::park_timeout(Duration::from_millis(25));
                        } else {
                            std::thread::park();
                        }
                    }
                }
            })
            .ok();
        Self { stop, handle }
    }

    #[inline]
    fn wake(&self) {
        if let Some(ref handle) = self.handle {
            handle.thread().unpark();
        }
    }
}

impl Drop for FxProvisionWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresetTransition {
    Steady,
    FadingOut { pos: usize, len: usize },
    FadingIn { pos: usize, len: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleTransitionAction {
    Continue {
        is_fading_out: bool,
        refresh_tables: bool,
    },
    HoldSilence,
}

pub struct JishynPlugin {
    params: Arc<JishynPluginParams>,
    engine: Box<SynthEngine>,
    wavetable_bank: Arc<WavetableBank>,
    pdc: jishyn_dsp::PdcDebouncer,
    sample_rate: f32,
    scratch_params: Box<SynthParams>,
    staging_params: Box<SynthParams>,
    provision_worker: Option<FxProvisionWorker>,
    last_preset_load_epoch: u64,
    preset_fade_samples: usize,
    preset_transition: PresetTransition,
    last_wt_choices: [WavetableChoice; 4],
}

impl Default for JishynPlugin {
    fn default() -> Self {
        let params = Arc::new(JishynPluginParams::default());
        let last_wt_choices = [
            params.oscs[0].wt_select.value(),
            params.oscs[1].wt_select.value(),
            params.oscs[2].wt_select.value(),
            params.oscs[3].wt_select.value(),
        ];
        Self {
            params,
            engine: Box::new(SynthEngine::new(44100.0)),
            wavetable_bank: Arc::new(WavetableBank::new()),
            pdc: Default::default(),
            sample_rate: 44_100.0,
            scratch_params: Box::new(SynthParams::default()),
            staging_params: Box::new(SynthParams::default()),
            provision_worker: None,
            last_preset_load_epoch: 0,
            preset_fade_samples: 132, // ~3 ms at 44.1 kHz
            preset_transition: PresetTransition::Steady,
            last_wt_choices,
        }
    }
}

impl JishynPlugin {
    #[inline]
    fn read_wt_choices(&self) -> [WavetableChoice; 4] {
        [
            self.params.oscs[0].wt_select.value(),
            self.params.oscs[1].wt_select.value(),
            self.params.oscs[2].wt_select.value(),
            self.params.oscs[3].wt_select.value(),
        ]
    }

    #[inline]
    fn refresh_wt_choices(&mut self) {
        self.last_wt_choices = self.read_wt_choices();
    }

    /// Populates `staging_params` and swaps it into `scratch_params` only if no preset commit
    /// started or completed mid-snapshot (wait-free seqlock), returning the exact snapshotted epoch.
    fn populate_scratch_params_if_consistent(&mut self, tempo_bpm: f32) -> Option<u64> {
        let epoch_before = self.params.preset_load_epoch.load(Ordering::Acquire);
        if self.params.preset_loading.load(Ordering::Acquire) {
            return None;
        }
        let next_choices = self.read_wt_choices();
        Self::populate_synth_params_into(&self.params, &mut self.staging_params, tempo_bpm);
        let curves = nih_plug::util::permit_alloc(|| self.params.fx_curve_bank.load());
        let eq = nih_plug::util::permit_alloc(|| self.params.fx_eq_bank.load());
        std::sync::atomic::fence(Ordering::Acquire);
        if self.params.preset_loading.load(Ordering::Acquire)
            || self.params.preset_load_epoch.load(Ordering::Acquire) != epoch_before
        {
            return None;
        }
        std::mem::swap(&mut self.scratch_params, &mut self.staging_params);
        self.engine
            .load_curve_bank(&curves, &mut self.scratch_params);
        self.engine.load_eq_bank(&eq, &mut self.scratch_params);
        self.last_wt_choices = next_choices;
        Some(epoch_before)
    }

    /// Block-entry transition state sync: freezes `scratch_params` during `preset_loading` or
    /// `FadingOut`, and starts/reverses fade-out when `preset_load_epoch` advances.
    #[inline]
    fn begin_process_block_transition(&mut self, tempo_bpm: f32) {
        let loading = self.params.preset_loading.load(Ordering::Acquire);
        let epoch = self.params.preset_load_epoch.load(Ordering::Acquire);
        if !loading && epoch != self.last_preset_load_epoch {
            match self.preset_transition {
                PresetTransition::Steady => {
                    self.preset_transition = PresetTransition::FadingOut {
                        pos: 0,
                        len: self.preset_fade_samples,
                    };
                }
                PresetTransition::FadingIn { pos, len } => {
                    // Rapid back-to-back preset switch: reverse smoothly from current fade-in gain.
                    let start_pos = len.saturating_sub(pos);
                    self.preset_transition = PresetTransition::FadingOut {
                        pos: start_pos,
                        len,
                    };
                }
                PresetTransition::FadingOut { .. } => {}
            }
        }

        let is_fading_out = matches!(self.preset_transition, PresetTransition::FadingOut { .. });
        if !loading && !is_fading_out {
            let _ = self.populate_scratch_params_if_consistent(tempo_bpm);
        }
    }

    /// Per-sample transition boundary handler: at zero gain (`FadingOut` completion), performs
    /// `engine.reset()`, loads the complete new preset snapshot, updates `applied_epoch` to
    /// re-enable FX swap draining, and enters `FadingIn`.
    #[inline]
    fn advance_sample_transition(&mut self, tempo_bpm: f32) -> SampleTransitionAction {
        if let PresetTransition::FadingOut { pos, len } = self.preset_transition {
            if pos >= len {
                if !self.params.preset_loading.load(Ordering::Acquire) {
                    if let Some(epoch) = self.populate_scratch_params_if_consistent(tempo_bpm) {
                        self.last_preset_load_epoch = epoch;
                        self.engine.reset();
                        self.engine.fx_swap_queue().set_applied_epoch(epoch);
                        self.engine.convolution_bank_ref().request_sync();
                        self.preset_transition = PresetTransition::FadingIn {
                            pos: 0,
                            len: self.preset_fade_samples,
                        };
                        return SampleTransitionAction::Continue {
                            is_fading_out: false,
                            refresh_tables: true,
                        };
                    }
                }
                // Another preset commit is actively in progress at zero gain: hold silence safely.
                return SampleTransitionAction::HoldSilence;
            }
            return SampleTransitionAction::Continue {
                is_fading_out: true,
                refresh_tables: false,
            };
        }
        SampleTransitionAction::Continue {
            is_fading_out: false,
            refresh_tables: false,
        }
    }

    #[inline]
    fn apply_transition_fade(&mut self, l: &mut f32, r: &mut f32) {
        match &mut self.preset_transition {
            PresetTransition::Steady => {}
            PresetTransition::FadingOut { pos, len } => {
                let denom = (*len).max(1) as f32;
                let gain = (1.0 - (*pos as f32 / denom)).clamp(0.0, 1.0);
                *l *= gain;
                *r *= gain;
                *pos += 1;
            }
            PresetTransition::FadingIn { pos, len } => {
                let denom = (*len).max(1) as f32;
                let gain = ((*pos + 1) as f32 / denom).clamp(0.0, 1.0);
                *l *= gain;
                *r *= gain;
                *pos += 1;
                if *pos >= *len {
                    self.preset_transition = PresetTransition::Steady;
                }
            }
        }
    }

    #[inline]
    fn load_custom_table_guards(&self) -> [Option<arc_swap::Guard<Arc<Wavetable>>>; 4] {
        std::array::from_fn(|i| {
            if self.last_wt_choices[i].factory_preset().is_none() {
                Some(nih_plug::util::permit_alloc(|| {
                    self.wavetable_bank.osc_tables[i].load()
                }))
            } else {
                None
            }
        })
    }
    fn rack_latency(&self) -> u32 {
        let sp = &self.scratch_params;
        sp.fx_rack_order.latency_samples(
            [&sp.fx_bus_a, &sp.fx_bus_b, &sp.fx_bus_c],
            sp.fx_bus_topology,
            self.sample_rate,
        )
    }

    fn populate_scratch_params(&mut self, tempo_bpm: f32) {
        Self::populate_synth_params_into(&self.params, &mut self.scratch_params, tempo_bpm);
        self.engine.load_curve_bank(
            &nih_plug::util::permit_alloc(|| self.params.fx_curve_bank.load()),
            &mut self.scratch_params,
        );
        self.engine.load_eq_bank(
            &nih_plug::util::permit_alloc(|| self.params.fx_eq_bank.load()),
            &mut self.scratch_params,
        );
    }

    fn populate_synth_params_into(
        params: &JishynPluginParams,
        sp: &mut SynthParams,
        tempo_bpm: f32,
    ) {
        let mod_matrix = nih_plug::util::permit_alloc(|| params.mod_matrix.snapshot());
        let modseq_steps = nih_plug::util::permit_alloc(|| params.modseq_steps.snapshot());
        let mut fx_rack_order = nih_plug::util::permit_alloc(|| params.fx_rack_order.snapshot());
        let active_masks = params.fx_active_masks();
        if !fx_rack_order.explicit || order_masks(&fx_rack_order) != active_masks {
            fx_rack_order.reconcile_with_active_mask(active_masks);
        }

        sp.master_gain = util::db_to_gain(params.master_volume_db.value());
        sp.audio_mod_smooth = params.audio_mod_smooth.value();
        sp.engine_mode = if params.hq_mode.value() {
            EngineMode::Hq
        } else {
            EngineMode::Vintage2007
        };
        sp.poly_mode = if params.mono_legato.value() {
            PolyMode::MonoLegato
        } else {
            PolyMode::Poly
        };
        sp.glide_ms = params.glide_ms.value();
        sp.pitch_bend_range = params.pitch_bend_range.value() as f32;
        sp.mpe_enabled = params.mpe_enabled.value();
        sp.mpe_pitch_bend_range = params.mpe_pitch_bend_range.value() as f32;
        sp.amp_attack_s = params.amp_attack.value();
        sp.amp_decay_s = params.amp_decay.value();
        sp.amp_sustain = params.amp_sustain.value();
        sp.amp_release_s = params.amp_release.value();
        for i in 0..4 {
            sp.oscs[i] = params.oscs[i].to_dsp();
        }
        sp.noise = params.noise.to_dsp();
        sp.filters[0] = params.filters[0].to_dsp();
        sp.filters[1] = params.filters[1].to_dsp();
        sp.routing = params.routing.to_dsp();
        for i in 0..jishyn_dsp::NUM_MOD_ENVS {
            sp.mod_envs[i] = params.mod_envs[i].to_dsp();
        }
        let swing = params.modseq_swing.value();
        for i in 0..jishyn_dsp::NUM_MODSEQS {
            sp.modseqs[i] = params.modseqs[i].to_dsp(swing);
        }
        sp.modseq_steps = modseq_steps;
        sp.mod_matrix = mod_matrix;
        for i in 0..8 {
            sp.macros[i] = params.macros[i].value.value();
        }
        populate_fx_bus(
            &mut sp.fx_bus_a,
            &params.fx_slots,
            params.bus_a_enabled.value(),
            params.bus_a_muted.value(),
            params.bus_a_level.value(),
            params.bus_a_pan.value(),
        );
        populate_fx_bus(
            &mut sp.fx_bus_b,
            &params.fx_bus_b.slots,
            params.fx_bus_b.enabled.value(),
            params.fx_bus_b.muted.value(),
            params.fx_bus_b.level.value(),
            params.fx_bus_b.pan.value(),
        );
        populate_fx_bus(
            &mut sp.fx_bus_c,
            &params.fx_bus_c.slots,
            params.fx_bus_c.enabled.value(),
            params.fx_bus_c.muted.value(),
            params.fx_bus_c.level.value(),
            params.fx_bus_c.pan.value(),
        );
        sp.fx_bus_topology = params.fx_bus_topology.value().into();
        sp.fx_rack_order = fx_rack_order;
        sp.sub_bus = params.sub_bus.to_dsp();
        sp.tempo_bpm = tempo_bpm;
        sp.dc_blocker = params.dc_blocker.value();
        sp.master_limiter = params.master_limiter.value();
    }

    fn reload_persisted_wavetables(&self) {
        let paths = {
            let guard = self.params.wavetable_paths.lock().unwrap();
            guard.clone()
        };
        for (idx, path_str) in paths.into_iter().enumerate() {
            if !path_str.is_empty()
                && self.params.oscs[idx].wt_select.value() == WavetableChoice::Custom
            {
                let bank = self.wavetable_bank.clone();
                std::thread::spawn(move || {
                    if let Some(resolved) = crate::presets::resolve_wavetable_path(&path_str) {
                        if let Ok(wt) = crate::presets::load_wavetable_cached(&resolved) {
                            bank.swap_custom(idx, wt);
                        }
                    }
                });
            }
        }
    }
}

impl Plugin for JishynPlugin {
    const NAME: &'static str = "JISHYN";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.params.editor_state.clone(),
            self.wavetable_bank.clone(),
            self.engine.telemetry(),
            self.engine.fx_swap_queue(),
            self.engine.convolution_bank(),
        )
    }

    fn filter_state(state: &mut PluginState) {
        // Missing fields otherwise retain the previous instance state on in-place restores.
        for prefix in ["modseq", "lfo"] {
            state
                .fields
                .entry(format!("{prefix}_preset_names"))
                .or_insert_with(|| {
                    serde_json::to_string(&["INIT"; jishyn_dsp::NUM_MODSEQS]).unwrap()
                });
            state
                .fields
                .entry(format!("{prefix}_preset_dirty"))
                .or_insert_with(|| {
                    serde_json::to_string(&[false; jishyn_dsp::NUM_MODSEQS]).unwrap()
                });
        }
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.engine.set_sample_rate(buffer_config.sample_rate);
        self.engine.reset();
        self.preset_fade_samples = (buffer_config.sample_rate * 0.003).round().max(1.0) as usize;
        self.last_preset_load_epoch = self.params.preset_load_epoch.load(Ordering::Acquire);
        self.engine
            .fx_swap_queue()
            .set_applied_epoch(self.last_preset_load_epoch);
        self.preset_transition = PresetTransition::Steady;
        self.params
            .fx_rack_order
            .store_value(self.params.reconciled_fx_rack_order());
        self.populate_scratch_params(120.0);
        self.sample_rate = buffer_config.sample_rate;
        self.params.scope_rate.set(buffer_config.sample_rate);
        let latency = self.rack_latency();
        context.set_latency_samples(latency);
        self.pdc.reset_reported(self.sample_rate, latency);
        self.refresh_wt_choices();
        self.engine.prepare_fx_for_params(&self.scratch_params);
        self.reload_persisted_wavetables();
        let worker = self.provision_worker.get_or_insert_with(|| {
            FxProvisionWorker::spawn(
                self.params.clone(),
                self.engine.fx_swap_queue(),
                self.engine.convolution_bank(),
            )
        });
        worker.wake();
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.preset_transition = PresetTransition::Steady;
        self.engine
            .fx_swap_queue()
            .set_applied_epoch(self.last_preset_load_epoch);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        if num_samples == 0 {
            return ProcessStatus::Normal;
        }

        let tempo_bpm = context.transport().tempo.unwrap_or(120.0) as f32;
        self.begin_process_block_transition(tempo_bpm);
        let target = self.rack_latency();
        if let Some(latency) = self.pdc.update_block(target, num_samples as u32) {
            context.set_latency_samples(latency);
        }

        let mut guards = self.load_custom_table_guards();

        let channels = buffer.as_slice();
        if channels.len() < 2 {
            return ProcessStatus::Normal;
        }
        let (left_slice, right_rest) = channels.split_at_mut(1);
        let left = &mut left_slice[0][..num_samples];
        let right = &mut right_rest[0][..num_samples];

        let mut next_event = context.next_event();
        for sample_idx in 0..num_samples {
            let is_fading_out = match self.advance_sample_transition(tempo_bpm) {
                SampleTransitionAction::HoldSilence => {
                    left[sample_idx] = 0.0;
                    right[sample_idx] = 0.0;
                    continue;
                }
                SampleTransitionAction::Continue {
                    is_fading_out,
                    refresh_tables,
                } => {
                    if refresh_tables {
                        guards = self.load_custom_table_guards();
                    }
                    is_fading_out
                }
            };
            while let Some(event) = next_event {
                if event.timing() as usize > sample_idx {
                    break;
                }

                match event {
                    NoteEvent::NoteOn {
                        channel,
                        note,
                        velocity,
                        voice_id,
                        ..
                    } => {
                        if !is_fading_out {
                            self.engine.note_on(
                                channel,
                                note,
                                velocity,
                                voice_id,
                                &self.scratch_params,
                            );
                        }
                    }
                    NoteEvent::NoteOff {
                        channel,
                        note,
                        voice_id,
                        ..
                    } => {
                        self.engine
                            .note_off(channel, note, voice_id, &self.scratch_params);
                    }
                    NoteEvent::Choke {
                        channel,
                        note,
                        voice_id,
                        ..
                    } => {
                        self.engine.choke(channel, note, voice_id);
                    }
                    NoteEvent::MidiPitchBend { channel, value, .. } => {
                        self.engine
                            .set_pitch_bend_ch(channel, value, &self.scratch_params);
                    }
                    NoteEvent::MidiCC {
                        channel, cc, value, ..
                    } => {
                        if cc == 1 {
                            if !self.scratch_params.mpe_enabled || channel == 0 {
                                self.engine.set_mod_wheel(value);
                            }
                        } else if cc == 74 {
                            self.engine
                                .set_slide_ch(channel, value, &self.scratch_params);
                        } else if cc == 120 && value >= 0.0 {
                            self.engine.all_sound_off();
                        } else if cc == 123 && value >= 0.0 {
                            self.engine.all_notes_off();
                        }
                    }
                    NoteEvent::MidiChannelPressure {
                        channel, pressure, ..
                    } => {
                        self.engine
                            .set_aftertouch_ch(channel, pressure, &self.scratch_params);
                    }
                    NoteEvent::PolyPressure {
                        voice_id,
                        channel,
                        note,
                        pressure,
                        ..
                    } => {
                        self.engine
                            .set_poly_pressure(channel, note, voice_id, pressure);
                    }
                    NoteEvent::PolyTuning {
                        voice_id,
                        channel,
                        note,
                        tuning,
                        ..
                    } => {
                        self.engine.set_poly_tuning(channel, note, voice_id, tuning);
                    }
                    NoteEvent::PolyBrightness {
                        voice_id,
                        channel,
                        note,
                        brightness,
                        ..
                    } => {
                        self.engine
                            .set_poly_brightness(channel, note, voice_id, brightness);
                    }
                    _ => {}
                }

                next_event = context.next_event();
            }

            let tables: [&Wavetable; 4] =
                std::array::from_fn(|i| match self.last_wt_choices[i].factory_preset() {
                    Some(p) => self.wavetable_bank.factory_table(p),
                    None => guards[i].as_deref().unwrap(),
                });
            let (mut l, mut r) = self
                .engine
                .process_sample_with_tables(&self.scratch_params, tables);
            self.apply_transition_fade(&mut l, &mut r);

            left[sample_idx] = l;
            right[sample_idx] = r;
        }

        // Wake dedicated provisioning thread for any slot whose type/stack changed via host automation
        // or whenever a Convolution IR load/sync was requested from UI/preset load.
        if self.engine.fx_swap_queue().has_pending_provision()
            || self.engine.convolution_bank_ref().has_sync_request()
        {
            if let Some(ref worker) = self.provision_worker {
                worker.wake();
            }
        }

        ProcessStatus::Normal
    }
}

#[inline]
fn order_masks(order: &FxRackOrder) -> [u32; NUM_FX_BUSES] {
    let mut masks = [0u32; NUM_FX_BUSES];
    for (b, mask) in masks.iter_mut().enumerate() {
        for &slot in order.active_slots(b) {
            if (slot as usize) < NUM_FX_SLOTS {
                *mask |= 1u32 << (slot as u32);
            }
        }
    }
    masks
}

#[inline]
fn populate_fx_bus(
    dst: &mut FxBusParams,
    slots: &[Box<FxSlotPluginParams>; NUM_FX_SLOTS],
    enabled: bool,
    muted: bool,
    level: f32,
    pan: f32,
) {
    dst.enabled = enabled;
    dst.muted = muted;
    dst.level = level;
    dst.pan = pan;
    for (d, s) in dst.slots.iter_mut().zip(slots.iter()) {
        *d = s.to_dsp();
    }
}

impl ClapPlugin for JishynPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.jishyn";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("16-voice polyphonic wavetable synthesizer with 4 oscillators and cross-PM");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JishynPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JH_JishynSynth01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(JishynPlugin);
nih_export_vst3!(JishynPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JishynPluginParams::default();
        let param_map = params.param_map();
        let unique_ids: HashSet<&str> = param_map.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(
            param_map.len(),
            unique_ids.len(),
            "Duplicate plugin parameter IDs detected in JishynPluginParams"
        );
    }

    #[test]
    fn single_vizia_timer_and_fast_state_and_idle_processing() {
        use std::time::{Duration, Instant};

        // Boxing SynthEngine keeps JishynPlugin compact on the host stack during init/state save.
        assert!(std::mem::size_of::<JishynPlugin>() <= 256);

        let start_init = Instant::now();
        let mut plugin = JishynPlugin::default();
        let max_init = if cfg!(debug_assertions) {
            Duration::from_secs(5)
        } else {
            Duration::from_secs(2)
        };
        assert!(
            start_init.elapsed() < max_init,
            "JishynPlugin::default() took too long: {:?}",
            start_init.elapsed()
        );

        // Verify persisted custom state (`mod_matrix`, `modseq_steps`) round-trips quickly via nih-plug.
        let start_state = Instant::now();
        let serialized = plugin.params.serialize_fields();
        assert!(serialized.contains_key("mod_matrix"));
        assert!(serialized.contains_key("modseq_steps"));

        let restored = JishynPluginParams::default();
        restored.deserialize_fields(&serialized);
        let reserialized = restored.serialize_fields();
        assert_eq!(reserialized.get("mod_matrix"), serialized.get("mod_matrix"));
        assert_eq!(
            reserialized.get("modseq_steps"),
            serialized.get("modseq_steps")
        );
        assert!(
            start_state.elapsed() < Duration::from_secs(1),
            "Plugin state serialize/deserialize round-trip took too long: {:?}",
            start_state.elapsed()
        );

        // Verify idle processing with default FX slots and active-patch FX slots produces silence quickly.
        let default_params = jishyn_dsp::SynthParams::default();
        let mut patch_fx_params = jishyn_dsp::SynthParams::default();
        for (slot_idx, slot) in patch_fx_params.fx_bus_a.slots.iter_mut().enumerate() {
            *slot = jishyn_dsp::fx::FxSlotParams::init_patch_slot(slot_idx);
        }
        for (slot_idx, slot) in patch_fx_params.fx_bus_b.slots.iter_mut().enumerate() {
            *slot = jishyn_dsp::fx::FxSlotParams::init_patch_slot(slot_idx);
        }

        let start_idle = Instant::now();
        for _ in 0..4096 {
            let (l, r) = plugin
                .engine
                .process_sample(&default_params, &plugin.wavetable_bank);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
        }
        for _ in 0..4096 {
            let (l, r) = plugin
                .engine
                .process_sample(&patch_fx_params, &plugin.wavetable_bank);
            assert!(l.abs() < 1e-6 && r.abs() < 1e-6);
        }
        assert!(
            start_idle.elapsed() < Duration::from_secs(1),
            "Idle DSP processing took too long: {:?}",
            start_idle.elapsed()
        );
    }

    #[test]
    fn theme_css_parses_cleanly() {
        let css = jishyn_ui::theme::BASE_THEME_CSS;
        assert!(
            !css.contains(":focus-within"),
            "Vizia's CSS parser does not support :focus-within"
        );
    }

    #[test]
    fn patch_json_roundtrip_captures_all_fields() {
        let params = Arc::new(JishynPluginParams::default());
        {
            let mut guard = params.macro_names.lock().unwrap();
            guard[0] = "WOBBLE".to_string();
        }
        let mut mat = params.mod_matrix.snapshot();
        mat.slots[0] = jishyn_dsp::ModSlot {
            source: jishyn_dsp::ModMatrixSource::Macro1,
            destination: jishyn_dsp::ModDestination::Filter1Cutoff,
            depth: 0.65,
            bipolar: true,
            enabled: true,
            bypassed: false,
            aux_source: jishyn_dsp::ModMatrixSource::ModWheel,
            curve: 0.35,
        };
        params.mod_matrix.store_value(mat);

        let patch = crate::presets::JishynPatch::capture("Test Patch", &params);
        let json = serde_json::to_string(&patch).unwrap();
        let decoded: crate::presets::JishynPatch = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.version, crate::presets::CURRENT_PATCH_VERSION);
        assert_eq!(decoded.name, "Test Patch");
        assert_eq!(decoded.macro_names[0], "WOBBLE");
        assert!(decoded.plain_params.contains_key("glide_ms"));
        assert!(decoded.enum_names.contains_key("fx_type_1"));
        assert_eq!(
            decoded.mod_matrix.slots[0].aux_source,
            jishyn_dsp::ModMatrixSource::ModWheel
        );
        assert!((decoded.mod_matrix.slots[0].curve - 0.35).abs() < 1e-6);
        assert!(decoded.params.contains_key("dc_blocker"));
        assert!(decoded.params.contains_key("master_limiter"));
        assert!(decoded.params.contains_key("bus_a_lvl"));
        assert!(decoded.params.contains_key("bus_b_lvl"));
        assert!(decoded.params.contains_key("bus_b_fx_en_1"));
        assert!(decoded.params.contains_key("sub_en"));
        assert!(decoded.params.contains_key("sub_cutoff"));
        assert!(decoded.params.contains_key("sub_drive"));
        assert!(decoded.params.contains_key("sub_lvl"));
        assert!(decoded.params.contains_key("fx_p5_1"));
        assert!(decoded.params.contains_key("fx_flt_m_1"));
        assert!(decoded.params.contains_key("fx_diop_s_1"));
        assert!(decoded.params.contains_key("fx_tr_flt_1"));
        assert!(decoded.params.contains_key("fx_util_inv_l_1"));
        assert!(decoded.params.contains_key("fx_util_inv_r_1"));
        assert!(decoded.params.contains_key("fx_lim_tp_1"));
        assert!(decoded.params.contains_key("f1_out_bus"));
        assert!(decoded.params.contains_key("f2_out_bus"));
        assert!(decoded.params.contains_key("fx_bus_topo"));
        assert!(decoded.params.contains_key("mpe_en"));
        assert!(decoded.params.contains_key("mpe_pb"));
        assert!(decoded.params.contains_key("pitch_mode_1"));
        assert!(decoded.params.contains_key("ratio_1"));
        assert!(decoded.params.contains_key("hz_offset_1"));

        // Verify DSP SymmetricalSkewed Hz offset mapping matches nih-plug FloatParam range
        for step in 0..=10 {
            let norm = step as f32 / 10.0;
            let param_hz = params.oscs[0].hz_offset.preview_plain(norm);
            let dsp_hz = jishyn_dsp::osc_hz_offset_from_norm(norm);
            assert!(
                (param_hz - dsp_hz).abs() < 1e-2,
                "hz_offset mismatch at norm={norm}: param={param_hz}, dsp={dsp_hz}"
            );
        }
    }

    #[test]
    fn fx_provision_worker_provisions_slots_and_drops_cleanly_under_rapid_teardown() {
        let bank = WavetableBank::new();
        for _ in 0..20 {
            let mut params = JishynPluginParams::default();
            params.fx_slots[0].fx_type = EnumParam::new("FX 1 Type", FxTypeParam::Chorus);
            params.fx_slots[0].stack =
                IntParam::new("FX 1 Stack", 2, IntRange::Linear { min: 1, max: 4 });
            let params = Arc::new(params);

            let mut engine = SynthEngine::new(48_000.0);
            let swap_queue = engine.fx_swap_queue();

            let mut sp = SynthParams::default();
            sp.fx_bus_a.slots[0].fx_type = FxType::Chorus;
            sp.fx_bus_a.slots[0].stack = 2;

            // Audio thread detects Off != Chorus(stack=2) and marks Bus A Slot 0 for provisioning.
            // Assert before spawning the worker so its startup poll cannot race this check.
            let _ = engine.process_sample(&sp, &bank);
            assert!(
                swap_queue.has_pending_provision(),
                "Audio thread should request provisioning for unprovisioned Chorus slot"
            );

            // Spawn worker, wake it, and wait for it to claim the pending provision mask.
            let conv_bank = Arc::new(ConvolutionBank::new(NUM_FX_BUSES * NUM_FX_SLOTS));
            let worker = FxProvisionWorker::spawn(params.clone(), swap_queue.clone(), conv_bank);
            worker.wake();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while swap_queue.has_pending_provision() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "FxProvisionWorker timed out draining pending provision mask"
                );
                worker.wake();
                std::thread::yield_now();
            }

            // Drop joins the worker thread, guaranteeing `provision_slot(Chorus, stack=2)` has
            // finished pushing to `cmd_ring` and that no background thread can clear the mask
            // during the subsequent audio-thread verification.
            drop(worker);

            // Audio thread drains `cmd_ring`, installs Chorus(stack=2), and must not re-request.
            let _ = engine.process_sample(&sp, &bank);
            assert!(
                !swap_queue.has_pending_provision(),
                "Provisioned Chorus(stack=2) slot should be installed and stay active"
            );
        }
    }

    #[test]
    fn preset_loading_freezes_params_and_epoch_triggers_clean_reset_fade() {
        let mut plugin = JishynPlugin::default();
        plugin.engine.set_sample_rate(48_000.0);
        plugin.preset_fade_samples = 144; // 3 ms at 48 kHz
        plugin.populate_scratch_params(120.0);
        plugin.refresh_wt_choices();

        // Trigger a sustained note and render past attack so audio is loud.
        plugin
            .engine
            .note_on(0, 60, 1.0, Some(1), &plugin.scratch_params);
        let mut peak_before = 0.0_f32;
        for _ in 0..512 {
            let (l, r) = plugin
                .engine
                .process_sample(&plugin.scratch_params, &plugin.wavetable_bank);
            peak_before = peak_before.max(l.abs()).max(r.abs());
        }
        assert!(peak_before > 0.05, "Voice should be audibly ringing");

        // 1. While `preset_loading == true` & `commit_paused == true`, mutating params and
        //    queuing FX swaps must NOT affect `scratch_params` or drain into the live FX rack.
        let swap_queue = plugin.engine.fx_swap_queue();
        swap_queue.set_commit_paused(true);
        plugin.params.preset_loading.store(true, Ordering::Release);
        let prev_master_gain = plugin.scratch_params.master_gain;
        Arc::get_mut(&mut plugin.params).unwrap().master_volume_db = FloatParam::new(
            "Master",
            -60.0,
            FloatRange::Linear {
                min: -60.0,
                max: 6.0,
            },
        );
        swap_queue.provision_slot(0, 0, FxType::Ott, 1);

        plugin.begin_process_block_transition(120.0);
        assert!(
            (plugin.scratch_params.master_gain - prev_master_gain).abs() < 1e-6,
            "scratch_params must stay frozen while preset_loading is true"
        );
        assert!(
            !swap_queue.is_rt_drain_allowed(),
            "FX swaps must remain paused during preset_loading"
        );

        // 2. Commit completes: publish new epoch before clearing `commit_paused` / `preset_loading`.
        let epoch_1 = plugin
            .params
            .preset_load_epoch
            .fetch_add(1, Ordering::Release)
            + 1;
        swap_queue.set_commit_epoch(epoch_1);
        plugin.params.preset_loading.store(false, Ordering::Release);
        swap_queue.set_commit_paused(false);

        // Even mid-block BEFORE the next `begin_process_block_transition()`, `commit_epoch != applied_epoch`
        // keeps FX swap draining paused so queued engines cannot overwrite live FX mid-block.
        assert!(
            !swap_queue.is_rt_drain_allowed(),
            "FX swaps must stay paused mid-block after guard drop until RT applies the new epoch"
        );

        // Next block enters FadingOut and continues holding FX swaps until reset completes.
        plugin.begin_process_block_transition(120.0);
        assert!(matches!(
            plugin.preset_transition,
            PresetTransition::FadingOut { pos: 0, len: 144 }
        ));
        assert!(
            !swap_queue.is_rt_drain_allowed(),
            "FX swaps must stay paused during FadingOut"
        );
        assert!(
            (plugin.scratch_params.master_gain - prev_master_gain).abs() < 1e-6,
            "scratch_params must remain on previous preset while fading out"
        );

        let mut fade_tail = 0.0_f32;
        for _ in 0..plugin.preset_fade_samples {
            assert_eq!(
                plugin.advance_sample_transition(120.0),
                SampleTransitionAction::Continue {
                    is_fading_out: true,
                    refresh_tables: false,
                }
            );
            let (mut l, mut r) = plugin
                .engine
                .process_sample(&plugin.scratch_params, &plugin.wavetable_bank);
            plugin.apply_transition_fade(&mut l, &mut r);
            fade_tail = l.abs().max(r.abs());
        }
        assert!(
            fade_tail < 0.02,
            "Fade-out should approach zero cleanly before reset, got {fade_tail}"
        );

        // 3. On the next sample (`pos >= len`), `advance_sample_transition` resets voices/FX,
        //    loads the new preset snapshot, re-enables FX swap draining, and enters FadingIn.
        Arc::get_mut(&mut plugin.params).unwrap().master_volume_db = FloatParam::new(
            "Master",
            -6.0,
            FloatRange::Linear {
                min: -60.0,
                max: 6.0,
            },
        );
        assert_eq!(
            plugin.advance_sample_transition(120.0),
            SampleTransitionAction::Continue {
                is_fading_out: false,
                refresh_tables: true,
            }
        );
        assert!(matches!(
            plugin.preset_transition,
            PresetTransition::FadingIn { pos: 0, len: 144 }
        ));
        assert!(
            swap_queue.is_rt_drain_allowed(),
            "FX swaps must resume at FadingOut -> FadingIn boundary"
        );

        // Clean reset killed old voices -> silent until a new NoteOn.
        let mut post_reset_peak = 0.0_f32;
        for _ in 0..32 {
            let (mut l, mut r) = plugin
                .engine
                .process_sample(&plugin.scratch_params, &plugin.wavetable_bank);
            plugin.apply_transition_fade(&mut l, &mut r);
            post_reset_peak = post_reset_peak.max(l.abs()).max(r.abs());
        }
        assert!(
            post_reset_peak < 1e-6,
            "Clean reset must silence old preset voices, got {post_reset_peak}"
        );

        // 4. Rapid back-to-back switch mid-FadingIn reverses smoothly into FadingOut.
        let epoch_2 = plugin
            .params
            .preset_load_epoch
            .fetch_add(1, Ordering::Release)
            + 1;
        swap_queue.set_commit_epoch(epoch_2);
        plugin.begin_process_block_transition(120.0);
        assert!(matches!(
            plugin.preset_transition,
            PresetTransition::FadingOut { pos: 112, len: 144 }
        ));
        assert!(!swap_queue.is_rt_drain_allowed());

        // Complete the reversed fade-out and verify a fresh NoteOn plays audibly.
        for _ in 0..32 {
            let _ = plugin.advance_sample_transition(120.0);
            let (mut l, mut r) = plugin
                .engine
                .process_sample(&plugin.scratch_params, &plugin.wavetable_bank);
            plugin.apply_transition_fade(&mut l, &mut r);
        }
        assert_eq!(
            plugin.advance_sample_transition(120.0),
            SampleTransitionAction::Continue {
                is_fading_out: false,
                refresh_tables: true,
            }
        );
        plugin
            .engine
            .note_on(0, 64, 0.9, Some(2), &plugin.scratch_params);
        let mut new_note_peak = 0.0_f32;
        for _ in 0..512 {
            let (mut l, mut r) = plugin
                .engine
                .process_sample(&plugin.scratch_params, &plugin.wavetable_bank);
            plugin.apply_transition_fade(&mut l, &mut r);
            new_note_peak = new_note_peak.max(l.abs()).max(r.abs());
        }
        assert!(
            new_note_peak > 0.05,
            "New note after clean reset must be audible, got {new_note_peak}"
        );
    }
}
