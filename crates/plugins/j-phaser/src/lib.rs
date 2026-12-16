//! `j-phaser`: Standalone zero-allocation selectable-pole (2..16) all-pass Phaser FX plugin
//! (VST3 + CLAP), powered by `jishyn-dsp` (`PhaserStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::modulation::PhaserStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType, MAX_FX_STACK};
use jishyn_ui::fx_units::{fx_slot_float_param, PhaserPolesParam};
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JPhaserParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "inv"]
    pub invert: BoolParam,
    #[id = "poles"]
    pub poles: EnumParam<PhaserPolesParam>,

    #[id = "rate"]
    pub rate: FloatParam,

    #[id = "depth"]
    pub depth: FloatParam,

    #[id = "freq"]
    pub freq: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "feedbk"]
    pub feedback: FloatParam,

    #[id = "phase"]
    pub phase: FloatParam,

    #[id = "lo_cut"]
    pub low_cut: FloatParam,

    #[id = "hi_cut"]
    pub high_cut: FloatParam,
}

impl Default for JPhaserParams {
    fn default() -> Self {
        let defs = FxSlotParams::default_params_for_type(FxType::Phaser);
        let eq_defs = FxSlotParams::default_eq_params_for_type(FxType::Phaser);
        Self {
            editor_state: editor::default_state(),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new("Stack", 1, IntRange::Linear { min: 1, max: MAX_FX_STACK as i32 }),
            invert: BoolParam::new("Invert", false),
            poles: EnumParam::new("Poles", PhaserPolesParam::P6),
            rate: fx_slot_float_param("Rate", defs[0], FxType::Phaser, false, 0, 0),
            depth: fx_slot_float_param("Depth", defs[1], FxType::Phaser, false, 0, 1),
            freq: fx_slot_float_param("Freq", defs[2], FxType::Phaser, false, 0, 2),
            mix: fx_slot_float_param("Mix", defs[3], FxType::Phaser, false, 0, 3),
            feedback: fx_slot_float_param("Feedback", eq_defs[0], FxType::Phaser, true, 0, 0),
            phase: fx_slot_float_param("Phase", eq_defs[1], FxType::Phaser, true, 0, 1),
            low_cut: fx_slot_float_param("Low Cut", eq_defs[2], FxType::Phaser, true, 0, 2),
            high_cut: fx_slot_float_param("High Cut", eq_defs[3], FxType::Phaser, true, 0, 3),
        }
    }
}

pub struct JPhaserPlugin {
    pub params: Arc<JPhaserParams>,
    dsp: Box<[PhaserStereo; MAX_FX_STACK]>,
    pub scope_ring: Arc<FxScopeRing>,
    scope_accum: FxScopeAccum,
}

impl Default for JPhaserPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JPhaserParams::default()),
            dsp: Box::new(std::array::from_fn(|_| PhaserStereo::new(44_100.0))),
            scope_ring: Arc::new(FxScopeRing::default()),
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JPhaserPlugin {
    const NAME: &'static str = "J-Phaser";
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
        let invert = self.params.invert.value();
        let poles_idx = self.params.poles.value().to_index() as usize;
        let p = [
            self.params.rate.value(),
            self.params.depth.value(),
            self.params.freq.value(),
            self.params.mix.value(),
        ];
        let eq = [
            self.params.feedback.value(),
            self.params.phase.value(),
            self.params.low_cut.value(),
            self.params.high_cut.value(),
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
                    let (nl, nr, s_act) = stage.process(cur_l, cur_r, p, eq, poles_idx, invert);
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

impl ClapPlugin for JPhaserPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-phaser";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation selectable-pole all-pass Phaser with manual Freq and bipolar feedback");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Phaser,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JPhaserPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JPhasFxPlugin001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nih_export_clap!(JPhaserPlugin);
nih_export_vst3!(JPhaserPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JPhaserParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 12);
        assert!(seen.contains("inv"));
        assert!(!params.invert.value());
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JPhaserPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JPhaserParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::Phaser);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::Phaser);
        for _ in 0..512 {
            let (l, r, _act) = plugin.dsp[0].process(0.0, 0.0, p, eq, 2, false);
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
        }
    }
}
