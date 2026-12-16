//! `j-ott`: Standalone zero-allocation 3-band upwards/downwards OTT compressor FX plugin
//! (VST3 + CLAP), powered by `jishyn-dsp` (`OttStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::MAX_FX_STACK;
use jishyn_dsp::fx::dynamics::OttStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JOttParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "depth"]
    pub depth: FloatParam,

    #[id = "time"]
    pub time: FloatParam,

    #[id = "in_gn"]
    pub in_gain: FloatParam,

    #[id = "out_gn"]
    pub out_gain: FloatParam,

    #[id = "upwd"]
    pub upwd: FloatParam,

    #[id = "dnwd"]
    pub dnwd: FloatParam,

    #[id = "low_gn"]
    pub low_gain: FloatParam,

    #[id = "mid_gn"]
    pub mid_gain: FloatParam,

    #[id = "hi_gn"]
    pub high_gain: FloatParam,

    #[id = "lookahead"]
    pub lookahead: FloatParam,
}

impl Default for JOttParams {
    fn default() -> Self {
        let defs = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq_defs = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra_defs = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new("Stack", 1, IntRange::Linear { min: 1, max: 4 }),
            depth: fx_slot_float_param("Depth", defs[0], FxType::Ott, false, 0, 0),
            time: fx_slot_float_param("Time", defs[1], FxType::Ott, false, 0, 1),
            in_gain: fx_slot_float_param("In Gain", defs[2], FxType::Ott, false, 0, 2),
            out_gain: fx_slot_float_param("Out Gain", defs[3], FxType::Ott, false, 0, 3),
            upwd: fx_slot_float_param("Upward", eq_defs[0], FxType::Ott, true, 0, 0),
            dnwd: fx_slot_float_param("Downward", eq_defs[1], FxType::Ott, true, 0, 1),
            low_gain: fx_slot_float_param("Low Gain", eq_defs[2], FxType::Ott, true, 0, 2),
            mid_gain: fx_slot_float_param("Mid Gain", eq_defs[3], FxType::Ott, true, 0, 3),
            lookahead: fx_slot_float_param("Lookahead", extra_defs[1], FxType::Ott, false, 1, 1),
            high_gain: fx_slot_float_param("High Gain", extra_defs[0], FxType::Ott, false, 1, 0),
        }
    }
}

pub struct JOttPlugin {
    pub params: Arc<JOttParams>,
    dsp: Box<[OttStereo; MAX_FX_STACK]>,
    last_stack_count: usize,
    pub scope_ring: Arc<FxScopeRing>,
    pdc: jishyn_dsp::PdcDebouncer,
    sample_rate: f32,
    scope_accum: FxScopeAccum,
}

impl Default for JOttPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JOttParams::default()),
            dsp: Box::new(std::array::from_fn(|_| OttStereo::new(44_100.0))),
            last_stack_count: 1,
            scope_ring: Arc::new(FxScopeRing::default()),
            pdc: Default::default(),
            sample_rate: 44_100.0,
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl JOttPlugin {
    fn latency(&self, enabled: bool, stack: usize, lookahead: f32) -> u32 {
        if enabled {
            jishyn_dsp::ott_lookahead_samples(self.sample_rate, lookahead) * stack as u32
        } else {
            0
        }
    }

    #[inline]
    fn sync_stack_count(&mut self, stack_count: usize) {
        if stack_count > self.last_stack_count {
            for stage in self.dsp[self.last_stack_count..stack_count].iter_mut() {
                stage.reset();
            }
        }
        self.last_stack_count = stack_count;
    }
}

