//! Transparent stereo metering with an optional reference input.
// The pinned VST3 export macro emits a trailing semicolon.
#![allow(semicolon_in_expressions_from_non_local_macros)]
mod editor;
use jishyn_dsp::meter::*;
use nih_plug::prelude::*;
use std::{num::NonZeroU32, sync::Arc};
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecChannelParam {
    #[name = "Stereo"]
    Stereo,
    #[name = "L/R"]
    Lr,
    #[name = "M/S"]
    MidSide,
}
impl SpecChannelParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("Stereo", Self::Stereo),
        ("L/R", Self::Lr),
        ("M/S", Self::MidSide),
    ];
}
impl From<SpecChannelParam> for SpecChannel {
    fn from(x: SpecChannelParam) -> Self {
        match x {
            SpecChannelParam::Stereo => Self::Stereo,
            SpecChannelParam::Lr => Self::Lr,
            SpecChannelParam::MidSide => Self::MidSide,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecFftSizeParam {
    #[name = "2048"]
    Fft2048,
    #[name = "4096"]
    Fft4096,
    #[name = "8192"]
    Fft8192,
    #[name = "16384"]
    Fft16384,
}
impl SpecFftSizeParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("2048", Self::Fft2048),
        ("4096", Self::Fft4096),
        ("8192", Self::Fft8192),
        ("16384", Self::Fft16384),
    ];
}
impl From<SpecFftSizeParam> for SpecFftSize {
    fn from(x: SpecFftSizeParam) -> Self {
        match x {
            SpecFftSizeParam::Fft2048 => Self::Fft2048,
            SpecFftSizeParam::Fft4096 => Self::Fft4096,
            SpecFftSizeParam::Fft8192 => Self::Fft8192,
            SpecFftSizeParam::Fft16384 => Self::Fft16384,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecSmoothParam {
    #[name = "Off"]
    Off,
    #[name = "1/24"]
    Oct24,
    #[name = "1/12"]
    Oct12,
    #[name = "1/6"]
    Oct6,
    #[name = "1/3"]
    Oct3,
}
impl SpecSmoothParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("Off", Self::Off),
        ("1/24", Self::Oct24),
        ("1/12", Self::Oct12),
        ("1/6", Self::Oct6),
        ("1/3", Self::Oct3),
    ];
}
impl From<SpecSmoothParam> for SpecSmooth {
    fn from(x: SpecSmoothParam) -> Self {
        match x {
            SpecSmoothParam::Off => Self::Off,
            SpecSmoothParam::Oct24 => Self::Oct24,
            SpecSmoothParam::Oct12 => Self::Oct12,
            SpecSmoothParam::Oct6 => Self::Oct6,
            SpecSmoothParam::Oct3 => Self::Oct3,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecTiltParam {
    #[name = "0 dB"]
    Db0,
    #[name = "1.5 dB"]
    Db1_5,
    #[name = "3.0 dB"]
    Db3,
    #[name = "4.5 dB"]
    Db4_5,
    #[name = "6.0 dB"]
    Db6,
}
impl SpecTiltParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("0 dB", Self::Db0),
        ("1.5 dB", Self::Db1_5),
        ("3.0 dB", Self::Db3),
        ("4.5 dB", Self::Db4_5),
        ("6.0 dB", Self::Db6),
    ];
}
impl From<SpecTiltParam> for SpecTilt {
    fn from(x: SpecTiltParam) -> Self {
        match x {
            SpecTiltParam::Db0 => Self::Db0,
            SpecTiltParam::Db1_5 => Self::Db1_5,
            SpecTiltParam::Db3 => Self::Db3,
            SpecTiltParam::Db4_5 => Self::Db4_5,
            SpecTiltParam::Db6 => Self::Db6,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeChannelParam {
    #[name = "Stereo"]
    Stereo,
    #[name = "L/R"]
    LrSplit,
    #[name = "M/S"]
    MidSide,
}
impl ScopeChannelParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("Stereo", Self::Stereo),
        ("L/R", Self::LrSplit),
        ("M/S", Self::MidSide),
    ];
}
impl From<ScopeChannelParam> for ScopeChannel {
    fn from(x: ScopeChannelParam) -> Self {
        match x {
            ScopeChannelParam::Stereo => Self::Stereo,
            ScopeChannelParam::LrSplit => Self::LrSplit,
            ScopeChannelParam::MidSide => Self::MidSide,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeTriggerParam {
    #[name = "Free"]
    Free,
    #[name = "Rise"]
    Rising,
    #[name = "Fall"]
    Falling,
    #[name = "Pitch"]
    Pitch,
}
impl ScopeTriggerParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("Free", Self::Free),
        ("Rise", Self::Rising),
        ("Fall", Self::Falling),
        ("Pitch", Self::Pitch),
    ];
}
impl From<ScopeTriggerParam> for ScopeTrigger {
    fn from(x: ScopeTriggerParam) -> Self {
        match x {
            ScopeTriggerParam::Free => Self::Free,
            ScopeTriggerParam::Rising => Self::Rising,
            ScopeTriggerParam::Falling => Self::Falling,
            ScopeTriggerParam::Pitch => Self::Pitch,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeSyncDivParam {
    #[name = "1/16"]
    Div1_16,
    #[name = "1/8"]
    Div1_8,
    #[name = "1/4"]
    Div1_4,
    #[name = "1/2"]
    Div1_2,
    #[name = "1 Bar"]
    Bar1,
    #[name = "2 Bar"]
    Bar2,
    #[name = "4 Bar"]
    Bar4,
}
impl ScopeSyncDivParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("1/16", Self::Div1_16),
        ("1/8", Self::Div1_8),
        ("1/4", Self::Div1_4),
        ("1/2", Self::Div1_2),
        ("1 Bar", Self::Bar1),
        ("2 Bar", Self::Bar2),
        ("4 Bar", Self::Bar4),
    ];
}
impl From<ScopeSyncDivParam> for ScopeSyncDiv {
    fn from(x: ScopeSyncDivParam) -> Self {
        match x {
            ScopeSyncDivParam::Div1_16 => Self::Div1_16,
            ScopeSyncDivParam::Div1_8 => Self::Div1_8,
            ScopeSyncDivParam::Div1_4 => Self::Div1_4,
            ScopeSyncDivParam::Div1_2 => Self::Div1_2,
            ScopeSyncDivParam::Bar1 => Self::Bar1,
            ScopeSyncDivParam::Bar2 => Self::Bar2,
            ScopeSyncDivParam::Bar4 => Self::Bar4,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeAmpParam {
    #[name = "±2.0"]
    X0_5,
    #[name = "±1.0"]
    X1,
    #[name = "±0.5"]
    X2,
    #[name = "±0.25"]
    X4,
}
impl ScopeAmpParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("±2.0", Self::X0_5),
        ("±1.0", Self::X1),
        ("±0.5", Self::X2),
        ("±0.25", Self::X4),
    ];
}
impl From<ScopeAmpParam> for ScopeAmp {
    fn from(x: ScopeAmpParam) -> Self {
        match x {
            ScopeAmpParam::X0_5 => Self::X0_5,
            ScopeAmpParam::X1 => Self::X1,
            ScopeAmpParam::X2 => Self::X2,
            ScopeAmpParam::X4 => Self::X4,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorscopeModeParam {
    #[name = "Lissajous"]
    Lissajous,
    #[name = "Polar"]
    Polar,
}
impl VectorscopeModeParam {
    const ITEMS: &'static [(&'static str, Self)] =
        &[("Lissajous", Self::Lissajous), ("Polar", Self::Polar)];
}
impl From<VectorscopeModeParam> for VectorscopeMode {
    fn from(x: VectorscopeModeParam) -> Self {
        match x {
            VectorscopeModeParam::Lissajous => Self::Lissajous,
            VectorscopeModeParam::Polar => Self::Polar,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoudnessTargetParam {
    #[name = "-14 Stream"]
    Stream14,
    #[name = "-16 LUFS"]
    Target16,
    #[name = "-23 EBU"]
    Ebu23,
    #[name = "-9 Club"]
    Club9,
    #[name = "Custom"]
    Custom,
}
impl LoudnessTargetParam {
    const ITEMS: &'static [(&'static str, Self)] = &[
        ("-14 Stream", Self::Stream14),
        ("-16 LUFS", Self::Target16),
        ("-23 EBU", Self::Ebu23),
        ("-9 Club", Self::Club9),
        ("Custom", Self::Custom),
    ];
}
impl From<LoudnessTargetParam> for LoudnessTarget {
    fn from(x: LoudnessTargetParam) -> Self {
        match x {
            LoudnessTargetParam::Stream14 => Self::Stream14,
            LoudnessTargetParam::Target16 => Self::Target16,
            LoudnessTargetParam::Ebu23 => Self::Ebu23,
            LoudnessTargetParam::Club9 => Self::Club9,
            LoudnessTargetParam::Custom => Self::Custom,
        }
    }
}

#[derive(Params)]
pub struct JMeterParams {
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "ext_overlay"]
    pub ext_overlay: BoolParam,
    #[id = "spec_ch"]
    pub spec_ch: EnumParam<SpecChannelParam>,
    #[id = "spec_fft"]
    pub spec_fft: EnumParam<SpecFftSizeParam>,
    #[id = "spec_avg_ms"]
    pub spec_avg_ms: FloatParam,
    #[id = "spec_smooth"]
    pub spec_smooth: EnumParam<SpecSmoothParam>,
    #[id = "spec_tilt"]
    pub spec_tilt: EnumParam<SpecTiltParam>,
    #[id = "spec_peak"]
    pub spec_peak: BoolParam,
    #[id = "scope_ch"]
    pub scope_ch: EnumParam<ScopeChannelParam>,
    #[id = "scope_trig"]
    pub scope_trig: EnumParam<ScopeTriggerParam>,
    #[id = "scope_sync"]
    pub scope_sync: BoolParam,
    #[id = "scope_time_ms"]
    pub scope_time_ms: FloatParam,
    #[id = "scope_time_div"]
    pub scope_time_div: EnumParam<ScopeSyncDivParam>,
    #[id = "scope_amp"]
    pub scope_amp: EnumParam<ScopeAmpParam>,
    #[id = "scope_peak"]
    pub scope_peak: BoolParam,
    #[id = "vec_mode"]
    pub vec_mode: EnumParam<VectorscopeModeParam>,
    #[id = "loud_target"]
    pub loud_target: EnumParam<LoudnessTargetParam>,
    #[id = "loud_custom"]
    pub loud_custom: FloatParam,
    #[id = "loud_auto_rst"]
    pub loud_auto_rst: BoolParam,
}
impl Default for JMeterParams {
    fn default() -> Self {
        Self {
            freeze: BoolParam::new("Freeze", false),
            ext_overlay: BoolParam::new("Ext Overlay", false),
            spec_ch: EnumParam::new("Spectrum Channel", SpecChannelParam::Stereo),
            spec_fft: EnumParam::new("FFT Size", SpecFftSizeParam::Fft4096),
            spec_avg_ms: FloatParam::new(
                "Avg Time",
                1000.0,
                FloatRange::Skewed {
                    factor: FloatRange::skew_factor(-1.5),
                    min: 50.0,
                    max: 4000.0,
                },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(0))
            .with_string_to_value(Arc::new(|s| {
                s.trim().trim_end_matches("ms").trim().parse().ok()
            })),
            spec_smooth: EnumParam::new("Smoothing", SpecSmoothParam::Off),
            spec_tilt: EnumParam::new("Tilt", SpecTiltParam::Db3),
            spec_peak: BoolParam::new("Spectrum Peak", true),
            scope_ch: EnumParam::new("Scope Channel", ScopeChannelParam::Stereo),
            scope_trig: EnumParam::new("Scope Trigger", ScopeTriggerParam::Rising),
            scope_sync: BoolParam::new("Scope Sync", false),
            scope_time_ms: FloatParam::new(
                "Scope Time",
                20.0,
                FloatRange::Skewed {
                    factor: FloatRange::skew_factor(-2.0),
                    min: 0.5,
                    max: 500.0,
                },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(1))
            .with_string_to_value(Arc::new(|s| {
                s.trim().trim_end_matches("ms").trim().parse().ok()
            })),
            scope_time_div: EnumParam::new("Scope Div", ScopeSyncDivParam::Div1_4),
            scope_amp: EnumParam::new("Scope Amp", ScopeAmpParam::X1),
            scope_peak: BoolParam::new("Scope Peak", false),
            vec_mode: EnumParam::new("Vectorscope", VectorscopeModeParam::Lissajous),
            loud_target: EnumParam::new("Target", LoudnessTargetParam::Stream14),
            loud_custom: FloatParam::new(
                "Custom Target",
                -14.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: -3.0,
                },
            )
            .with_unit(" LUFS")
            .with_value_to_string(formatters::v2s_f32_rounded(1))
            .with_string_to_value(Arc::new(|s| {
                s.trim().trim_end_matches("LUFS").trim().parse().ok()
            })),
            loud_auto_rst: BoolParam::new("Auto Reset", true),
        }
    }
}
impl JMeterParams {
    fn snapshot(&self, t: &Transport) -> MeterProcessParams {
        MeterProcessParams {
            freeze: self.freeze.value(),
            ext_overlay: self.ext_overlay.value(),
            spec_ch: self.spec_ch.value().into(),
            spec_fft: self.spec_fft.value().into(),
            spec_avg_ms: self.spec_avg_ms.value(),
            spec_smooth: self.spec_smooth.value().into(),
            spec_tilt: self.spec_tilt.value().into(),
            spec_peak: self.spec_peak.value(),
            scope_ch: self.scope_ch.value().into(),
            scope_trig: self.scope_trig.value().into(),
            scope_sync: self.scope_sync.value(),
            scope_time_ms: self.scope_time_ms.value(),
            scope_time_div: self.scope_time_div.value().into(),
            scope_amp: self.scope_amp.value().into(),
            scope_peak: self.scope_peak.value(),
            vec_mode: self.vec_mode.value().into(),
            loud_target: self.loud_target.value().into(),
            loud_custom: self.loud_custom.value(),
            loud_auto_rst: self.loud_auto_rst.value(),
            tempo: t.tempo.unwrap_or(120.),
            playing: t.playing,
        }
    }
}
pub struct JMeterPlugin {
    params: Arc<JMeterParams>,
    engine: MeterEngine,
}
impl Default for JMeterPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            engine: MeterEngine::new(48000.),
        }
    }
}
const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: NonZeroU32::new(2),
    main_output_channels: NonZeroU32::new(2),
    ..AudioIOLayout::const_default()
};
impl Plugin for JMeterPlugin {
    const NAME: &'static str = "J-METER";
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
        editor::create(self.params.clone(), self.engine.telemetry())
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.engine.initialize(cfg.sample_rate);
        context.set_latency_samples(0);
        true
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let input = buffer.as_slice_immutable();
        let reference = aux.inputs.first().and_then(|b| {
            let v = b.as_slice_immutable();
            let l = v.first()?;
            Some((&l[..], &v.get(1).unwrap_or(l)[..]))
        });
        self.engine.process(
            input[0],
            input[1],
            reference,
            &self.params.snapshot(context.transport()),
        );
        ProcessStatus::Normal
    }
}
impl ClapPlugin for JMeterPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-meter";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Stereo spectrum, waveform and broadcast loudness analyzer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Analyzer,
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for JMeterPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JMeterFxPlug0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Analyzer, Vst3SubCategory::Tools];
}
nih_export_clap!(JMeterPlugin);
nih_export_vst3!(JMeterPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn all_plugin_parameter_ids_are_unique() {
        let p = JMeterParams::default();
        let map = p.param_map();
        assert_eq!(map.len(), 19);
        assert_eq!(
            map.iter()
                .map(|x| &x.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            map.len()
        );
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&p);
    }
    #[derive(Default)]
    struct Host {
        transport: Option<Transport>,
        event: Option<PluginNoteEvent<JMeterPlugin>>,
        latency: Cell<Option<u32>>,
    }
    impl InitContext<JMeterPlugin> for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn execute(&self, _: ()) {
            unreachable!()
        }
        fn set_latency_samples(&self, n: u32) {
            self.latency.set(Some(n))
        }
        fn set_current_voice_capacity(&self, _: u32) {
            unreachable!()
        }
    }
    impl ProcessContext<JMeterPlugin> for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn execute_background(&self, _: ()) {
            unreachable!()
        }
        fn execute_gui(&self, _: ()) {
            unreachable!()
        }
        fn transport(&self) -> &Transport {
            // SAFETY: the pinned framework has a private constructor. Transport only
            // contains bool, f32 and optional primitives or pairs with valid zero bits.
            static STOPPED: Transport = unsafe { std::mem::zeroed() };
            self.transport.as_ref().unwrap_or(&STOPPED)
        }
        fn next_event(&mut self) -> Option<PluginNoteEvent<JMeterPlugin>> {
            self.event.take()
        }
        fn send_event(&mut self, _: PluginNoteEvent<JMeterPlugin>) {
            unreachable!()
        }
        fn set_latency_samples(&self, n: u32) {
            self.latency.set(Some(n))
        }
        fn set_current_voice_capacity(&self, _: u32) {
            unreachable!()
        }
    }
    #[test]
    fn audio_passthrough_is_bit_exact() {
        let mut host = Host::default();
        let mut plugin = JMeterPlugin::default();
        let cfg = BufferConfig {
            sample_rate: 48000.,
            min_buffer_size: None,
            max_buffer_size: 2048,
            process_mode: ProcessMode::Realtime,
        };
        assert!(plugin.initialize(&STEREO, &cfg, &mut host));
        assert_eq!(host.latency.get(), Some(0));
        let mut l = std::array::from_fn::<_, 2048, _>(|i| (i as f32).sin());
        let mut r = l.map(|x| -x);
        let original = [l, r];
        let mut buf = Buffer::default();
        // SAFETY: disjoint channels remain live for all 2048 frames.
        unsafe {
            buf.set_slices(2048, |v| {
                v.push(&mut l);
                v.push(&mut r);
            });
        }
        plugin.process(
            &mut buf,
            &mut AuxiliaryBuffers {
                inputs: &mut [],
                outputs: &mut [],
            },
            &mut host,
        );
        assert_eq!(
            [l, r].map(|x| x.map(f32::to_bits)),
            original.map(|x| x.map(f32::to_bits))
        );
    }
}
