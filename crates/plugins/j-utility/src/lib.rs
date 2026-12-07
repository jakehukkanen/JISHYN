//! `j-utility`: Standalone zero-allocation stereo Utility FX plugin (VST3 + CLAP)
//! powered by `jishyn-dsp` (`UtilityStereo`) and `jishyn-ui` (shared `Utility` FX Unit view).

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::utility::UtilityStereo;
use jishyn_dsp::{FxType, MAX_FX_STACK, UTILITY_WIDTH_DEFAULT_NORM};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JUtilityParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "width"]
    pub width: FloatParam,

    #[id = "pan"]
    pub pan: FloatParam,

    #[id = "gain"]
    pub gain: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "inv_l"]
    pub inv_l: BoolParam,

    #[id = "inv_r"]
    pub inv_r: BoolParam,
}

impl Default for JUtilityParams {
    fn default() -> Self {
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new("Stack", 1, IntRange::Linear { min: 1, max: MAX_FX_STACK as i32 }),
            width: fx_slot_float_param(
                "Width",
                UTILITY_WIDTH_DEFAULT_NORM,
                FxType::Utility,
                false,
                0,
                0,
            ),
            pan: fx_slot_float_param("Balance", 0.5, FxType::Utility, false, 0, 1),
            gain: fx_slot_float_param("Gain", 0.5, FxType::Utility, false, 0, 2),
            mix: fx_slot_float_param("Mix", 1.0, FxType::Utility, false, 0, 3),
            inv_l: BoolParam::new("Invert Left", false),
            inv_r: BoolParam::new("Invert Right", false),
        }
    }
}

pub struct JUtilityPlugin {
    pub params: Arc<JUtilityParams>,
    dsp: Box<[UtilityStereo; MAX_FX_STACK]>,
}

impl Default for JUtilityPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JUtilityParams::default()),
            dsp: Box::new(std::array::from_fn(|_| UtilityStereo::new(44_100.0))),
        }
    }
}

impl Plugin for JUtilityPlugin {
    const NAME: &'static str = "J-Utility";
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
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        if num_samples == 0 {
            return ProcessStatus::Normal;
        }

        let enabled = self.params.enabled.value();
        let stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
        let inv_l = self.params.inv_l.value();
        let inv_r = self.params.inv_r.value();
        let p = [
            self.params.width.value(),
            self.params.pan.value(),
            self.params.gain.value(),
            self.params.mix.value(),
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
                    let (nl, nr, s_act) = stage.process(cur_l, cur_r, p, inv_l, inv_r);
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

impl ClapPlugin for JUtilityPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-utility";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation Mid/Side Width, Stereo Balance, Gain & Phase Invert utility");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Utility,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JUtilityPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JUtilFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
}

nih_export_clap!(JUtilityPlugin);
nih_export_vst3!(JUtilityPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JUtilityParams::default();
        let param_map = params.param_map();
        let mut seen = HashSet::new();
        for (id, _, _) in param_map {
            assert!(
                seen.insert(id.clone()),
                "Duplicate nih-plug parameter ID detected: '{id}'"
            );
        }
        assert!(seen.len() >= 8);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JUtilityPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JUtilityParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        // Idle silence stays exact zero with zero allocations
        for _ in 0..512 {
            let (l, r, act) = plugin.dsp[0].process(
                0.0,
                0.0,
                [UTILITY_WIDTH_DEFAULT_NORM, 0.5, 0.5, 1.0],
                false,
                false,
            );
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
        }

        // Verify window sizing stays aligned with scopeless Utility design token
        let (w, h) = editor::utility_window_size();
        assert_eq!((w, h), (224, 268));
        assert_eq!(
            jishyn_ui::tokens::fx_unit_scope_height(jishyn_dsp::FxType::Utility),
            0.0
        );
    }
}