impl Plugin for JOttPlugin {
    const NAME: &'static str = "J-OTT";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.params.editor_state.clone(),
            self.scope_ring.clone(),
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        for stage in self.dsp.iter_mut() {
            stage.set_sample_rate(buffer_config.sample_rate);
            stage.reset();
        }
        self.last_stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        self.scope_accum.set_sample_rate(buffer_config.sample_rate);
        self.scope_accum.reset();
        self.sample_rate = buffer_config.sample_rate;
        let latency = self.latency(
            self.params.enabled.value(),
            self.last_stack_count,
            self.params.lookahead.value(),
        );
        context.set_latency_samples(latency);
        self.pdc.reset_reported(self.sample_rate, latency);
        true
    }

    fn reset(&mut self) {
        for stage in self.dsp.iter_mut() {
            stage.reset();
        }
        self.last_stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        self.scope_accum.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if buffer.samples() == 0 {
            return ProcessStatus::Normal;
        }
        let enabled = self.params.enabled.value();
        let stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        self.sync_stack_count(stack_count);
        let p = [
            self.params.depth.value(),
            self.params.time.value(),
            self.params.in_gain.value(),
            self.params.out_gain.value(),
        ];
        let eq = [
            self.params.upwd.value(),
            self.params.dnwd.value(),
            self.params.low_gain.value(),
            self.params.mid_gain.value(),
        ];
        let extra = [
            self.params.high_gain.value(),
            self.params.lookahead.value(),
            0.0,
            0.0,
        ];

        let target = self.latency(enabled, stack_count, extra[1]);
        if let Some(latency) = self.pdc.update_block(target, buffer.samples() as u32) {
            context.set_latency_samples(latency);
        }

        for mut channel_samples in buffer.iter_samples() {
            let mut ch = channel_samples.iter_mut();
            let (Some(s_l), Some(s_r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (in_l, in_r) = (*s_l, *s_r);
            let (out_l, out_r, act, band_deltas) = if enabled {
                let mut l = in_l;
                let mut r = in_r;
                let mut max_act = 0.0_f32;
                let mut max_deltas = [0.0_f32; 3];
                for stage in self.dsp.iter_mut().take(stack_count) {
                    let (nl, nr, a) = stage.process(l, r, p, eq, extra);
                    l = nl;
                    r = nr;
                    if a > max_act {
                        max_act = a;
                    }
                    let bd = stage.last_band_deltas();
                    for (dst, src) in max_deltas.iter_mut().zip(bd.iter()) {
                        if src.abs() >= dst.abs() {
                            *dst = *src;
                        }
                    }
                }
                (l, r, max_act, max_deltas)
            } else {
                (in_l, in_r, 0.0, [0.0; 3])
            };
            *s_l = out_l;
            *s_r = out_r;

            self.scope_accum.push_stereo_with_bands(
                in_l,
                in_r,
                out_l,
                out_r,
                act,
                band_deltas,
                &self.scope_ring,
            );
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for JOttPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-ott";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation 3-band upwards/downwards OTT compressor");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JOttPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JOttFxPlugin0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nih_export_clap!(JOttPlugin);
nih_export_vst3!(JOttPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn j_ott_lookahead_default_and_pdc() {
        let mut plugin = JOttPlugin {
            sample_rate: 48_000.0,
            ..Default::default()
        };
        assert_eq!(plugin.params.lookahead.value(), 0.0);
        let initial = plugin.latency(true, 1, plugin.params.lookahead.value());
        assert_eq!(initial, 0);
        plugin.pdc.reset_reported(plugin.sample_rate, initial);
        let target = plugin.latency(true, 4, 1.0);
        assert_eq!(plugin.pdc.update_block(target, 6000), None);
        assert_eq!(plugin.pdc.update_block(target, 6000), Some(960));
        assert_eq!(plugin.latency(false, 4, 1.0), 0);
    }

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JOttParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 12);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JOttPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JOttParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);
        for _ in 0..512 {
            let (l, r, act) = plugin.dsp[0].process(0.0, 0.0, p, eq, extra);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
        }
    }

    #[test]
    fn stack_reactivation_resets_stale_stage_state() {
        let mut plugin = JOttPlugin::default();
        let p = FxSlotParams::default_params_for_type(FxType::Ott);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Ott);
        let extra = FxSlotParams::default_extra_params_for_type(FxType::Ott);

        // Start at STK = 2, prime stage 1 with loud audio so its band deltas are non-zero
        plugin.sync_stack_count(2);
        for i in 0..2048 {
            let x = (std::f32::consts::TAU * 500.0 * i as f32 / 44_100.0).sin() * 0.5;
            let _ = plugin.dsp[1].process(x, x, p, eq, extra);
        }
        assert!(plugin.dsp[1].last_band_deltas()[1].abs() > 0.05);

        // Drop stack 2 -> 1 then reactivate 1 -> 2 via production helper -> stage 1 resets cleanly
        plugin.sync_stack_count(1);
        plugin.sync_stack_count(2);
        assert_eq!(plugin.dsp[1].last_band_deltas(), [0.0; 3]);
    }
}
