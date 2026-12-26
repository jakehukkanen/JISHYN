//! J-EQ standalone stereo parametric equalizer.
// The external VST3 export macro emits a trailing semicolon in expression position.
#![allow(semicolon_in_expressions_from_non_local_macros)]
use jishyn_dsp::{PdcDebouncer, parametric_eq::*};
use jishyn_ui::{fx_units::*, tokens::*};
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;
use std::sync::Arc;
mod editor;

#[derive(Params)]
pub struct JEqBandParams {
    #[id = "used"]
    pub used: BoolParam,
    #[id = "en"]
    pub enabled: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<EqShapeParam>,
    #[id = "slope"]
    pub slope: EnumParam<EqSlopeParam>,
    #[id = "place"]
    pub placement: EnumParam<EqPlacementParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
}
fn number(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}
fn parse_hz(s: &str) -> Option<f32> {
    let text = s.trim().to_ascii_lowercase();
    let value = text.trim_end_matches("hz").trim();
    let hz = if let Some(k) = value.strip_suffix('k') {
        number(k)? * 1000.
    } else {
        number(value)?
    };
    (hz > 0. && hz.is_finite()).then(|| eq_freq_norm(hz))
}
fn linear(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
}
fn gain(name: &str, min: f32, max: f32) -> FloatParam {
    linear(name, 0., min, max)
        .with_value_to_string(Arc::new(|x| format!("{x:+.1} dB")))
        .with_string_to_value(Arc::new(|s| number(s.trim().trim_end_matches("dB"))))
}
fn percent(name: &str, min: f32, max: f32) -> FloatParam {
    linear(name, 1., min, max)
        .with_value_to_string(Arc::new(move |x| {
            if min < 0. {
                format!("{:+.0}%", x * 100.)
            } else {
                format!("{:.0}%", x * 100.)
            }
        }))
        .with_string_to_value(Arc::new(|s| {
            Some(number(s.trim().trim_end_matches('%'))? * 0.01)
        }))
}
impl Default for JEqBandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            solo: BoolParam::new("Solo", false),
            shape: EnumParam::new("Shape", EqShapeParam::Bell),
            slope: EnumParam::new("Slope", EqSlopeParam::Db12),
            placement: EnumParam::new("Placement", EqPlacementParam::Stereo),
            freq: linear("Frequency", eq_freq_norm(1000.), 0., 1.)
                .with_value_to_string(Arc::new(|x| format_hz(eq_freq(x))))
                .with_string_to_value(Arc::new(parse_hz)),
            gain: gain("Gain", EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB),
            q: linear("Q", eq_q_norm(0.707), 0., 1.)
                .with_value_to_string(Arc::new(|x| format!("{:.3}", eq_q(x))))
                .with_string_to_value(Arc::new(|s| number(s).filter(|x| *x > 0.).map(eq_q_norm))),
        }
    }
}
#[derive(Params)]
pub struct JEqParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,
    #[id = "en"]
    pub enabled: BoolParam,
    #[id = "scale"]
    pub scale: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "phase"]
    pub phase_mode: EnumParam<EqPhaseModeParam>,
    #[id = "range"]
    pub range: EnumParam<EqRangeParam>,
    #[id = "tilt"]
    pub tilt: EnumParam<EqTiltParam>,
    #[nested(array, group = "Bands")]
    pub bands: [Box<JEqBandParams>; EQ_MAX_BANDS],
}
impl Default for JEqParams {
    fn default() -> Self {
        Self {
            editor_state: expanded_standalone_default_state(EQ_WINDOW_W, EQ_WINDOW_H),
            enabled: BoolParam::new("Enabled", true),
            scale: percent("Scale", EQ_SCALE_MIN, EQ_SCALE_MAX),
            out_gain: gain("Out Gain", EQ_OUT_GAIN_MIN_DB, EQ_OUT_GAIN_MAX_DB),
            mix: percent("Mix", 0., 1.),
            phase_mode: EnumParam::new("Phase", EqPhaseModeParam::ZeroLatency),
            range: EnumParam::new("Display Range", EqRangeParam::R30),
            tilt: EnumParam::new("Analyzer Tilt", EqTiltParam::Three),
            bands: std::array::from_fn(|_| Box::default()),
        }
    }
}
pub struct JEqPlugin {
    params: Arc<JEqParams>,
    telemetry: Arc<EqTelemetry>,
    dsp: ParametricEqStereo,
    pdc: PdcDebouncer,
}
impl Default for JEqPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            telemetry: Arc::default(),
            dsp: ParametricEqStereo::new(44100.),
            pdc: Default::default(),
        }
    }
}
const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: Some(new_nonzero_u32(2)),
    main_output_channels: Some(new_nonzero_u32(2)),
    ..AudioIOLayout::const_default()
};
impl Plugin for JEqPlugin {
    const NAME: &'static str = "J-EQ";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[STEREO];
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.telemetry.clone())
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.dsp = ParametricEqStereo::new(cfg.sample_rate);
        let latency = self.params.snapshot().latency_samples();
        context.set_latency_samples(latency);
        self.telemetry
            .reported_latency
            .store(latency, std::sync::atomic::Ordering::Relaxed);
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
            self.telemetry
                .reported_latency
                .store(latency, std::sync::atomic::Ordering::Relaxed);
        }

        if let [left, right, ..] = buffer.as_slice() {
            self.dsp.process(left, right, &p, &self.telemetry);
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for JEqPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-eq";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo parametric equalizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Equalizer,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for JEqPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JEqFxPlugin00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}
nih_export_clap!(JEqPlugin);
nih_export_vst3!(JEqPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_defaults_preserve_saved_enum_indices() {
        let p = JEqParams::default();
        assert_eq!(p.tilt.value(), EqTiltParam::Three);
        assert_eq!(p.range.value(), EqRangeParam::R30);
        for (i, db) in [6., 12., 18., 30., 45., 60.].into_iter().enumerate() {
            assert_eq!(EqRangeParam::from_index(i).db(), db);
            assert_eq!(EQ_RANGE_ITEMS[i].1.to_index(), i);
        }
        assert_eq!(EqTiltParam::from_index(2), EqTiltParam::FourHalf);
    }

    #[test]
    fn parameter_roundtrips() {
        let p = JEqParams::default();
        assert_all_params_text_roundtrip(&p);
        assert_eq!(
            p.param_map()
                .into_iter()
                .map(|x| x.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            151
        );
        assert_eq!(parse_hz("1 kHz"), parse_hz("1000 Hz"));
        assert_eq!(parse_hz("NaN"), None);
    }
    #[test]
    fn phase_debounce() {
        let mut pdc = PdcDebouncer::default();
        pdc.reset_reported(48000., 0);
        for latency in [2048, 0] {
            assert_eq!(pdc.update_block(latency, 11999), None);
            assert_eq!(pdc.update_block(latency, 1), Some(latency));
        }
    }
}
