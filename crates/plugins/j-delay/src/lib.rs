//! `j-delay`: Standalone zero-allocation tempo-synced stereo Delay + EQ FX plugin
//! (VST3 + CLAP), powered by `jishyn-dsp` (`DelayStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::modulation::DelayStereo;
use jishyn_dsp::{FxSlotParams, FxType, MAX_FX_STACK};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JDelayParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "time"]
    pub time: FloatParam,

    #[id = "feedbk"]
    pub feedback: FloatParam,

    #[id = "mod"]
    pub mod_amt: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "lo_cut"]
    pub low_cut: FloatParam,

    #[id = "hi_cut"]
    pub high_cut: FloatParam,

    #[id = "pingpg"]
    pub ping_pong: FloatParam,

    #[id = "width"]
    pub width: FloatParam,
}

impl Default for JDelayParams {
    fn default() -> Self {
        let main_defs = FxSlotParams::default_params_for_type(FxType::Delay);
        let eq_defs = FxSlotParams::default_eq_params_for_type(FxType::Delay);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new("Stack", 1, IntRange::Linear { min: 1, max: MAX_FX_STACK as i32 }),
            time: fx_slot_float_param("Time", main_defs[0], FxType::Delay, false, 0, 0),
            feedback: fx_slot_float_param("Feedback", main_defs[1], FxType::Delay, false, 0, 1),
            mod_amt: fx_slot_float_param("Mod", main_defs[2], FxType::Delay, false, 0, 2),
            mix: fx_slot_float_param("Mix", main_defs[3], FxType::Delay, false, 0, 3),
            low_cut: fx_slot_float_param("Low Cut", eq_defs[0], FxType::Delay, true, 0, 0),
            high_cut: fx_slot_float_param("High Cut", eq_defs[1], FxType::Delay, true, 0, 1),
            ping_pong: fx_slot_float_param("Ping-Pong", eq_defs[2], FxType::Delay, true, 0, 2),
            width: fx_slot_float_param("Width", eq_defs[3], FxType::Delay, true, 0, 3),
        }
    }
}

pub struct JDelayPlugin {
    pub params: Arc<JDelayParams>,
    dsp: Box<[DelayStereo; MAX_FX_STACK]>,
}

impl Default for JDelayPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JDelayParams::default()),
            dsp: Box::new(std::array::from_fn(|_| DelayStereo::new(44_100.0))),
        }
    }
}

impl Plugin for JDelayPlugin {
    const NAME: &'static str = "J-Delay";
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
        true
    }

    fn reset(&mut self) {
        for stage in self.dsp.iter_mut() {
            stage.reset();
        }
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
        let tempo_bpm = context.transport().tempo.unwrap_or(120.0) as f32;
        let enabled = self.params.enabled.value();
        let stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        let p = [
            self.params.time.value(),
            self.params.feedback.value(),
            self.params.mod_amt.value(),
            self.params.mix.value(),
        ];
        let eq = [
            self.params.low_cut.value(),
            self.params.high_cut.value(),
            self.params.ping_pong.value(),
            self.params.width.value(),
        ];

        for mut channel_samples in buffer.iter_samples() {
            let mut ch = channel_samples.iter_mut();
            let (Some(s_l), Some(s_r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (in_l, in_r) = (*s_l, *s_r);
            let (out_l, out_r, _) = if enabled {
                let mut cur_l = in_l;
                let mut cur_r = in_r;
                let mut max_act = 0.0_f32;
                for stage in self.dsp.iter_mut().take(stack_count) {
                    let (nl, nr, s_act) = stage.process(cur_l, cur_r, p, eq, tempo_bpm);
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
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for JDelayPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-delay";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation tempo-synced stereo Delay + EQ processor");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Delay,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JDelayPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JDelyFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Delay];
}

nih_export_clap!(JDelayPlugin);
nih_export_vst3!(JDelayPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JDelayParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 10);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JDelayPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JDelayParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::Delay);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Delay);
        for _ in 0..512 {
            let (l, r, act) = plugin.dsp[0].process(0.0, 0.0, p, eq, 120.0);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
        }
    }
}
