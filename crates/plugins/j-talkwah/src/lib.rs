//! Standalone three-formant Talk-Wah effect.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::talk_wah::TalkWahStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType, MAX_FX_STACK};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JTalkWahParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "mouth"]
    pub mouth: FloatParam,
    #[id = "size"]
    pub size: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "shift"]
    pub shift: FloatParam,
    #[id = "peak"]
    pub peak: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "bright"]
    pub bright: BoolParam,
}

impl Default for JTalkWahParams {
    fn default() -> Self {
        let defs = FxSlotParams::default_params_for_type(FxType::TalkWah);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::TalkWah);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new(
                "Stack",
                1,
                IntRange::Linear {
                    min: 1,
                    max: MAX_FX_STACK as i32,
                },
            ),
            mouth: fx_slot_float_param("Mouth", defs[0], FxType::TalkWah, false, 0, 0),
            size: fx_slot_float_param("Size", defs[1], FxType::TalkWah, false, 0, 1),
            mix: fx_slot_float_param("Mix", defs[2], FxType::TalkWah, false, 0, 2),
            shift: fx_slot_float_param("Shift", defs[3], FxType::TalkWah, false, 0, 3),
            peak: fx_slot_float_param("Peak", eq[0], FxType::TalkWah, true, 0, 0),
            drive: fx_slot_float_param("Drive", eq[1], FxType::TalkWah, true, 0, 1),
            bright: BoolParam::new("Bright", false),
        }
    }
}

pub struct JTalkWahPlugin {
    pub params: Arc<JTalkWahParams>,
    dsp: Box<[TalkWahStereo; MAX_FX_STACK]>,
    active_stages: usize,
    pub scope_ring: Arc<FxScopeRing>,
    scope_accum: FxScopeAccum,
}

impl Default for JTalkWahPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JTalkWahParams::default()),
            dsp: Box::new(std::array::from_fn(|_| TalkWahStereo::new(44_100.0))),
            active_stages: 0,
            scope_ring: Arc::new(FxScopeRing::default()),
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JTalkWahPlugin {
    const NAME: &'static str = "J-TalkWah";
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
        self.active_stages = 0;
        self.scope_accum.set_sample_rate(buffer_config.sample_rate);
        self.scope_accum.reset();
        true
    }

    fn reset(&mut self) {
        for stage in self.dsp.iter_mut() {
            stage.reset();
        }
        self.active_stages = 0;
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
        let stack_count = if enabled { stack_count } else { 0 };
        if self.active_stages < stack_count {
            for stage in &mut self.dsp[self.active_stages..stack_count] {
                stage.reset();
            }
        }
        self.active_stages = stack_count;
        let p = [
            self.params.mouth.value(),
            self.params.size.value(),
            self.params.mix.value(),
            self.params.shift.value(),
        ];
        let eq = [self.params.peak.value(), self.params.drive.value(), 0., 0.];
        let bright = self.params.bright.value();
        for mut channel_samples in buffer.iter_samples() {
            let mut ch = channel_samples.iter_mut();
            let (Some(s_l), Some(s_r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (in_l, in_r) = (*s_l, *s_r);
            let (out_l, out_r, act) = if enabled {
                TalkWahStereo::process_stacked(
                    self.dsp[..stack_count].iter_mut(),
                    in_l,
                    in_r,
                    p,
                    eq,
                    bright,
                )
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

impl ClapPlugin for JTalkWahPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-talkwah";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Three-formant vocal Talk-Wah filter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Filter,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JTalkWahPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JTlkWFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Filter];
}

nih_export_clap!(JTalkWahPlugin);
nih_export_vst3!(JTalkWahPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JTalkWahParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 9);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JTalkWahPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JTalkWahParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::TalkWah);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::TalkWah);
        for _ in 0..512 {
            assert_eq!(
                TalkWahStereo::process_stacked(plugin.dsp.iter_mut(), 0., 0., p, eq, false),
                (0., 0., 0.)
            );
        }
        assert_eq!(JTalkWahPlugin::VENDOR, "Jake Hukkanen");
    }
}
