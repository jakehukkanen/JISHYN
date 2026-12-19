mod config;
mod editor;
mod export;
pub mod params;
mod worker;

use jishyn_dsp::{
    FxRackParams, FxRackState, FxType, NUM_MOD_DESTS, PdcDebouncer, ShynkickEngine,
    shynkick_pdc_samples,
};
use nih_plug::prelude::*;
use params::{LoopPreviewParam, ShynkickParams};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use worker::FxProvisionWorker;

// Match the rack alignment history.
const ALIGN_FRAMES: usize = 8192;

const PRESET_NAME: &str = "Init";

pub struct ShynkickPlugin {
    library: Arc<worker::Library>,
    reference: Arc<worker::ReferenceSession>,
    offline: bool,
    playback: jishyn_dsp::ReferenceAuditionState,
    worker: Option<FxProvisionWorker>,
    params: Arc<ShynkickParams>,
    engine: ShynkickEngine,
    rack: FxRackState,
    fx: Box<FxRackParams>,
    pdc: PdcDebouncer,
    rate: f32,
    factor: usize,
    audition: Arc<AtomicBool>,
    direct: Vec<[f32; 2]>,
    cursor: usize,
    wave: Arc<editor::mseg_canvas::Wave>,
    wave_frame: usize,
    wave_len: usize,
    gain: f32,
}

impl Default for ShynkickPlugin {
    fn default() -> Self {
        let config = config::ShynkickConfig::load();
        let params = ShynkickParams::with_live_os(config.default_os_live);
        Self::new(Arc::new(params), config)
    }
}
impl ShynkickPlugin {
    fn new(params: Arc<ShynkickParams>, config: config::ShynkickConfig) -> Self {
        Self {
            library: Arc::new(worker::Library::new(config)),
            reference: Default::default(),
            offline: false,
            playback: Default::default(),
            worker: None,
            params,
            engine: Default::default(),
            rack: FxRackState::new(44100.),
            fx: Box::default(),
            pdc: Default::default(),
            rate: 44100.,
            factor: 1,
            audition: Default::default(),
            direct: vec![[0.; 2]; ALIGN_FRAMES],
            cursor: 0,
            wave: Arc::new(editor::mseg_canvas::Wave::new()),
            wave_frame: 0,
            wave_len: 0,
            gain: 1.,
        }
    }
}

impl ShynkickPlugin {
    fn refresh(&mut self) -> (u32, bool) {
        let p = &self.params;
        self.engine.params = p.snapshot();
        let factor = 1 << p.os.value().to_index();
        if factor != self.factor {
            self.factor = factor;
            self.engine.set_sample_rate(self.rate * factor as f32);
        }
        self.fx.topology = p.routing.fx_topo.value().into();
        if let Ok(order) = p.order.try_lock() {
            self.fx.order = *order;
        }
        let mut masks = [0u32; 3];
        let mut active = false;
        for (mask, (dst, src)) in masks
            .iter_mut()
            .zip(self.fx.buses.iter_mut().zip(p.routing.rack_order()))
        {
            dst.enabled = src.enabled.value();
            dst.muted = src.muted.value();
            dst.level = src.level.value();
            dst.pan = src.pan.value();
            for (i, (slot, param)) in dst.slots.iter_mut().zip(&src.slots).enumerate() {
                *slot = param.to_dsp();
                if slot.fx_type != FxType::Off {
                    active = true;
                    *mask |= 1 << i;
                }
            }
        }
        self.fx.order.reconcile_with_active_mask(masks);
        (self.fx.total_latency_samples(self.rate), active)
    }

    fn latency(&self, rack: u32) -> u32 {
        rack + shynkick_pdc_samples(&self.engine.params, self.rate) as u32
    }

    fn trigger(&mut self, note: u8, velocity: f32) {
        // A host can start rendering on a thread that never ran reset(). Only the
        // ArcSwap snapshot needs permission to initialize thread-local bookkeeping.
        let bank = nih_plug::util::permit_alloc(|| self.params.mseg_bank.reader.snapshot());
        self.engine.trigger(note, velocity, &bank);
        self.wave_frame = 0;
        self.wave_len = (self.rate * self.engine.params.global_len_ms * 0.001) as usize;
        self.wave
            .reset(self.engine.params.global_len_ms, self.wave_len);
    }

    fn render(&mut self, tempo: f32, delay: usize) -> [f32; 2] {
        // Integrate each host frame at the oversampled rate before the host-rate rack.
        let mut buses = [[0.; 2]; 4];
        for _ in 0..self.factor {
            for (bus, input) in buses.iter_mut().zip(self.engine.process_sample()) {
                for (sum, x) in bus.iter_mut().zip(input) {
                    *sum += x / self.factor as f32;
                }
            }
        }
        let [a, b, c, direct] = buses;
        let (l, r) = self.rack.process_buses_sample(
            a.into(),
            b.into(),
            c.into(),
            &self.fx,
            &[0.; NUM_MOD_DESTS],
            tempo,
            None,
        );
        let n = self.direct.len();
        self.direct[self.cursor] = direct;
        let [dl, dr] = self.direct[(self.cursor + n - delay.min(n - 1)) % n];
        self.cursor = (self.cursor + 1) % n;
        [(l + dl) * self.gain, (r + dr) * self.gain]
    }
}

