//! Multiband stereo curve dynamics with an optional mono or stereo detector input.
#![allow(semicolon_in_expressions_from_non_local_macros)]
mod editor;

use arc_swap::ArcSwap;
use jishyn_dsp::{
    BakedTransferLut, FxSlotParams, FxType, MbBandSettings, MbCompTelemetry, MbCurveCompParams,
    MultibandCurveComp, PdcDebouncer, TransferCurve,
};
use jishyn_ui::{
    fx_units::{
        StandaloneFxConfig,
        comp::default_norm,
        expanded_standalone_default_state, fx_slot_float_param,
        params::{
            CurveDynamicsModeParam, CurvePolarityModeParam, DetectorFilterModeParam,
            MbBandCountParam,
        },
    },
    tokens::{MBCOMP_WINDOW_H, MBCOMP_WINDOW_W},
};
use nih_plug::{params::persist::PersistentField, prelude::*};
use nih_plug_vizia::ViziaState;
use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex},
};

struct Published {
    curve: [TransferCurve; 5],
    table: [BakedTransferLut; 5],
}
impl Published {
    fn new(curve: [TransferCurve; 5]) -> Self {
        Self {
            curve,
            table: curve.map(|c| c.bake()),
        }
    }
}
struct CurveState {
    current: ArcSwap<Published>,
    retired: Mutex<Vec<Arc<Published>>>,
}
impl CurveState {
    fn publish(&self, curve: [TransferCurve; 5]) {
        // Keep any table borrowed by a render callback alive until a later writer reclaims it.
        let old = self.current.swap(Arc::new(Published::new(curve)));
        let mut retired = self.retired.lock().unwrap();
        retired.push(old);
        retired.retain(|p| Arc::strong_count(p) > 1);
    }
}
impl<'a> PersistentField<'a, [TransferCurve; 5]> for CurveState {
    fn set(&self, curve: [TransferCurve; 5]) {
        self.publish(curve)
    }
    fn map<F: Fn(&[TransferCurve; 5]) -> R, R>(&self, f: F) -> R {
        f(&self.current.load().curve)
    }
}

