//! Stereo curve dynamics with an optional mono or stereo detector input.
#![allow(semicolon_in_expressions_from_non_local_macros)]
mod editor;

use arc_swap::ArcSwap;
use jishyn_dsp::{
    BakedTransferLut, CurveBandParams, CurveCompBand, FxSlotParams, FxType, PdcDebouncer,
    TransferCurve,
};
use jishyn_ui::{
    fx_units::{
        StandaloneFxConfig,
        comp::default_norm,
        expanded_standalone_default_state, fx_slot_float_param,
        params::{CurveDynamicsModeParam, CurvePolarityModeParam, DetectorFilterModeParam},
    },
    tokens::{COMP_WINDOW_H, COMP_WINDOW_W},
};
use nih_plug::{params::persist::PersistentField, prelude::*};
use nih_plug_vizia::ViziaState;
use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex},
};

struct Published {
    curve: TransferCurve,
    table: BakedTransferLut,
}
impl Published {
    fn new(curve: TransferCurve) -> Self {
        Self {
            curve,
            table: curve.bake(),
        }
    }
}
struct CurveState {
    current: ArcSwap<Published>,
    retired: Mutex<Vec<Arc<Published>>>,
}
impl CurveState {
    fn publish(&self, curve: TransferCurve) {
        // Keep any table borrowed by a render callback alive until a later writer reclaims it.
        let old = self.current.swap(Arc::new(Published::new(curve)));
        let mut retired = self.retired.lock().unwrap();
        retired.push(old);
        retired.retain(|p| Arc::strong_count(p) > 1);
    }
}
impl<'a> PersistentField<'a, TransferCurve> for CurveState {
    fn set(&self, curve: TransferCurve) {
        self.publish(curve)
    }
    fn map<F: Fn(&TransferCurve) -> R, R>(&self, f: F) -> R {
        f(&self.current.load().curve)
    }
}

