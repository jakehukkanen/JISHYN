//! J-COLOR stereo spectral pitch workstation.
use jishyn_dsp::{PdcDebouncer, color::*};
use jishyn_ui::{
    fx_units::{expanded_standalone_default_state, format_hz},
    tokens::*,
};
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;
use std::sync::Arc;
mod editor;
mod presets;
mod scales;
use serde::{Deserialize, Serialize};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorResParam {
    #[name = "1024"]
    #[serde(rename = "1024", alias = "512")]
    Standard,
    #[name = "2048"]
    #[serde(rename = "2048")]
    High,
    #[name = "4096"]
    #[serde(rename = "4096")]
    Chord,
    #[name = "4096 HQ"]
    #[serde(rename = "4096 HQ")]
    ChordHq,
}
impl From<ColorResParam> for ColorResolution {
    fn from(v: ColorResParam) -> Self {
        match v {
            ColorResParam::ChordHq => Self::ChordHq,
            ColorResParam::Standard => Self::Standard,
            ColorResParam::High => Self::High,
            ColorResParam::Chord => Self::Chord,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorModeParam {
    Remap,
    Color,
    Resonate,
}
impl From<ColorModeParam> for ColorMode {
    fn from(v: ColorModeParam) -> Self {
        match v {
            ColorModeParam::Remap => Self::Remap,
            ColorModeParam::Color => Self::Color,
            ColorModeParam::Resonate => Self::Resonate,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMidiModeParam {
    Off,
    Live,
    Latch,
}
impl From<ColorMidiModeParam> for ColorMidiMode {
    fn from(v: ColorMidiModeParam) -> Self {
        match v {
            ColorMidiModeParam::Off => Self::Off,
            ColorMidiModeParam::Live => Self::Live,
            ColorMidiModeParam::Latch => Self::Latch,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PitchClassStateParam {
    Remap,
    Active,
    Suppress,
}
impl From<PitchClassStateParam> for PitchClassState {
    fn from(v: PitchClassStateParam) -> Self {
        match v {
            PitchClassStateParam::Remap => Self::Remap,
            PitchClassStateParam::Active => Self::Active,
            PitchClassStateParam::Suppress => Self::Suppress,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorRootKeyParam {
    C,
    #[name = "C#"]
    #[serde(rename = "C#")]
    Cs,
    D,
    #[name = "D#"]
    #[serde(rename = "D#")]
    Ds,
    E,
    F,
    #[name = "F#"]
    #[serde(rename = "F#")]
    Fs,
    G,
    #[name = "G#"]
    #[serde(rename = "G#")]
    Gs,
    A,
    #[name = "A#"]
    #[serde(rename = "A#")]
    As,
    B,
}
#[derive(Params)]
pub struct JColorParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,
    #[id = "en"]
    pub enabled: BoolParam,
    #[id = "mode"]
    pub mode: EnumParam<ColorModeParam>,
    #[id = "res"]
    pub resolution: EnumParam<ColorResParam>,
    #[id = "midi_mode"]
    pub midi_mode: EnumParam<ColorMidiModeParam>,
    #[id = "root_key"]
    pub root_key: EnumParam<ColorRootKeyParam>,
    #[id = "note_c"]
    pub note_c: EnumParam<PitchClassStateParam>,
    #[id = "note_cs"]
    pub note_cs: EnumParam<PitchClassStateParam>,
    #[id = "note_d"]
    pub note_d: EnumParam<PitchClassStateParam>,
    #[id = "note_ds"]
    pub note_ds: EnumParam<PitchClassStateParam>,
    #[id = "note_e"]
    pub note_e: EnumParam<PitchClassStateParam>,
    #[id = "note_f"]
    pub note_f: EnumParam<PitchClassStateParam>,
    #[id = "note_fs"]
    pub note_fs: EnumParam<PitchClassStateParam>,
    #[id = "note_g"]
    pub note_g: EnumParam<PitchClassStateParam>,
    #[id = "note_gs"]
    pub note_gs: EnumParam<PitchClassStateParam>,
    #[id = "note_a"]
    pub note_a: EnumParam<PitchClassStateParam>,
    #[id = "note_as"]
    pub note_as: EnumParam<PitchClassStateParam>,
    #[id = "note_b"]
    pub note_b: EnumParam<PitchClassStateParam>,
    #[id = "pull"]
    pub pull: FloatParam,
    #[id = "focus"]
    pub focus: FloatParam,
    #[id = "glide"]
    pub glide: FloatParam,
    #[id = "shift"]
    pub shift: FloatParam,
    #[id = "formant"]
    pub formant: FloatParam,
    #[id = "formant_snap"]
    pub formant_snap: BoolParam,
    #[id = "bloom"]
    pub bloom: FloatParam,
    #[id = "tilt"]
    pub tilt: FloatParam,
    #[id = "thresh"]
    pub thresh: FloatParam,
    #[id = "gate_mute"]
    pub gate_mute: BoolParam,
    #[id = "lo_split"]
    pub lo_split: FloatParam,
    #[id = "hi_split"]
    pub hi_split: FloatParam,
    #[id = "snap"]
    pub snap: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
}
fn finite(s: &str, unit: &str) -> Option<f32> {
    s.trim()
        .trim_end_matches(unit)
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}
fn parse_frequency(text: &str) -> Option<f32> {
    let text = text.trim().to_ascii_lowercase();
    if text == "off" {
        return Some(0.);
    }
    let value = text.trim_end_matches("hz").trim();
    let (number, scale) = value.strip_suffix('k').map_or((value, 1.), |v| (v, 1000.));
    let hz = number.trim().parse::<f32>().ok()? * scale;
    (hz.is_finite() && hz >= 0.).then_some(hz)
}
fn frequency(name: &'static str, hz: fn(f32) -> f32, norm: fn(f32) -> f32) -> FloatParam {
    FloatParam::new(name, norm(0.), FloatRange::Linear { min: 0., max: 1. })
        .with_value_to_string(Arc::new(move |v| match hz(v) {
            0. => "OFF".into(),
            value => format_hz(value),
        }))
        .with_string_to_value(Arc::new(move |text| parse_frequency(text).map(norm)))
}
impl Default for JColorParams {
    fn default() -> Self {
        let unit = FloatRange::Linear { min: 0., max: 1. };
        let percent = |name, default| {
            FloatParam::new(name, default, unit)
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(1))
                .with_string_to_value(formatters::s2v_f32_percentage())
        };
        let signed = |name, unit: &'static str, max: f32| {
            FloatParam::new(name, 0., FloatRange::Linear { min: -max, max })
                .with_unit(unit)
                .with_value_to_string(Arc::new(|v| format!("{v:+.1}")))
                .with_string_to_value(Arc::new(move |s| finite(s, unit.trim())))
        };
        let defaults = ColorProcessParams::default();
        Self {
            editor_state: expanded_standalone_default_state(COLOR_WINDOW_W, COLOR_WINDOW_H),
            enabled: BoolParam::new("Enabled", defaults.enabled),
            mode: EnumParam::new("Mode", ColorModeParam::Remap),
            resolution: EnumParam::new("Resolution", ColorResParam::High),
            midi_mode: EnumParam::new("MIDI Mode", ColorMidiModeParam::Off),
            root_key: EnumParam::new("Key", ColorRootKeyParam::C),
            note_c: EnumParam::new("Note C", PitchClassStateParam::Active),
            note_cs: EnumParam::new("Note C#", PitchClassStateParam::Remap),
            note_d: EnumParam::new("Note D", PitchClassStateParam::Active),
            note_ds: EnumParam::new("Note D#", PitchClassStateParam::Active),
            note_e: EnumParam::new("Note E", PitchClassStateParam::Remap),
            note_f: EnumParam::new("Note F", PitchClassStateParam::Active),
            note_fs: EnumParam::new("Note F#", PitchClassStateParam::Remap),
            note_g: EnumParam::new("Note G", PitchClassStateParam::Active),
            note_gs: EnumParam::new("Note G#", PitchClassStateParam::Active),
            note_a: EnumParam::new("Note A", PitchClassStateParam::Remap),
            note_as: EnumParam::new("Note A#", PitchClassStateParam::Active),
            note_b: EnumParam::new("Note B", PitchClassStateParam::Remap),
            pull: percent("Pull", defaults.pull),
            focus: percent("Focus", defaults.focus),
            glide: percent("Glide", defaults.glide),
            shift: signed("Shift", " st", 12.),
            formant: signed("Formant", " st", 24.),
            formant_snap: BoolParam::new("Formant Snap", defaults.formant_snap),
            bloom: percent("Bloom", defaults.bloom),
            tilt: FloatParam::new("Tilt", 0., FloatRange::Linear { min: -1., max: 1. })
                .with_unit("%")
                .with_value_to_string(Arc::new(|v| format!("{:+.0}", 100. * v)))
                .with_string_to_value(Arc::new(|s| finite(s, "%").map(|v| v / 100.))),
            thresh: FloatParam::new("Threshold", -72., FloatRange::Linear { min: -72., max: 0. })
                .with_value_to_string(Arc::new(|v| {
                    if v <= -71.5 {
                        "OFF".into()
                    } else {
                        format!("{v:.1} dB")
                    }
                }))
                .with_string_to_value(Arc::new(|s| {
                    if s.trim().eq_ignore_ascii_case("off") {
                        Some(-72.)
                    } else {
                        finite(s, "dB")
                    }
                })),
            gate_mute: BoolParam::new("Gate Mute", defaults.gate_mute),
            lo_split: frequency("Lo Split", color_lo_split_hz, color_lo_split_norm),
            hi_split: frequency("Hi Split", color_hi_split_hz, color_hi_split_norm),
            snap: percent("Snap", defaults.snap),
            mix: percent("Mix", defaults.mix),
            out_gain: signed("Out", " dB", 24.),
        }
    }
}
impl JColorParams {
    fn notes(&self) -> [&EnumParam<PitchClassStateParam>; 12] {
        [
            &self.note_c,
            &self.note_cs,
            &self.note_d,
            &self.note_ds,
            &self.note_e,
            &self.note_f,
            &self.note_fs,
            &self.note_g,
            &self.note_gs,
            &self.note_a,
            &self.note_as,
            &self.note_b,
        ]
    }
    fn snapshot(&self) -> ColorProcessParams {
        ColorProcessParams {
            enabled: self.enabled.value(),
            mode: self.mode.value().into(),
            resolution: self.resolution.value().into(),
            midi_mode: self.midi_mode.value().into(),
            notes: self.notes().map(|n| n.value().into()),
            pull: self.pull.value(),
            focus: self.focus.value(),
            glide: self.glide.value(),
            shift_st: self.shift.value(),
            formant_st: self.formant.value(),
            formant_snap: self.formant_snap.value(),
            bloom: self.bloom.value(),
            tilt: self.tilt.value(),
            thresh_db: self.thresh.value(),
            gate_mute: self.gate_mute.value(),
            lo_split_hz: color_lo_split_hz(self.lo_split.value()),
            hi_split_hz: color_hi_split_hz(self.hi_split.value()),
            snap: self.snap.value(),
            mix: self.mix.value(),
            out_gain: util::db_to_gain(self.out_gain.value()),
        }
    }
}
pub struct JColorPlugin {
    params: Arc<JColorParams>,
    telemetry: Arc<ColorTelemetry>,
    dsp: ColorStereo,
    pdc: PdcDebouncer,
}
impl Default for JColorPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            telemetry: Arc::default(),
            dsp: ColorStereo::new(44100.),
            pdc: Default::default(),
        }
    }
}
const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: Some(new_nonzero_u32(2)),
    main_output_channels: Some(new_nonzero_u32(2)),
    ..AudioIOLayout::const_default()
};
impl Plugin for JColorPlugin {
    const NAME: &'static str = "J-COLOR";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[STEREO];
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.telemetry.clone())
    }
    fn filter_state(state: &mut PluginState) {
        use nih_plug::wrapper::state::ParamValue;
        if let Some(value) = state.params.remove("purify") {
            state.params.entry("focus".into()).or_insert(value);
        }
        // Legacy states store the four resolutions starting at 512.
        if let Some(value) = state.params.remove("trans") {
            state.params.entry("snap".into()).or_insert(value);
            if let Some(ParamValue::I32(index)) = state.params.get_mut("res") {
                *index = (*index).clamp(1, 3) - 1;
            }
        }
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.dsp = ColorStereo::new(cfg.sample_rate);
        let latency = self.params.snapshot().latency_samples();
        context.set_latency_samples(latency);
        self.pdc.reset_reported(cfg.sample_rate, latency);
        true
    }
    fn reset(&mut self) {
        self.dsp.reset();
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let p = self.params.snapshot();
        if let Some(latency) = self
            .pdc
            .update_block(p.latency_samples(), buffer.samples() as u32)
        {
            context.set_latency_samples(latency);
        }

        if let [left, right, ..] = buffer.as_slice() {
            if p.midi_mode == ColorMidiMode::Off {
                self.dsp.clear_midi();
            }
            let mut start = 0;
            while let Some(event) = context.next_event() {
                if p.midi_mode == ColorMidiMode::Off {
                    continue;
                }
                let end = (event.timing() as usize).clamp(start, left.len());
                if start < end {
                    self.dsp.process(
                        &mut left[start..end],
                        &mut right[start..end],
                        &p,
                        &self.telemetry,
                    );
                    start = end;
                }
                match event {
                    NoteEvent::NoteOn { note, velocity, .. } if velocity > 0. => {
                        self.dsp.note_on(note)
                    }
                    NoteEvent::NoteOn { note, .. }
                    | NoteEvent::NoteOff { note, .. }
                    | NoteEvent::Choke { note, .. } => self.dsp.note_off(note),
                    _ => {}
                }
            }
            self.dsp
                .process(&mut left[start..], &mut right[start..], &p, &self.telemetry);
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for JColorPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-color";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo spectral pitch remapping");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::PitchShifter,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for JColorPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JColorFxPlug0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}
nih_export_clap!(JColorPlugin);
nih_export_vst3!(JColorPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let p = JColorParams::default();
        let ids = p.param_map();
        assert_eq!(ids.len(), 32);
        assert!(ids.iter().any(|entry| entry.0 == "snap"));
        assert_eq!(p.snap.name(), "Snap");
        assert!(ids.iter().any(|entry| entry.0 == "focus"));
        assert_eq!(p.focus.name(), "Focus");
        assert_eq!(p.snapshot().snap, 0.30);
        assert_eq!(p.snapshot().focus, 0.);
        assert_eq!(p.snapshot().glide, 0.);
        assert_eq!(p.snapshot().bloom, 0.);
        assert_eq!(
            ids.iter()
                .map(|x| &x.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            32
        );
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&p);
        assert_eq!(parse_frequency("0.12 kHz"), parse_frequency("120 Hz"));
        assert_eq!(parse_frequency("OFF"), Some(0.));
        assert_eq!(p.thresh.string_to_normalized_value("OFF"), Some(0.));
        assert_eq!(p.thresh.string_to_normalized_value("-36.0 dB"), Some(0.5));
    }
    #[test]
    fn signed_controls_reject_non_finite_text() {
        let p = JColorParams::default();
        for param in [&p.formant, &p.shift, &p.tilt, &p.thresh, &p.out_gain] {
            for value in ["NaN", "inf", "-inf", "1e100"] {
                assert!(param.string_to_normalized_value(value).is_none());
            }
        }
    }

    #[test]
    fn j_color_pdc_debouncer_transitions() {
        let mut plugin = JColorPlugin::default();
        let mut p = plugin.params.snapshot();
        assert_eq!(p.latency_samples(), 2048);
        plugin.pdc.reset_reported(48000., 2048);
        for (res, target) in [
            (ColorResolution::ChordHq, 4096),
            (ColorResolution::Standard, 1024),
            (ColorResolution::High, 2048),
            (ColorResolution::Chord, 4096),
            (ColorResolution::Standard, 0),
        ] {
            p.enabled = target != 0;
            p.resolution = res;
            assert_eq!(plugin.pdc.update_block(p.latency_samples(), 11999), None);
            assert_eq!(
                plugin.pdc.update_block(p.latency_samples(), 1),
                Some(target)
            );
        }
    }
    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = JColorPlugin::default();
        let saved = plugin.params.serialize_fields();
        let restored = JColorParams::default();
        restored.deserialize_fields(&saved);
        assert_eq!(saved, restored.serialize_fields());
        let mut l = [0.; 8192];
        let mut r = l;
        plugin
            .dsp
            .process(&mut l, &mut r, &restored.snapshot(), &plugin.telemetry);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }

    #[test]
    fn legacy_resolution_and_snap_restore_once() {
        use nih_plug::wrapper::state::ParamValue;
        for (old, new) in [(0, 0), (1, 0), (2, 1), (3, 2)] {
            let mut state = PluginState {
                version: String::new(),
                params: [
                    ("res".into(), ParamValue::I32(old)),
                    ("trans".into(), ParamValue::F32(0.7)),
                    ("purify".into(), ParamValue::F32(0.8)),
                ]
                .into(),
                fields: Default::default(),
            };
            JColorPlugin::filter_state(&mut state);
            JColorPlugin::filter_state(&mut state);
            assert!(matches!(state.params["res"],ParamValue::I32(i) if i==new));
            assert!(matches!(state.params["snap"], ParamValue::F32(0.7)));
            assert!(matches!(state.params["focus"], ParamValue::F32(0.8)));
        }
    }
}
