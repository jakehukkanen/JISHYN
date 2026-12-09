//! `j-convolution`: Standalone zero-latency, zero-allocation, zero-drop 2-tier Gardner
//! partitioned Convolution Reverb FX plugin (VST3 + CLAP), powered by `jishyn-dsp`
//! (`ConvolutionStereo`, `ConvolutionBank`) and `jishyn-ui`.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jishyn_dsp::fx::convolution::{
    ConvolutionBank, ConvolutionStereo, ImpulsePrepKey, PreparedImpulse, RawImpulse,
};
use jishyn_dsp::mod_matrix::{FxScopeAccum, FxScopeRing};
use jishyn_dsp::{FxSlotParams, FxType, MAX_FX_STACK};
use jishyn_ui::fx_units::{StandaloneFxConfig, fx_slot_float_param};
use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;

pub mod editor;

#[derive(Params)]
pub struct JConvolutionParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,

    #[persist = "ir_path"]
    pub ir_path: Arc<Mutex<String>>,

    #[id = "en"]
    pub enabled: BoolParam,

    #[id = "stk"]
    pub stack: IntParam,

    #[id = "size"]
    pub size: FloatParam,

    #[id = "decay"]
    pub decay: FloatParam,

    #[id = "predly"]
    pub pre_delay: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "lo_cut"]
    pub low_cut: FloatParam,

    #[id = "hi_cut"]
    pub high_cut: FloatParam,

    #[id = "width"]
    pub width: FloatParam,

    #[id = "ir_gain"]
    pub ir_gain: FloatParam,

    #[id = "rev"]
    pub reverse: BoolParam,

    #[id = "norm"]
    pub normalize: BoolParam,
}

impl Default for JConvolutionParams {
    fn default() -> Self {
        let main_defs = FxSlotParams::default_params_for_type(FxType::Convolution);
        let eq_defs = FxSlotParams::default_eq_params_for_type(FxType::Convolution);
        Self {
            editor_state: editor::default_state(),
            ir_path: Arc::new(Mutex::new(String::new())),
            enabled: BoolParam::new("Bypass / On", true),
            stack: IntParam::new(
                "Stack",
                1,
                IntRange::Linear {
                    min: 1,
                    max: MAX_FX_STACK as i32,
                },
            ),
            size: fx_slot_float_param("Size", main_defs[0], FxType::Convolution, false, 0, 0),
            decay: fx_slot_float_param("Decay", main_defs[1], FxType::Convolution, false, 0, 1),
            pre_delay: fx_slot_float_param(
                "Pre-Delay",
                main_defs[2],
                FxType::Convolution,
                false,
                0,
                2,
            ),
            mix: fx_slot_float_param("Mix", main_defs[3], FxType::Convolution, false, 0, 3),
            low_cut: fx_slot_float_param("Low Cut", eq_defs[0], FxType::Convolution, true, 0, 0),
            high_cut: fx_slot_float_param("High Cut", eq_defs[1], FxType::Convolution, true, 0, 1),
            width: fx_slot_float_param("Width", eq_defs[2], FxType::Convolution, true, 0, 2),
            ir_gain: fx_slot_float_param("IR Gain", eq_defs[3], FxType::Convolution, true, 0, 3),
            reverse: BoolParam::new("Reverse", false),
            normalize: BoolParam::new("Normalize", true),
        }
    }
}

fn resolve_standalone_ir_path(path_str: &str) -> Option<PathBuf> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = PathBuf::from(trimmed);
    if direct.is_file() {
        return Some(direct);
    }
    let fname = Path::new(trimmed).file_name()?.to_str()?;
    let cfg = StandaloneFxConfig::load();
    let dir = cfg.effective_impulses_dir()?;
    find_file_by_name(Path::new(&dir), fname, 0)
}

fn find_file_by_name(dir: &Path, target_name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 8 {
        return None;
    }
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_file_by_name(&p, target_name, depth + 1) {
                return Some(found);
            }
        } else if p
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(p);
        }
    }
    None
}

struct ConvLoaderWorker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ConvLoaderWorker {
    fn spawn(
        params: Arc<JConvolutionParams>,
        conv_bank: Arc<ConvolutionBank>,
        sample_rate_bits: Arc<AtomicU32>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let handle = std::thread::Builder::new()
            .name("j-conv-loader".to_string())
            .spawn(move || {
                let mut cached_path: String = String::new();
                let mut cached_raw: Option<Arc<RawImpulse>> = None;
                let mut last_prepared: Option<(String, ImpulsePrepKey)> = None;

                while !stop_bg.load(Ordering::Acquire) {
                    let sr = f32::from_bits(sample_rate_bits.load(Ordering::Relaxed)).max(1_000.0);
                    let path_str = params
                        .ir_path
                        .lock()
                        .map(|g| g.trim().to_string())
                        .unwrap_or_default();

                    if path_str.is_empty() {
                        if last_prepared.is_some() {
                            conv_bank.set_slot_impulse(0, None);
                            last_prepared = None;
                            cached_path.clear();
                            cached_raw = None;
                        }
                    } else {
                        let prep_key = ImpulsePrepKey::new(
                            params.size.value(),
                            params.decay.value(),
                            params.reverse.value(),
                            params.normalize.value(),
                            sr,
                        );
                        let unchanged = last_prepared
                            .as_ref()
                            .is_some_and(|(p, k)| *p == path_str && *k == prep_key);
                        if !unchanged {
                            if cached_path != path_str || cached_raw.is_none() {
                                cached_path = path_str.clone();
                                cached_raw = resolve_standalone_ir_path(&path_str)
                                    .and_then(|resolved| RawImpulse::load_wav(&resolved).ok())
                                    .map(Arc::new);
                            }
                            if let Some(ref raw) = cached_raw {
                                let ir = PreparedImpulse::prepare(
                                    raw,
                                    sr,
                                    params.size.value(),
                                    params.decay.value(),
                                    params.reverse.value(),
                                    params.normalize.value(),
                                );
                                conv_bank.set_slot_impulse(0, Some(Arc::new(ir)));
                            } else {
                                conv_bank.set_slot_impulse(0, None);
                            }
                            last_prepared = Some((path_str, prep_key));
                        }
                    }

                    conv_bank.drain_garbage();
                    if !stop_bg.load(Ordering::Acquire) {
                        std::thread::park_timeout(Duration::from_millis(25));
                    }
                }
            })
            .ok();
        Self { stop, handle }
    }