#[derive(Params)]
pub struct BandParams {
    #[id = "solo"]
    solo: BoolParam,
    #[id = "mute"]
    mute: BoolParam,
    #[id = "en"]
    en: BoolParam,
    #[id = "mode"]
    mode: EnumParam<CurveDynamicsModeParam>,
    #[id = "pol"]
    pol: EnumParam<CurvePolarityModeParam>,
    #[id = "dc"]
    dc: BoolParam,
    #[id = "in_gain"]
    in_gain: FloatParam,
    #[id = "atk"]
    atk: FloatParam,
    #[id = "rel"]
    rel: FloatParam,
    #[id = "mix"]
    mix: FloatParam,
    #[id = "out_gain"]
    out_gain: FloatParam,
    #[id = "rms"]
    rms: FloatParam,
    #[id = "width"]
    width: FloatParam,
    #[id = "sc_gain"]
    sc_gain: FloatParam,
    #[id = "look"]
    look: FloatParam,
    #[id = "sc_freq"]
    sc_freq: FloatParam,
    #[id = "link"]
    link: FloatParam,
    #[id = "sc_flt"]
    sc_flt: EnumParam<DetectorFilterModeParam>,
}
impl Default for BandParams {
    fn default() -> Self {
        let knob =
            |name: &str, i| fx_slot_float_param(name, default_norm(i), FxType::Comp, false, 0, i);
        Self {
            solo: BoolParam::new("Solo", false),
            mute: BoolParam::new("Mute", false),
            en: BoolParam::new("Enabled", true),
            mode: EnumParam::new("Mode", CurveDynamicsModeParam::Comp),
            pol: EnumParam::new("Polarity", CurvePolarityModeParam::Sym),
            dc: BoolParam::new("DC Block", true),
            in_gain: knob("Input Gain", 0),
            atk: knob("Attack", 1),
            rel: knob("Release", 2),
            mix: knob("Mix", 3),
            out_gain: knob("Output Gain", 4),
            rms: knob("RMS", 5),
            width: knob("Width", 6),
            sc_gain: knob("Sidechain Gain", 7),
            look: knob("Lookahead", 8),
            sc_freq: knob("Sidechain Frequency", 9),
            link: knob("Link", 10),
            sc_flt: EnumParam::new("Sidechain Filter", DetectorFilterModeParam::Off),
        }
    }
}
impl BandParams {
    fn values(&self) -> [&FloatParam; 11] {
        [
            &self.in_gain,
            &self.atk,
            &self.rel,
            &self.mix,
            &self.out_gain,
            &self.rms,
            &self.width,
            &self.sc_gain,
            &self.look,
            &self.sc_freq,
            &self.link,
        ]
    }
    fn settings(&self, curve: TransferCurve) -> MbBandSettings {
        MbBandSettings {
            curve,
            values: self.values().map(|p| p.value()),
            mode: self.mode.value().into(),
            polarity: self.pol.value().into(),
            filter: self.sc_flt.value().into(),
            enabled: self.en.value(),
            dc: self.dc.value(),
            solo: self.solo.value(),
            mute: self.mute.value(),
        }
    }
}
#[derive(Params)]
pub struct JMbCompParams {
    #[persist = "editor-state"]
    editor_state: Arc<ViziaState>,
    #[persist = "curves"]
    curves: CurveState,
    #[id = "en"]
    en: BoolParam,
    #[id = "bands"]
    band_count: EnumParam<MbBandCountParam>,
    #[id = "xov1"]
    xov1: FloatParam,
    #[id = "xov2"]
    xov2: FloatParam,
    #[id = "xov3"]
    xov3: FloatParam,
    #[id = "out_gain"]
    out_gain: FloatParam,
    #[id = "mix"]
    mix: FloatParam,
    #[id = "ext_sc"]
    ext_sc: BoolParam,
    #[id = "sc_listen"]
    sc_listen: BoolParam,
    #[nested(id_prefix = "b1", group = "Band 1")]
    band1: BandParams,
    #[nested(id_prefix = "b2", group = "Band 2")]
    band2: BandParams,
    #[nested(id_prefix = "b3", group = "Band 3")]
    band3: BandParams,
    #[nested(id_prefix = "b4", group = "Band 4")]
    band4: BandParams,
    #[nested(id_prefix = "mstr", group = "Master")]
    master: BandParams,
}
impl Default for JMbCompParams {
    fn default() -> Self {
        let curve = TransferCurve {
            floor: StandaloneFxConfig::load().default_curve_floor_db,
            ..Default::default()
        };
        let ty = FxType::MultibandComp;
        let defaults = FxSlotParams::default_params_for_type(ty);
        let knob = |name: &str, i: usize| {
            fx_slot_float_param(
                name,
                if i == 4 { 0.5 } else { defaults[i] },
                ty,
                false,
                0,
                i,
            )
        };
        Self {
            editor_state: expanded_standalone_default_state(MBCOMP_WINDOW_W, MBCOMP_WINDOW_H),
            curves: CurveState {
                current: ArcSwap::from_pointee(Published::new([curve; 5])),
                retired: Default::default(),
            },
            en: BoolParam::new("Enabled", true),
            band_count: EnumParam::new("Bands", MbBandCountParam::Three),
            xov1: knob("XOV 1", 0),
            xov2: knob("XOV 2", 1),
            xov3: knob("XOV 3", 2),
            mix: knob("Global Mix", 3),
            out_gain: knob("Output Gain", 4),
            ext_sc: BoolParam::new("External Sidechain", false),
            sc_listen: BoolParam::new("Sidechain Listen", false),
            band1: Default::default(),
            band2: Default::default(),
            band3: Default::default(),
            band4: Default::default(),
            master: Default::default(),
        }
    }
}
impl JMbCompParams {
    fn bands(&self) -> [&BandParams; 5] {
        [
            &self.band1,
            &self.band2,
            &self.band3,
            &self.band4,
            &self.master,
        ]
    }
    fn snapshot(&self) -> MbCurveCompParams {
        let [a, b, c, d, mut master] = self.bands().map(|band| {
            let mut p = band.settings(Default::default()).params();
            p.external_sc = self.ext_sc.value();
            p
        });
        master.sc_listen = self.sc_listen.value();
        MbCurveCompParams {
            count: self.band_count.value().into(),
            xover_hz: [
                jishyn_dsp::mb_comp_xover1_hz(self.xov1.value()),
                jishyn_dsp::mb_comp_xover2_hz(self.xov2.value()),
                jishyn_dsp::mb_comp_xover3_hz(self.xov3.value()),
            ],
            bands: [a, b, c, d],
            master,
            mix: self.mix.value(),
        }
    }
    fn latency(&self, p: &MbCurveCompParams, sr: f32) -> u32 {
        if self.en.value() {
            p.latency_samples(sr)
        } else {
            0
        }
    }
}
pub struct JMbCompPlugin {
    params: Arc<JMbCompParams>,
    band: MultibandCurveComp,
    meters: Arc<MbCompTelemetry>,
    pdc: PdcDebouncer,
    rate: f32,
}
impl Default for JMbCompPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            meters: Default::default(),
            band: MultibandCurveComp::new(48000.),
            pdc: Default::default(),
            rate: 48000.,
        }
    }
}
const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: NonZeroU32::new(2),
    main_output_channels: NonZeroU32::new(2),
    ..AudioIOLayout::const_default()
};
impl Plugin for JMbCompPlugin {
    const NAME: &'static str = "J-MBCOMP";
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
        editor::create(self.params.clone(), self.meters.clone())
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.rate = cfg.sample_rate;
        self.band.set_sample_rate(self.rate);
        let latency = self.params.latency(&self.params.snapshot(), self.rate);
        context.set_latency_samples(latency);
        self.pdc.reset_reported(self.rate, latency);
        true
    }
    fn reset(&mut self) {
        self.band.reset();
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let p = self.params.snapshot();
        if let Some(n) = self
            .pdc
            .update_block(self.params.latency(&p, self.rate), buffer.samples() as u32)
        {
            context.set_latency_samples(n);
        }
        if !self.params.en.value() {
            return ProcessStatus::Normal;
        }
        let gain = 10f32.powf(jishyn_dsp::curve_gain_db(self.params.out_gain.value()) / 20.);
        let key = aux
            .inputs
            .first()
            .filter(|_| p.master.external_sc)
            .and_then(|b| {
                let channels = b.as_slice_immutable();
                let l = channels.first()?;
                Some((&l[..], &channels.get(1).unwrap_or(l)[..]))
            });
        let curve = nih_plug::util::permit_alloc(|| self.params.curves.current.load());
        for (i, mut frame) in buffer.iter_samples().enumerate() {
            let mut ch = frame.iter_mut();
            let (Some(l), Some(r)) = (ch.next(), ch.next()) else {
                continue;
            };
            let (dl, dr) = key.map_or((*l, *r), |(left, right)| {
                (
                    left.get(i).copied().unwrap_or(0.0),
                    right.get(i).copied().unwrap_or(0.0),
                )
            });
            (*l, *r) = self.band.process_metered(
                [*l, *r],
                [dl, dr],
                &p,
                curve.table.each_ref(),
                gain,
                Some(&self.meters),
            );
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for JMbCompPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-mbcomp";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Multiband stereo curve dynamics and waveshaping");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for JMbCompPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JMbCompFxPlug001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}
nih_export_clap!(JMbCompPlugin);
nih_export_vst3!(JMbCompPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use jishyn_dsp::{CurveFloorDb, TransferCurvePreset};
    use std::cell::Cell;
    #[derive(Default)]
    struct Host {
        latency: Cell<Option<u32>>,
    }
    impl InitContext<JMbCompPlugin> for Host {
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
    impl ProcessContext<JMbCompPlugin> for Host {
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
            unreachable!()
        }
        fn next_event(&mut self) -> Option<PluginNoteEvent<JMbCompPlugin>> {
            None
        }
        fn send_event(&mut self, _: PluginNoteEvent<JMbCompPlugin>) {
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
    fn text_and_curve_roundtrip() {
        let p = JMbCompParams::default();
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&p);
        let c = TransferCurvePreset::Glue4to1.to_curve(CurveFloorDb::Db72);
        p.curves.publish([c; 5]);
        let restored = JMbCompParams::default();
        restored.deserialize_fields(&p.serialize_fields());
        assert_eq!(restored.curves.current.load().curve, [c; 5]);
        assert_eq!(restored.curves.current.load().table[4], c.bake());
    }
    fn block(plugin: &mut JMbCompPlugin, host: &mut Host, stereo: bool) -> f32 {
        block_with_key(plugin, host, stereo, 1000)
    }
    fn block_with_key(
        plugin: &mut JMbCompPlugin,
        host: &mut Host,
        stereo: bool,
        key_samples: usize,
    ) -> f32 {
        let mut l = [0.02; 1000];
        let mut r = l;
        let mut key_l = [1.; 1000];
        let mut key_r = key_l;
        let mut main = Buffer::default();
        let mut key = Buffer::default();
        // SAFETY: disjoint arrays are live for the complete block.
        unsafe {
            main.set_slices(1000, |v| {
                v.push(&mut l);
                v.push(&mut r);
            });
            key.set_slices(key_samples, |v| {
                v.push(&mut key_l[..key_samples]);
                if stereo {
                    v.push(&mut key_r[..key_samples]);
                }
            });
        }
        plugin.process(
            &mut main,
            &mut AuxiliaryBuffers {
                inputs: &mut [key],
                outputs: &mut [],
            },
            host,
        );
        assert!(l.iter().chain(&r).all(|s| s.is_finite()));
        l[999]
    }
    #[test]
    fn empty_and_short_external_sidechains_keep_output_finite() {
        for stereo in [true, false] {
            let mut plugin = JMbCompPlugin::default();
            let mut host = Host::default();
            Arc::get_mut(&mut plugin.params).unwrap().ext_sc = BoolParam::new("External", true);
            for key_samples in [0, 64] {
                block_with_key(&mut plugin, &mut host, stereo, key_samples);
            }
        }
    }
    #[test]
    fn aux_ducks_both_layouts() {
        for stereo in [true, false] {
            let mut plugin = JMbCompPlugin::default();
            let mut host = Host::default();
            plugin
                .params
                .curves
                .publish([TransferCurvePreset::Brickwall.to_curve(CurveFloorDb::Db96); 5]);
            let dry = block(&mut plugin, &mut host, stereo);
            Arc::get_mut(&mut plugin.params).unwrap().ext_sc = BoolParam::new("External", true);
            for _ in 0..8 {
                block(&mut plugin, &mut host, stereo);
            }
            assert!(block(&mut plugin, &mut host, stereo) < dry * 0.9);
        }
    }
    #[test]
    fn mixed_comp_shape_pdc() {
        let mut plugin = JMbCompPlugin::default();
        let mut host = Host::default();
        let params = Arc::get_mut(&mut plugin.params).unwrap();
        params.master.look = fx_slot_float_param("Look", 0.25, FxType::Comp, false, 0, 8);
        params.band2.mode = EnumParam::new("Mode", CurveDynamicsModeParam::Shape);
        params.band2.look = fx_slot_float_param("Look", 1., FxType::Comp, false, 0, 8);
        params.band1.look = fx_slot_float_param("Look", 0.5, FxType::Comp, false, 0, 8);
        let cfg = BufferConfig {
            sample_rate: 48000.,
            min_buffer_size: None,
            max_buffer_size: 1000,
            process_mode: ProcessMode::Realtime,
        };
        assert!(plugin.initialize(&STEREO, &cfg, &mut host));
        assert_eq!(host.latency.take(), Some(360));
        for (mode, n) in [
            (CurveDynamicsModeParam::Shape, 120),
            (CurveDynamicsModeParam::Comp, 360),
        ] {
            Arc::get_mut(&mut plugin.params).unwrap().band1.mode = EnumParam::new("Mode", mode);
            for _ in 0..11 {
                block(&mut plugin, &mut host, true);
            }
            assert_eq!(host.latency.take(), None);
            block(&mut plugin, &mut host, true);
            assert_eq!(host.latency.take(), Some(n));
        }
    }

    #[test]
    fn mixed_modes_align_bands_and_parallel_dry_with_master() {
        let mut params = JMbCompParams::default();
        params.band2.mode = EnumParam::new("Mode", CurveDynamicsModeParam::Shape);
        params.band2.look = fx_slot_float_param("Look", 1., FxType::Comp, false, 0, 8);
        params.band4.look = fx_slot_float_param("Look", 1., FxType::Comp, false, 0, 8);
        params.mix = fx_slot_float_param("Mix", 0.6, FxType::MultibandComp, false, 0, 3);
        let reference = params.snapshot();
        params.band1.look = fx_slot_float_param("Look", 0.5, FxType::Comp, false, 0, 8);
        params.master.look = fx_slot_float_param("Look", 0.25, FxType::Comp, false, 0, 8);
        let aligned = params.snapshot();
        let mut a = MultibandCurveComp::new(48000.);
        let mut b = MultibandCurveComp::new(48000.);
        let tables = params.curves.current.load();
        assert_eq!(a.latency_samples(&reference), 0);
        assert_eq!(b.latency_samples(&aligned), 360);
        for i in 0..3000 {
            let x = if i == 360 { 0.5 } else { 0. };
            let y = if i == 0 { 0.5 } else { 0. };
            let expected = a.process_sample(x, x, 0., 0., &reference, tables.table.each_ref());
            let actual = b.process_sample(y, y, 0., 0., &aligned, tables.table.each_ref());
            assert!((actual.0 - expected.0).abs() < 1e-6);
        }
    }

    #[test]
    fn stable_bands_across_count_changes() {
        let mut p = JMbCompParams::default();
        p.band1.solo = BoolParam::new("Solo", true);
        p.band2.mode = EnumParam::new("Mode", CurveDynamicsModeParam::Shape);
        let curves =
            std::array::from_fn(|i| TransferCurvePreset::ALL[i].to_curve(CurveFloorDb::Db72));
        p.curves.publish(curves);
        let ids = |p: &JMbCompParams| {
            p.param_map()
                .into_iter()
                .map(|(id, _, _)| id)
                .collect::<Vec<_>>()
        };
        let original = ids(&p);
        for count in [MbBandCountParam::Four, MbBandCountParam::Three] {
            p.band_count = EnumParam::new("Bands", count);
            let state = p.snapshot();
            assert!(state.bands[0].solo);
            assert_eq!(state.bands[1].mode, jishyn_dsp::CurveDynamicsMode::Shape);
            assert_eq!(ids(&p), original);
            assert_eq!(p.curves.current.load().curve, curves);
        }
    }
}
