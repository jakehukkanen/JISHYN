//! HENSHYN stereo sidechain spectral fusion.
use jishyn_dsp::{PdcDebouncer, henshyn::*};
use jishyn_ui::{
    fx_units::{expanded_standalone_default_state, format_hz},
    tokens::*,
};
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;
use std::sync::Arc;
mod editor;
mod presets;
use serde::{Deserialize, Serialize};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HenshynModeParam {
    Cepstral,
    Geometric,
    Weave,
    Carve,
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HenshynResParam {
    #[name = "256"]
    #[serde(rename = "256")]
    UltraTight,
    #[name = "512"]
    #[serde(rename = "512")]
    Tight,
    #[name = "1024"]
    #[serde(rename = "1024")]
    Standard,
    #[name = "2048"]
    #[serde(rename = "2048")]
    High,
    #[name = "4096"]
    #[serde(rename = "4096")]
    Chord,
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HenshynScFilterTypeParam {
    #[name = "HP"]
    Hp,
    #[name = "BP"]
    Bp,
    #[name = "LP"]
    Lp,
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HenshynScFilterSlopeParam {
    #[name = "12 dB"]
    Db12,
    #[name = "24 dB"]
    Db24,
    #[name = "36 dB"]
    Db36,
    #[name = "48 dB"]
    Db48,
}
#[derive(Params)]
pub struct HenshynParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,
    #[id = "en"]
    pub enabled: BoolParam,
    #[id = "mode"]
    pub mode: EnumParam<HenshynModeParam>,
    #[id = "res"]
    pub resolution: EnumParam<HenshynResParam>,
    #[id = "body"]
    pub body: FloatParam,
    #[id = "grain"]
    pub grain: FloatParam,
    #[id = "pulse"]
    pub pulse: FloatParam,
    #[id = "formant"]
    pub formant: FloatParam,
    #[id = "detail"]
    pub detail: FloatParam,
    #[id = "snap"]
    pub snap: FloatParam,
    #[id = "formant_snap"]
    pub formant_snap: BoolParam,
    #[id = "lo_split"]
    pub lo_split: FloatParam,
    #[id = "hi_split"]
    pub hi_split: FloatParam,
    #[id = "sc_flt_type"]
    pub sc_flt_type: EnumParam<HenshynScFilterTypeParam>,
    #[id = "sc_flt_slope"]
    pub sc_flt_slope: EnumParam<HenshynScFilterSlopeParam>,
    #[id = "sc_flt_freq"]
    pub sc_flt_freq: FloatParam,
    #[id = "a_gain"]
    pub a_gain: FloatParam,
    #[id = "sc_gain"]
    pub sc_gain: FloatParam,
    #[id = "sc_listen"]
    pub sc_listen: BoolParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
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
impl Default for HenshynParams {
    fn default() -> Self {
        let unit = FloatRange::Linear { min: 0., max: 1. };
        let percent = |name, default| {
            FloatParam::new(name, default, unit)
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(1))
                .with_string_to_value(formatters::s2v_f32_percentage())
        };
        let signed = |name, unit: &'static str| {
            FloatParam::new(
                name,
                0.,
                FloatRange::Linear {
                    min: -24.,
                    max: 24.,
                },
            )
            .with_unit(unit)
            .with_value_to_string(Arc::new(|v| format!("{v:+.1}")))
            .with_string_to_value(Arc::new(move |s| {
                s.trim()
                    .trim_end_matches(unit.trim())
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
            }))
        };
        let defaults = HenshynProcessParams::default();
        Self {
            editor_state: expanded_standalone_default_state(HENSHYN_WINDOW_W, HENSHYN_WINDOW_H),
            enabled: BoolParam::new("Enabled", true),
            mode: EnumParam::new("Mode", HenshynModeParam::Weave),
            resolution: EnumParam::new("Resolution", HenshynResParam::Standard),
            body: percent("Body", defaults.body),
            grain: percent("Grain", defaults.grain),
            pulse: percent("Pulse", defaults.pulse),
            formant: signed("Formant", " st"),
            detail: percent("Detail", defaults.detail),
            snap: percent("Snap", defaults.snap),
            formant_snap: BoolParam::new("Formant Snap", false),
            lo_split: frequency("Low Split", henshyn_lo_split_hz, henshyn_lo_split_norm),
            hi_split: frequency("High Split", henshyn_hi_split_hz, henshyn_hi_split_norm),
            sc_flt_freq: frequency(
                "SC Filter Frequency",
                henshyn_sc_flt_hz,
                henshyn_sc_flt_norm,
            ),
            sc_flt_type: EnumParam::new("SC Filter Type", HenshynScFilterTypeParam::Hp),
            sc_flt_slope: EnumParam::new("SC Filter Slope", HenshynScFilterSlopeParam::Db48),
            a_gain: signed("A Gain", " dB"),
            sc_gain: signed("SC Gain", " dB"),
            sc_listen: BoolParam::new("SC Listen", false),
            mix: percent("Mix", 1.),
            out_gain: signed("Out", " dB"),
        }
    }
}
impl HenshynParams {
    fn snapshot(&self) -> HenshynProcessParams {
        HenshynProcessParams {
            enabled: self.enabled.value(),
            mode: match self.mode.value() {
                HenshynModeParam::Cepstral => HenshynMode::Cepstral,
                HenshynModeParam::Geometric => HenshynMode::Geometric,
                HenshynModeParam::Weave => HenshynMode::Weave,
                HenshynModeParam::Carve => HenshynMode::Carve,
            },
            resolution: match self.resolution.value() {
                HenshynResParam::UltraTight => HenshynResolution::UltraTight,
                HenshynResParam::High => HenshynResolution::High,
                HenshynResParam::Tight => HenshynResolution::Tight,
                HenshynResParam::Standard => HenshynResolution::Standard,
                HenshynResParam::Chord => HenshynResolution::Chord,
            },
            body: self.body.value(),
            grain: self.grain.value(),
            pulse: self.pulse.value(),
            formant_st: self.formant.value(),
            detail: self.detail.value(),
            snap: self.snap.value(),
            formant_snap: self.formant_snap.value(),
            lo_split_hz: henshyn_lo_split_hz(self.lo_split.value()),
            hi_split_hz: henshyn_hi_split_hz(self.hi_split.value()),
            sc_flt_freq_hz: henshyn_sc_flt_hz(self.sc_flt_freq.value()),
            sc_flt_type: match self.sc_flt_type.value() {
                HenshynScFilterTypeParam::Hp => HenshynScFilterType::Hp,
                HenshynScFilterTypeParam::Bp => HenshynScFilterType::Bp,
                HenshynScFilterTypeParam::Lp => HenshynScFilterType::Lp,
            },
            sc_flt_slope: match self.sc_flt_slope.value() {
                HenshynScFilterSlopeParam::Db12 => HenshynScFilterSlope::Db12,
                HenshynScFilterSlopeParam::Db24 => HenshynScFilterSlope::Db24,
                HenshynScFilterSlopeParam::Db36 => HenshynScFilterSlope::Db36,
                HenshynScFilterSlopeParam::Db48 => HenshynScFilterSlope::Db48,
            },
            a_gain: util::db_to_gain(self.a_gain.value()),
            sc_gain: util::db_to_gain(self.sc_gain.value()),
            sc_listen: self.sc_listen.value(),
            mix: self.mix.value(),
            out_gain: util::db_to_gain(self.out_gain.value()),
        }
    }
}
pub struct HenshynPlugin {
    params: Arc<HenshynParams>,
    telemetry: Arc<HenshynTelemetry>,
    dsp: HenshynStereo,
    pdc: PdcDebouncer,
}
impl Default for HenshynPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            telemetry: Arc::default(),
            dsp: HenshynStereo::new(44100.),
            pdc: Default::default(),
        }
    }
}
const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: Some(new_nonzero_u32(2)),
    main_output_channels: Some(new_nonzero_u32(2)),
    ..AudioIOLayout::const_default()
};
impl Plugin for HenshynPlugin {
    const NAME: &'static str = "HENSHYN";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            aux_input_ports: &[new_nonzero_u32(2)],
            ..STEREO
        },
        AudioIOLayout {
            aux_input_ports: &[new_nonzero_u32(1)],
            ..STEREO
        },
        STEREO,
    ];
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
        // Only v1 host states contain sub_keep. The old resolution indices
        // represent 1024, 2048 and 4096 respectively.
        if let Some(ParamValue::F32(sub)) = state.params.remove("sub_keep") {
            let hz = if sub < 0.01 {
                0.
            } else {
                40. * 6.25_f32.powf((sub - 0.01) / 0.99)
            };
            state.params.insert(
                "lo_split".into(),
                ParamValue::F32(henshyn_lo_split_norm(hz)),
            );
            if let Some(ParamValue::I32(index)) = state.params.get_mut("res") {
                *index = (*index).clamp(0, 2) + 2;
            }
        }
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.dsp = HenshynStereo::new(cfg.sample_rate);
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
        aux: &mut AuxiliaryBuffers,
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
            let sc = aux
                .inputs
                .first_mut()
                .map(Buffer::as_slice)
                .unwrap_or_default();
            self.dsp.process(left, right, sc, &p, &self.telemetry);
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for HenshynPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.henshyn";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo sidechain spectral fusion");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Filter,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for HenshynPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"HenshynFxPlug001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Filter];
}
nih_export_clap!(HenshynPlugin);
nih_export_vst3!(HenshynPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let p = HenshynParams::default();
        let ids = p.param_map();
        assert_eq!(ids.len(), 20);
        assert_eq!(
            ids.iter()
                .map(|x| &x.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            20
        );
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&p);
        assert_eq!(parse_frequency("0.12 kHz"), parse_frequency("120 Hz"));
        assert_eq!(parse_frequency("OFF"), Some(0.));
    }
    #[test]
    fn signed_controls_reject_non_finite_text() {
        let p = HenshynParams::default();
        for param in [&p.formant, &p.a_gain, &p.sc_gain, &p.out_gain] {
            for value in ["NaN", "inf", "-inf", "1e100"] {
                assert!(param.string_to_normalized_value(value).is_none());
            }
        }
    }

    #[test]
    fn henshyn_pdc_debouncer_transitions() {
        let mut plugin = HenshynPlugin::default();
        let mut p = plugin.params.snapshot();
        assert_eq!(p.latency_samples(), 1024);
        plugin.pdc.reset_reported(48000., 1024);
        for (res, target) in [
            (HenshynResolution::UltraTight, 256),
            (HenshynResolution::Chord, 4096),
            (HenshynResolution::Tight, 0),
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
    fn migrate_v1_host_state_once() {
        use nih_plug::wrapper::state::ParamValue;
        for index in 0..3 {
            let mut state = PluginState {
                version: String::new(),
                params: [
                    ("res".into(), ParamValue::I32(index)),
                    ("sub_keep".into(), ParamValue::F32(1.)),
                ]
                .into(),
                fields: Default::default(),
            };
            HenshynPlugin::filter_state(&mut state);
            HenshynPlugin::filter_state(&mut state);
            assert!(matches!(state.params["res"],ParamValue::I32(i) if i==index+2));
            assert!(
                matches!(state.params["lo_split"],ParamValue::F32(v) if (henshyn_lo_split_hz(v)-250.).abs()<0.01)
            );
        }
    }
    #[test]
    fn state_roundtrip_and_idle_processing() {
        let mut plugin = HenshynPlugin::default();
        let saved = plugin.params.serialize_fields();
        let restored = HenshynParams::default();
        restored.deserialize_fields(&saved);
        assert_eq!(saved, restored.serialize_fields());
        let mut l = [0.; 8192];
        let mut r = l;
        plugin
            .dsp
            .process(&mut l, &mut r, &[], &restored.snapshot(), &plugin.telemetry);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }
}
