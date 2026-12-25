//! `j-limiter`: Standalone zero-allocation Lookahead S-Curve + True Peak Limiter FX plugin
//! (VST3 + CLAP), powered by `jishyn-dsp` (`LimiterStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::limiter::LimiterStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType, limiter_lookahead_samples};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JLimiterParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "gain"]
    pub gain: FloatParam,

    #[id = "ceil"]
    pub ceil: FloatParam,

    #[id = "lookhd"]
    pub lookahead: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "rel"]
    pub release: FloatParam,

    #[id = "knee"]
    pub knee: FloatParam,

    #[id = "link"]
    pub link: FloatParam,

    #[id = "punch"]
    pub punch: FloatParam,

    #[id = "tp"]
    pub true_peak: BoolParam,

    #[id = "dc"]
    pub dc_block: BoolParam,
}

impl Default for JLimiterParams {
    fn default() -> Self {
        let main_defs = FxSlotParams::default_params_for_type(FxType::Limiter);
        let adv_defs = FxSlotParams::default_eq_params_for_type(FxType::Limiter);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            gain: fx_slot_float_param("Gain", main_defs[0], FxType::Limiter, false, 0, 0),
            ceil: fx_slot_float_param("Ceiling", main_defs[1], FxType::Limiter, false, 0, 1),
            lookahead: fx_slot_float_param("Lookahead", main_defs[2], FxType::Limiter, false, 0, 2),
            mix: fx_slot_float_param("Mix", main_defs[3], FxType::Limiter, false, 0, 3),
            release: fx_slot_float_param("Release", adv_defs[0], FxType::Limiter, true, 0, 0),
            knee: fx_slot_float_param("Knee", adv_defs[1], FxType::Limiter, true, 0, 1),
            link: fx_slot_float_param("Link", adv_defs[2], FxType::Limiter, true, 0, 2),
            punch: fx_slot_float_param("Punch", adv_defs[3], FxType::Limiter, true, 0, 3),
            true_peak: BoolParam::new("True Peak", false),
            dc_block: BoolParam::new("DC Block", true),
        }
    }
}

pub struct JLimiterPlugin {
    pub params: Arc<JLimiterParams>,
    dsp: LimiterStereo,
    pub scope_ring: Arc<FxScopeRing>,
    pdc: jishyn_dsp::PdcDebouncer,
    sample_rate: f32,
    scope_accum: FxScopeAccum,
}

impl Default for JLimiterPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JLimiterParams::default()),
            dsp: LimiterStereo::new(44_100.0),
            scope_ring: Arc::new(FxScopeRing::default()),
            pdc: Default::default(),
            sample_rate: 44_100.0,
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JLimiterPlugin {
    const NAME: &'static str = "J-Limiter";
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
        let sample_rate = buffer_config.sample_rate.max(1_000.0);
        self.dsp.set_sample_rate(sample_rate);
        self.dsp.reset();
        self.scope_accum.set_sample_rate(sample_rate);
        self.scope_accum.reset();

        self.sample_rate = buffer_config.sample_rate;
        let latency = if self.params.enabled.value() {
            limiter_lookahead_samples(self.sample_rate, self.params.lookahead.value())
        } else {
            0
        };
        context.set_latency_samples(latency);
        self.pdc.reset_reported(self.sample_rate, latency);
        true
    }

    fn reset(&mut self) {
        self.dsp.reset();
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
        let true_peak = self.params.true_peak.value();
        let dc_block = self.params.dc_block.value();
        let p = [
            self.params.gain.value(),
            self.params.ceil.value(),
            self.params.lookahead.value(),
            self.params.mix.value(),
        ];
        let eq = [
            self.params.release.value(),
            self.params.knee.value(),
            self.params.link.value(),
            self.params.punch.value(),
        ];

        let target = if enabled {
            limiter_lookahead_samples(self.sample_rate, p[2])
        } else {
            0
        };
        if let Some(latency) = self.pdc.update_block(target, buffer.samples() as u32) {
            context.set_latency_samples(latency);
        }

        for mut channel_samples in buffer.iter_samples() {
            let mut ch = channel_samples.iter_mut();
            let (Some(s_l), Some(s_r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (in_l, in_r) = (*s_l, *s_r);
            let (out_l, out_r, act) = if enabled {
                self.dsp.process(in_l, in_r, p, eq, true_peak, dc_block)
            } else {
                (in_l, in_r, 0.0)
            };
            *s_l = out_l;
            *s_r = out_r;

            self.scope_accum
                .push_stereo(in_l, in_r, out_l, out_r, act, &self.scope_ring);
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for JLimiterPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-limiter";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation Lookahead + True Peak Limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Limiter,
        ClapFeature::Mastering,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JLimiterPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JLimtFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nih_export_clap!(JLimiterPlugin);
nih_export_vst3!(JLimiterPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JLimiterParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 11);
        assert!((params.ceil.value() - 1.0).abs() < 1e-6);
        assert!((params.lookahead.value() - 0.10).abs() < 1e-6);
        assert_eq!(params.punch.value(), 0.0);
        assert!(params.dc_block.value());
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_pdc_and_idle_processing() {
        let mut plugin = JLimiterPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JLimiterParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        assert_eq!(limiter_lookahead_samples(48_000.0, 0.0), 0);
        assert_eq!(limiter_lookahead_samples(48_000.0, 1.0), 144);

        let p = FxSlotParams::default_params_for_type(FxType::Limiter);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Limiter);
        for _ in 0..1024 {
            let (l, r, act) = plugin.dsp.process(0.0, 0.0, p, eq, false, true);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
        }
    }
}