#[derive(Params)]
pub struct JCompParams {
    #[persist = "editor-state"]
    editor_state: Arc<ViziaState>,
    #[persist = "curve"]
    curve: CurveState,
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
    #[id = "ext_sc"]
    ext_sc: BoolParam,
    #[id = "sc_listen"]
    sc_listen: BoolParam,
    #[id = "sc_flt"]
    sc_flt: EnumParam<DetectorFilterModeParam>,
}
impl Default for JCompParams {
    fn default() -> Self {
        let curve = TransferCurve {
            floor: StandaloneFxConfig::load().default_curve_floor_db,
            ..Default::default()
        };
        let knob =
            |name: &str, i| fx_slot_float_param(name, default_norm(i), FxType::Comp, false, 0, i);
        Self {
            editor_state: expanded_standalone_default_state(COMP_WINDOW_W, COMP_WINDOW_H),
            curve: CurveState {
                current: ArcSwap::from_pointee(Published::new(curve)),
                retired: Default::default(),
            },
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
            ext_sc: BoolParam::new("External Sidechain", false),
            sc_listen: BoolParam::new("Sidechain Listen", false),
            sc_flt: EnumParam::new("Sidechain Filter", DetectorFilterModeParam::Off),
        }
    }
}
impl JCompParams {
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
    fn snapshot(&self) -> CurveBandParams {
        let slot = FxSlotParams {
            fx_type: FxType::Comp,
            enabled: self.en.value(),
            comp_mode: self.mode.value().into(),
            comp_polarity: self.pol.value().into(),
            comp_dc_block: self.dc.value(),
            comp_sc_filter: self.sc_flt.value().into(),
            ..Default::default()
        };
        let v = self.values().map(|p| p.value());
        let mut p = slot.comp_params(
            [v[0], v[1], v[2], v[3]],
            [v[4], v[5], v[6], v[7]],
            [v[8], v[9], v[10], 0.],
        );
        p.external_sc = self.ext_sc.value();
        p.sc_listen = p.enabled && self.sc_listen.value();
        p
    }
}
pub struct JCompPlugin {
    params: Arc<JCompParams>,
    band: CurveCompBand,
    pdc: PdcDebouncer,
    rate: f32,
}
impl Default for JCompPlugin {
    fn default() -> Self {
        Self {
            params: Arc::default(),
            band: CurveCompBand::new(48000.),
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
impl Plugin for JCompPlugin {
    const NAME: &'static str = "J-COMP";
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
        editor::create(self.params.clone(), self.band.telemetry.clone())
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.rate = cfg.sample_rate;
        self.band.set_sample_rate(self.rate);
        let latency = self.params.snapshot().latency_samples(self.rate);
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
            .update_block(p.latency_samples(self.rate), buffer.samples() as u32)
        {
            context.set_latency_samples(n);
        }
        let key = aux.inputs.first().filter(|_| p.external_sc).and_then(|b| {
            let channels = b.as_slice_immutable();
            let l = channels.first()?;
            Some((&l[..], &channels.get(1).unwrap_or(l)[..]))
        });
        let curve = nih_plug::util::permit_alloc(|| self.params.curve.current.load());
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
            (*l, *r) = self.band.process_sample(*l, *r, dl, dr, &p, &curve.table);
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for JCompPlugin {
    const CLAP_ID: &'static str = "com.jakehukkanen.j-comp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo curve dynamics and waveshaping");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for JCompPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JCompFxPlug00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}
nih_export_clap!(JCompPlugin);
nih_export_vst3!(JCompPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use jishyn_dsp::{CurveFloorDb, TransferCurvePreset};
    use std::cell::Cell;
    #[derive(Default)]
    struct Host {
        latency: Cell<Option<u32>>,
    }
    impl InitContext<JCompPlugin> for Host {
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
    impl ProcessContext<JCompPlugin> for Host {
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
        fn next_event(&mut self) -> Option<PluginNoteEvent<JCompPlugin>> {
            None
        }
        fn send_event(&mut self, _: PluginNoteEvent<JCompPlugin>) {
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
        let p = JCompParams::default();
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&p);
        let c = TransferCurvePreset::Glue4to1.to_curve(CurveFloorDb::Db72);
        p.curve.publish(c);
        let restored = JCompParams::default();
        restored.deserialize_fields(&p.serialize_fields());
        assert_eq!(restored.curve.current.load().curve, c);
        assert_eq!(restored.curve.current.load().table, c.bake());
    }
    fn block(plugin: &mut JCompPlugin, host: &mut Host, stereo: bool) -> f32 {
        block_with_key(plugin, host, stereo, 1000)
    }
    fn block_with_key(
        plugin: &mut JCompPlugin,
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
            let mut plugin = JCompPlugin::default();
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
            let mut plugin = JCompPlugin::default();
            let mut host = Host::default();
            plugin
                .params
                .curve
                .publish(TransferCurvePreset::Brickwall.to_curve(CurveFloorDb::Db96));
            let dry = block(&mut plugin, &mut host, stereo);
            Arc::get_mut(&mut plugin.params).unwrap().ext_sc = BoolParam::new("External", true);
            for _ in 0..8 {
                block(&mut plugin, &mut host, stereo);
            }
            assert!(block(&mut plugin, &mut host, stereo) < dry * 0.9);
        }
    }
    #[test]
    fn comp_shape_pdc() {
        let mut plugin = JCompPlugin::default();
        let mut host = Host::default();
        Arc::get_mut(&mut plugin.params).unwrap().look =
            fx_slot_float_param("Look", 0.5, FxType::Comp, false, 0, 8);
        let cfg = BufferConfig {
            sample_rate: 48000.,
            min_buffer_size: None,
            max_buffer_size: 1000,
            process_mode: ProcessMode::Realtime,
        };
        assert!(plugin.initialize(&STEREO, &cfg, &mut host));
        assert_eq!(host.latency.take(), Some(240));
        for (mode, n) in [
            (CurveDynamicsModeParam::Shape, 0),
            (CurveDynamicsModeParam::Comp, 240),
        ] {
            Arc::get_mut(&mut plugin.params).unwrap().mode = EnumParam::new("Mode", mode);
            for _ in 0..11 {
                block(&mut plugin, &mut host, true);
            }
            assert_eq!(host.latency.take(), None);
            block(&mut plugin, &mut host, true);
            assert_eq!(host.latency.take(), Some(n));
        }
    }
}