fn loop_hit(mode: LoopPreviewParam, beat: f64, step: f64) -> bool {
    let tick = (beat + 1e-9).floor();
    beat - tick < step - 1e-9
        && match mode {
            LoopPreviewParam::Off => false,
            LoopPreviewParam::Quarter => true,
            LoopPreviewParam::TwoAndFour => tick.rem_euclid(2.) == 1.,
        }
}

impl Plugin for ShynkickPlugin {
    const NAME: &'static str = "SHYNKICK";
    const VENDOR: &'static str = "Jake Hukkanen";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_output_channels: Some(new_nonzero_u32(2)),
        ..AudioIOLayout::const_default()
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self)
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        cfg: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        self.worker = None;
        self.playback = Default::default();
        self.offline = cfg.process_mode == ProcessMode::Offline;
        self.rate = cfg.sample_rate;
        self.params
            .rate
            .store(self.rate.to_bits(), Ordering::Relaxed);
        self.factor = 0;
        self.rack.set_sample_rate(self.rate);
        let (rack, _) = self.refresh();
        self.rack.prepare_for_params(&self.fx);
        let latency = self.latency(rack);
        ctx.set_latency_samples(latency);
        self.pdc.reset_reported(self.rate, latency);
        self.worker = FxProvisionWorker::spawn(
            self.params.clone(),
            self.rack.swap_queue(),
            self.engine.sample_queue(),
            self.rack.convolution_bank(),
            self.reference.clone(),
            self.playback.queue(),
            self.library.clone(),
            self.audition.clone(),
        )
        .ok();
        self.reset();
        self.worker.is_some()
    }
    fn reset(&mut self) {
        self.engine.set_sample_rate(self.rate * self.factor as f32);
        self.playback.begin_block(false, false);
        self.rack.reset();
        self.direct.fill([0.; 2]);
        self.gain = util::db_to_gain(self.params.out_gain.value());
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let (delay, active) = self.refresh();
        if let Some(latency) = self
            .pdc
            .update_block(self.latency(delay), buffer.samples() as u32)
        {
            ctx.set_latency_samples(latency);
        }
        let ab = self.reference.audition.load(Ordering::Acquire);
        // Fail closed when disarmed, including hosts without a transport.
        let blocked = !ab || self.offline || ctx.transport().playing;
        self.playback.begin_block(blocked, ab);
        let reference_gain = self.reference.gain();
        let mode = self.params.loop_mode.value();
        let (tempo, start) = if active || mode != LoopPreviewParam::Off {
            let t = ctx.transport();
            (
                t.tempo.unwrap_or(120.),
                if t.playing { t.pos_beats() } else { None },
            )
        } else {
            (120., None)
        };
        self.library
            .tempo
            .store((tempo as f32).to_bits(), Ordering::Relaxed);
        let step = tempo / (60. * self.rate as f64);
        let root = self.params.root_midi.value() as u8;
        let gain = util::db_to_gain(self.params.out_gain.value());
        let smoothing = 1. - (-200. / self.rate).exp();
        let mut next = ctx.next_event();
        for (i, mut frame) in buffer.iter_samples().enumerate() {
            if i == 0 && self.audition.swap(false, Ordering::AcqRel) {
                if !ab {
                    self.trigger(root, self.params.audition_vel.value());
                } else if !blocked {
                    self.playback
                        .trigger(self.reference.offset(), reference_gain);
                }
            }
            if start.is_some_and(|b| loop_hit(mode, b + i as f64 * step, step)) {
                self.trigger(root, self.params.audition_vel.value());
            }
            while let Some(event) = next {
                if event.timing() > i as u32 {
                    break;
                }
                if let NoteEvent::NoteOn { note, velocity, .. } = event
                    && velocity > 0.
                {
                    self.trigger(note, velocity);
                }
                next = ctx.next_event();
            }
            self.gain += (gain - self.gain) * smoothing;
            let [l, r] = self.render(tempo as f32, delay as usize);
            if self.wave_frame < self.wave_len {
                self.wave.push(self.wave_frame, self.wave_len, [l, r]);
                self.wave_frame += 1;
            }
            // Bypass the rack to keep reference tails out of subsequent host playback.
            let [l, r] = if self.playback.active() {
                self.playback
                    .process_sample(blocked, reference_gain, smoothing)
            } else {
                [l, r]
            };
            *frame.get_mut(0).unwrap() = l;
            *frame.get_mut(1).unwrap() = r;
        }
        ProcessStatus::Normal
    }
}
impl ClapPlugin for ShynkickPlugin {
    const CLAP_ID: &'static str = "com.jishyn.shynkick";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Six-layer drum synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Drum,
        ClapFeature::Stereo,
    ];
}
impl Vst3Plugin for ShynkickPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"ShynKickDrumSyn!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}
nih_export_clap!(ShynkickPlugin);
nih_export_vst3!(ShynkickPlugin);

#[cfg(test)]
mod tests;
