//! `j-freqshift`: Standalone zero-allocation 3-band phase-aligned `LR4` SSB Frequency Shifter
//! FX plugin (VST3 + CLAP), powered by `jishyn-dsp` (`FreqShifterStereo`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::sync::Arc;

use jishyn_dsp::fx::freq_shifter::FreqShifterStereo;
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{
    FREQ_SHIFT_KEYTRACK_REF_HZ, FxSlotParams, FxType, MAX_FX_STACK, MB_XOVER_HIGH_DEFAULT_NORM,
    MB_XOVER_LOW_DEFAULT_NORM,
};
use jishyn_ui::fx_units::fx_slot_float_param;
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JFreqShiftParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "coarse"]
    pub coarse: FloatParam,

    #[id = "fine"]
    pub fine: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "lo_xov"]
    pub low_xover: FloatParam,

    #[id = "hi_xov"]
    pub high_xover: FloatParam,

    #[id = "kt"]
    pub keytrack: BoolParam,

    #[id = "b_lo"]
    pub band_low: BoolParam,

    #[id = "b_mid"]
    pub band_mid: BoolParam,

    #[id = "b_hi"]
    pub band_high: BoolParam,
}

impl Default for JFreqShiftParams {
    fn default() -> Self {
        let defs = FxSlotParams::default_params_for_type(FxType::FreqShifter);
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
            coarse: fx_slot_float_param("Coarse", defs[0], FxType::FreqShifter, false, 0, 0),
            fine: fx_slot_float_param("Fine", defs[1], FxType::FreqShifter, false, 0, 1),
            mix: fx_slot_float_param("Mix", defs[2], FxType::FreqShifter, false, 0, 2),
            low_xover: fx_slot_float_param(
                "Low Crossover",
                MB_XOVER_LOW_DEFAULT_NORM,
                FxType::FreqShifter,
                false,
                0,
                3,
            ),
            high_xover: fx_slot_float_param(
                "High Crossover",
                MB_XOVER_HIGH_DEFAULT_NORM,
                FxType::FreqShifter,
                true,
                0,
                0,
            ),
            keytrack: BoolParam::new("Keytrack", false),
            band_low: BoolParam::new("Low Band", true),
            band_mid: BoolParam::new("Mid Band", true),
            band_high: BoolParam::new("High Band", true),
        }
    }
}

pub struct JFreqShiftPlugin {
    pub params: Arc<JFreqShiftParams>,
    dsp: Box<[FreqShifterStereo; MAX_FX_STACK]>,
    keytrack_hz: f32,
    pub scope_ring: Arc<FxScopeRing>,
    scope_accum: FxScopeAccum,
}

impl Default for JFreqShiftPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JFreqShiftParams::default()),
            dsp: Box::new(std::array::from_fn(|_| FreqShifterStereo::new(44_100.0))),
            keytrack_hz: FREQ_SHIFT_KEYTRACK_REF_HZ,
            scope_ring: Arc::new(FxScopeRing::default()),
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JFreqShiftPlugin {
    const NAME: &'static str = "J-FreqShift";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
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
        self.keytrack_hz = FREQ_SHIFT_KEYTRACK_REF_HZ;
        self.scope_accum.set_sample_rate(buffer_config.sample_rate);
        self.scope_accum.reset();
        true
    }

    fn reset(&mut self) {
        for stage in self.dsp.iter_mut() {
            stage.reset();
        }
        self.keytrack_hz = FREQ_SHIFT_KEYTRACK_REF_HZ;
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
        let p = [
            self.params.coarse.value(),
            self.params.fine.value(),
            self.params.mix.value(),
            self.params.low_xover.value(),
        ];
        let high_xov = self.params.high_xover.value();
        let keytrack = self.params.keytrack.value();
        let bands = [
            self.params.band_low.value(),
            self.params.band_mid.value(),
            self.params.band_high.value(),
        ];

        let mut next_event = context.next_event();

        for (sample_idx, mut channel_samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_idx as u32 {
                    break;
                }
                if let NoteEvent::NoteOn { note, .. } = event {
                    self.keytrack_hz = util::midi_note_to_freq(note);
                }
                next_event = context.next_event();
            }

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
                    let (nl, nr, s_act) =
                        stage.process(cur_l, cur_r, p, high_xov, bands, keytrack, self.keytrack_hz);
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

impl ClapPlugin for JFreqShiftPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-freqshift";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-allocation 3-band SSB Frequency Shifter with MIDI keytracking");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::PitchShifter,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for JFreqShiftPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JishynFreqShift1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nih_export_clap!(JFreqShiftPlugin);
nih_export_vst3!(JFreqShiftPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let params = JFreqShiftParams::default();
        let mut seen = HashSet::new();
        for (id, _, _) in params.param_map() {
            assert!(seen.insert(id.clone()), "Duplicate parameter ID: '{id}'");
        }
        assert_eq!(seen.len(), 11);
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&params);
    }

    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JFreqShiftPlugin::default();
        let serialized = plugin.params.serialize_fields();
        let restored = JFreqShiftParams::default();
        restored.deserialize_fields(&serialized);
        assert_eq!(restored.serialize_fields().len(), serialized.len());

        let p = FxSlotParams::default_params_for_type(FxType::FreqShifter);
        let eq = FxSlotParams::default_eq_params_for_type(FxType::FreqShifter);
        for _ in 0..512 {
            let (l, r, act) = plugin.dsp[0].process(
                0.0,
                0.0,
                p,
                eq[0],
                [true, true, true],
                false,
                FREQ_SHIFT_KEYTRACK_REF_HZ,
            );
            assert_eq!(l, 0.0);
            assert_eq!(r, 0.0);
            assert_eq!(act, 0.0);
        }
    }
}
