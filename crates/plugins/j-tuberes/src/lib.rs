//! `j-tuberes`: Standalone zero-allocation Stereo Waveguide Tube Resonator FX plugin
//! (VST3 + CLAP), powered by `jishyn-dsp` (`TubeResonatorStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::tube_resonator::TubeResonatorStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType, MAX_FX_STACK};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JTubeResParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "tune"]
    pub tune: FloatParam,

    #[id = "flt_en"]
    pub flt_en: BoolParam,

    #[id = "flt_fr"]
    pub flt_freq: FloatParam,

    #[id = "flt_wd"]
    pub flt_width: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "lfo_am"]
    pub lfo_amt: FloatParam,

    #[id = "lfo_sp"]
    pub lfo_spd: FloatParam,

    #[id = "feedbk"]
    pub feedback: FloatParam,

    #[id = "damp"]
    pub damp: FloatParam,

    #[id = "dirty"]
    pub dirty: BoolParam,
}

impl Default for JTubeResParams {
    fn default() -> Self {
        let main_defs = FxSlotParams::default_params_for_type(FxType::TubeResonator);
        let lfo_defs = FxSlotParams::default_eq_params_for_type(FxType::TubeResonator);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new("Stack", 1, IntRange::Linear { min: 1, max: MAX_FX_STACK as i32 }),
            tune: fx_slot_float_param("Tune", main_defs[0], FxType::TubeResonator, false, 0, 0),
            flt_en: BoolParam::new("Pre-Filter", true),
            flt_freq: fx_slot_float_param(
                "Filter Freq",
                main_defs[1],
                FxType::TubeResonator,
                false,
                0,
                1,
            ),
            flt_width: fx_slot_float_param(
                "Filter Width",
                main_defs[2],
                FxType::TubeResonator,
                false,
                0,
                2,
            ),
            mix: fx_slot_float_param("Mix", main_defs[3], FxType::TubeResonator, false, 0, 3),
            lfo_amt: fx_slot_float_param(
                "LFO Amount",
                lfo_defs[0],
                FxType::TubeResonator,
                true,
                0,
                0,
            ),
            lfo_spd: fx_slot_float_param(
                "LFO Speed",
                lfo_defs[1],
                FxType::TubeResonator,
                true,
                0,
                1,
            ),
            feedback: fx_slot_float_param(
                "Feedback",
                lfo_defs[2],
                FxType::TubeResonator,
                true,
                0,
                2,
            ),
            damp: fx_slot_float_param("Damping", lfo_defs[3], FxType::TubeResonator, true, 0, 3),
            dirty: BoolParam::new("Dirty LFO", true),
        }
    }
}

pub struct JTubeResPlugin {
    pub params: Arc<JTubeResParams>,
    dsp: Box<[TubeResonatorStereo; MAX_FX_STACK]>,
    pub scope_ring: Arc<FxScopeRing>,
    scope_accum: FxScopeAccum,
}

impl Default for JTubeResPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JTubeResParams::default()),
            dsp: Box::new(std::array::from_fn(|_| TubeResonatorStereo::new(44_100.0))),
            scope_ring: Arc::new(FxScopeRing::default()),
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JTubeResPlugin {
    const NAME: &'static str = "J-TubeRes";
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
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        for stage in self.dsp.iter_mut() {
            stage.set_sample_rate(buffer_config.sample_rate);
            stage.reset();
        }
        self.scope_accum.set_sample_rate(buffer_config.sample_rate);
        self.scope_accum.reset();
        true
    }

    fn reset(&mut self) {
        for stage in self.dsp.iter_mut() {
            stage.reset();
        }
        self.scope_accum.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if buffer.samples() == 0 {
            return ProcessStatus::Normal;
        }
        let enabled = self.params.enabled.value();
        let stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        let flt_en = self.params.flt_en.value();
        let dirty = self.params.dirty.value();
        let p = [
            self.params.tune.value(),
            self.params.flt_freq.value(),
            self.params.flt_width.value(),
            self.params.mix.value(),
        ];
        let eq = [
            self.params.lfo_amt.value(),
            self.params.lfo_spd.value(),
            self.params.feedback.value(),
            self.params.damp.value(),
        ];

        for mut channel_samples in buffer.iter_samples() {
            let mut ch = channel_samples.iter_mut();
            let (Some(s_l), Some(s_r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (in_l, in_r) = (*s_l, *s_r);
            let (out_l, out_r, act) = if enabled {
                let mut cur_l = in_l;
                let mut cur_r = in_r;
                let mut max_act = 0.0_f32;
                for stage in self.dsp.iter_mut().take(stack_count) {
                    let (nl, nr, s_act) = stage.process(cur_l, cur_r, p, eq, flt_en, dirty);
                    cur_l = nl;
                    cur_r = nr;
                    max_act = max_act.max(s_act);
                }
                (cur_l, cur_r, max_act)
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

impl ClapPlugin for JTubeResPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-tuberes";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation Stereo Waveguide Tube Resonator");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Filter,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JTubeResPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JTubRFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nih_export_clap!(JTubeResPlugin);
nih_export_vst3!(JTubeResPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JTubeResParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 12);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JTubeResPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JTubeResParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::TubeResonator);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::TubeResonator);
        for _ in 0..512 {
            let (l, r, _act) = plugin.dsp[0].process(0.0, 0.0, p, eq, true, true);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
        }
    }
}