    fn wake(&self) {
        if let Some(ref h) = self.handle {
            h.thread().unpark();
        }
    }
}

impl Drop for ConvLoaderWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

pub struct JConvolutionPlugin {
    pub params: Arc<JConvolutionParams>,
    dsp: Box<[ConvolutionStereo; MAX_FX_STACK]>,
    pub conv_bank: Arc<ConvolutionBank>,
    rt_impulse: [Option<Arc<PreparedImpulse>>; 1],
    sample_rate_bits: Arc<AtomicU32>,
    loader_worker: Option<ConvLoaderWorker>,
    pub scope_ring: Arc<FxScopeRing>,
    scope_accum: FxScopeAccum,
}

impl Default for JConvolutionPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(JConvolutionParams::default()),
            dsp: Box::new(std::array::from_fn(|_| ConvolutionStereo::new(44_100.0))),
            conv_bank: Arc::new(ConvolutionBank::new(1)),
            rt_impulse: [None],
            sample_rate_bits: Arc::new(AtomicU32::new(44_100.0_f32.to_bits())),
            loader_worker: None,
            scope_ring: Arc::new(FxScopeRing::default()),
            scope_accum: FxScopeAccum::new(44_100.0),
        }
    }
}

impl Plugin for JConvolutionPlugin {
    const NAME: &'static str = "J-Convolution";
    const VENDOR: &'static str = "JISHYN";
    const URL: &'static str = "https://github.com/jakehukkanen/JISHYN";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.params.editor_state.clone(),
            self.conv_bank.clone(),
            self.scope_ring.clone(),
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        let sr = buffer_config.sample_rate.max(1_000.0);
        self.sample_rate_bits.store(sr.to_bits(), Ordering::Relaxed);
        for stage in self.dsp.iter_mut() {
            stage.set_sample_rate(sr);
        }
        self.scope_accum.set_sample_rate(sr);
        let worker = self.loader_worker.get_or_insert_with(|| {
            ConvLoaderWorker::spawn(
                self.params.clone(),
                self.conv_bank.clone(),
                self.sample_rate_bits.clone(),
            )
        });
        worker.wake();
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
        self.conv_bank.poll_rt(&mut self.rt_impulse);
        let ir = self.rt_impulse[0].as_deref();

        for mut channel_samples in buffer.iter_samples() {
            let enabled = self.params.enabled.value();
            let stack_count = (self.params.stack.value() as usize).clamp(1, MAX_FX_STACK);
            let p = [
                self.params.size.value(),
                self.params.decay.value(),
                self.params.pre_delay.value(),
                self.params.mix.value(),
            ];
            let eq = [
                self.params.low_cut.value(),
                self.params.high_cut.value(),
                self.params.width.value(),
                self.params.ir_gain.value(),
            ];

            let mut iter = channel_samples.iter_mut();
            let Some(l_ref) = iter.next() else { continue };
            let Some(r_ref) = iter.next() else { continue };
            let in_l = *l_ref;
            let in_r = *r_ref;
            let pre_peak = in_l.abs().max(in_r.abs());

            let (mut l, mut r) = (in_l, in_r);
            let mut act = 0.0_f32;
            if enabled {
                for stage in self.dsp.iter_mut().take(stack_count) {
                    let (nl, nr, a) = stage.process(l, r, p, eq, ir);
                    l = nl;
                    r = nr;
                    act = act.max(a);
                }
            }
            *l_ref = l;
            *r_ref = r;
            let post_peak = l.abs().max(r.abs());
            self.scope_accum
                .push_peaks(pre_peak, post_peak, act, &self.scope_ring);
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for JConvolutionPlugin {
    const CLAP_ID: &'static str = "com.jishyn.j-convolution";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-latency partitioned Convolution Reverb FX unit from JISHYN");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Reverb,
    ];
}

impl Vst3Plugin for JConvolutionPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"JishynJConv00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nih_export_clap!(JConvolutionPlugin);
nih_export_vst3!(JConvolutionPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn j_convolution_params_text_roundtrip() {
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(&JConvolutionParams::default());
    }
}
