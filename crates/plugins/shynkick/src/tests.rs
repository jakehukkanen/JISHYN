use super::*;
use jishyn_dsp::LayerKind::*;
use std::cell::Cell;

#[test]
fn parameter_roundtrips() {
    jishyn_ui::fx_units::assert_all_params_text_roundtrip(&ShynkickParams::default());
    let p = ShynkickParams::default();
    let map = p.param_map();
    let ids = map
        .iter()
        .map(|x| x.0.as_str())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), map.len());
    for id in [
        "l0_kind",
        "l5_pitch_link",
        "fx_topo",
        "bus_a_en",
        "bus_b_en",
        "bus_c_en",
    ] {
        assert!(ids.contains(id), "{id}");
    }
    assert_eq!(p.root_midi.to_string(), "C2");
    p.sample_paths.lock().unwrap()[1] = "hits/test.wav".into();
    let fields = p.serialize_fields();
    let restored = ShynkickParams::default();
    restored.deserialize_fields(&fields);
    assert_eq!(fields, restored.serialize_fields());
}

#[test]
fn default_layer_pool() {
    assert_eq!(
        ShynkickParams::default().snapshot().layers.map(|l| l.kind),
        [Osc, Sampler, Off, Off, Off, Off]
    );
}

#[test]
fn loop_boundaries() {
    let step = 2. / 48000.;
    for beat in 0..8 {
        let t = beat as f64;
        assert!(loop_hit(LoopPreviewParam::Quarter, t, step));
        assert!(!loop_hit(LoopPreviewParam::Quarter, t + step, step));
        assert_eq!(
            loop_hit(LoopPreviewParam::TwoAndFour, t, step),
            beat % 2 == 1
        );
        assert!(!loop_hit(LoopPreviewParam::Off, t, step));
    }
}

#[test]
fn sampler_ranges_match_dsp() {
    for layer in ShynkickParams::default().layers() {
        for (param, min, max) in [
            (&layer.smp_fi, 0., 20.),
            (&layer.smp_fo, 0., 50.),
            (&layer.smp_hp, 20., 2000.),
            (&layer.smp_lp, 1000., 20000.),
        ] {
            assert_eq!(param.preview_plain(0.), min);
            assert_eq!(param.preview_plain(1.), max);
        }
    }
}

#[test]
fn lane_routes() {
    use jishyn_ui::fx_rack::params::FxBusTopologyParam::*;
    use params::LayerBusDestParam::{BusA, BusB, BusC};
    let mut p = ShynkickPlugin::default();
    // Exercise both parameter mapping and audio inputs through the plugin.
    for (topology, a_to_b, a_to_c, b_to_c) in [
        (Parallel, false, false, false),
        (Serial, true, false, false),
        (SerialAll, true, true, true),
        (ABToC, false, true, true),
        (AToC, false, true, false),
        (BToC, false, false, true),
    ] {
        for (source, mute, blocked) in [
            (BusA, BusB, a_to_b),
            (BusA, BusC, a_to_c),
            (BusB, BusC, b_to_c),
            (BusC, BusA, false),
        ] {
            let params = Arc::get_mut(&mut p.params).unwrap();
            params.l0.bus = EnumParam::new("Bus", source);
            let routing = &mut params.routing;
            routing.fx_topo = EnumParam::new("Routing", topology);
            routing.bus_a.muted = BoolParam::new("Mute", mute == BusA);
            routing.bus_b.muted = BoolParam::new("Mute", mute == BusB);
            routing.bus_c.muted = BoolParam::new("Mute", mute == BusC);
            p.refresh();
            p.reset();
            p.trigger(36, 1.);
            let audible = (0..128).any(|_| p.render(120., 0)[0].abs() > 1e-5);
            assert_eq!(audible, !blocked, "{topology:?} {source:?} {mute:?}");
        }
    }
}

#[derive(Default)]
struct Host {
    transport: Option<Transport>,
    event: Option<PluginNoteEvent<ShynkickPlugin>>,
    latency: Cell<Option<u32>>,
}
impl InitContext<ShynkickPlugin> for Host {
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
impl ProcessContext<ShynkickPlugin> for Host {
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
    fn next_event(&mut self) -> Option<PluginNoteEvent<ShynkickPlugin>> {
        self.event.take()
    }
    fn send_event(&mut self, _: PluginNoteEvent<ShynkickPlugin>) {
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
fn headless_process_and_pdc() {
    let mut host = Host {
        event: Some(NoteEvent::NoteOn {
            timing: 16,
            voice_id: None,
            channel: 0,
            note: 36,
            velocity: 1.,
        }),
        ..Default::default()
    };
    let mut plugin = ShynkickPlugin::default();
    Arc::get_mut(&mut plugin.params).unwrap().l1.smp_off = FloatParam::new(
        "Offset ms",
        -10.,
        FloatRange::Linear {
            min: -50.,
            max: 100.,
        },
    );
    let cfg = BufferConfig {
        sample_rate: 48000.,
        min_buffer_size: None,
        max_buffer_size: 1000,
        process_mode: ProcessMode::Realtime,
    };
    assert!(plugin.initialize(&ShynkickPlugin::AUDIO_IO_LAYOUTS[0], &cfg, &mut host));
    assert_eq!(
        shynkick_pdc_samples(&plugin.engine.params, cfg.sample_rate),
        480
    );
    assert_eq!(host.latency.take(), Some(480));
    let mut left = [0.; 1000];
    let mut right = [0.; 1000];
    let mut buf = Buffer::default();
    // SAFETY: both channels are disjoint, live for the buffer lifetime and have 1000 frames.
    unsafe {
        buf.set_slices(1000, |channels| {
            channels.push(&mut left);
            channels.push(&mut right);
        });
    }
    let mut aux = AuxiliaryBuffers {
        inputs: &mut [],
        outputs: &mut [],
    };
    let mut render = |p: &mut ShynkickPlugin, h: &mut Host, first: bool| {
        assert_no_alloc::assert_no_alloc(|| {
            p.process(&mut buf, &mut aux, h);
        });
        if first {
            for channel in buf.as_slice_immutable() {
                assert!(channel[..496].iter().all(|x| *x == 0.));
                assert!(channel[496..].iter().any(|x| x.abs() > 1e-5));
            }
        }
    };
    // Hosts may initialize on a control thread and render the first note elsewhere.
    std::thread::scope(|scope| {
        scope
            .spawn(|| render(&mut plugin, &mut host, true))
            .join()
            .unwrap();
    });
    assert_eq!(host.latency.take(), None);
    // Simulate a host replacing the parameter bank with a zero-offset patch.
    plugin.params = Default::default();
    for _ in 0..11 {
        render(&mut plugin, &mut host, false);
        assert_eq!(host.latency.take(), None);
    }
    render(&mut plugin, &mut host, false);
    assert_eq!(host.latency.take(), Some(0));
    assert!(left.iter().chain(&right).all(|x| x.is_finite()));
    assert!(left.iter().any(|x| x.abs() > 1e-5));
}

#[test]
fn factory_bank_assert_process_allocs() {
    for (i, name) in presets::NAMES.iter().enumerate() {
        let params = Arc::new(presets::factory(i));
        assert_eq!(params.keytrack.value(), *name == "Deep 808 Sub");
        assert_eq!(&*params.preset_name.lock().unwrap(), name);
        assert!(
            params
                .sample_paths
                .lock()
                .unwrap()
                .iter()
                .all(|p| p.as_os_str().is_empty())
        );
        let mut plugin = ShynkickPlugin::new(params, Default::default());
        let mut host = Host::default();
        let cfg = BufferConfig {
            sample_rate: 48000.,
            min_buffer_size: None,
            max_buffer_size: 2048,
            process_mode: ProcessMode::Realtime,
        };
        assert!(plugin.initialize(&ShynkickPlugin::AUDIO_IO_LAYOUTS[0], &cfg, &mut host));
        for note in [36, 41] {
            plugin.reset();
            host.event = Some(NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 1.,
            });
            let mut left = [0.; 2048];
            let mut right = [0.; 2048];
            let mut buf = Buffer::default();
            // SAFETY: disjoint channel buffers outlive buf.
            unsafe {
                buf.set_slices(2048, |channels| {
                    channels.push(&mut left);
                    channels.push(&mut right);
                });
            }
            let mut aux = AuxiliaryBuffers {
                inputs: &mut [],
                outputs: &mut [],
            };
            assert_no_alloc::assert_no_alloc(|| {
                plugin.process(&mut buf, &mut aux, &mut host);
            });
            let mut peak = 0f32;
            for sample in left.iter().chain(&right) {
                assert!(sample.is_finite(), "{name} {note}");
                peak = peak.max(sample.abs());
            }
            assert!(
                peak > 1e-5 && peak <= util::db_to_gain(0.5),
                "{name} {note} peak {peak}"
            );
        }
    }
}

#[test]
fn preview_follows_amp_edits_without_processing() {
    let mut plugin = ShynkickPlugin::default();
    let cfg = BufferConfig {
        sample_rate: 48000.,
        min_buffer_size: None,
        max_buffer_size: 128,
        process_mode: ProcessMode::Realtime,
    };
    assert!(plugin.initialize(
        &ShynkickPlugin::AUDIO_IO_LAYOUTS[0],
        &cfg,
        &mut Host::default()
    ));
    let wait = |revision| {
        let start = std::time::Instant::now();
        loop {
            let wave = plugin.wave.load_full();
            if wave.revision > revision {
                return wave;
            }
            assert!(start.elapsed().as_secs() < 5, "preview timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let before = wait(0);
    assert!(before.points().any(|(_, v)| v.abs() > 0.01));
    plugin.params.mseg_bank.edit(|bank| {
        bank.layers[0].amp = jishyn_dsp::DrumMsegCurve::new(&[Default::default()], 420.);
    });
    let after = wait(before.revision);
    assert!(after.points().all(|(_, v)| v == 0.));
}

#[test]
fn reference_audition_and_stopped_loop_respect_transport_and_offline() {
    let mut plugin = ShynkickPlugin::default();
    let sample =
        jishyn_dsp::LoadedSample::new(vec![0.25; 128], vec![0.25; 128], 44100., String::new());
    let reference = jishyn_dsp::ReferenceAnalysis {
        sample,
        waveform_bins: [0.; 1024],
        pitch_trace: vec![],
        peak_linear: 0.25,
    };
    assert!(
        plugin
            .playback
            .queue()
            .enqueue(0, Some(Arc::new(reference)))
            .is_ok()
    );
    plugin.reference.audition.store(true, Ordering::Release);
    let mut host = Host::default();
    let mut render = |plugin: &mut ShynkickPlugin, playing, offline, manual| {
        // SAFETY: same zero-valid Transport fields as Host::transport.
        host.transport
            .get_or_insert_with(|| unsafe { std::mem::zeroed() })
            .playing = playing;
        plugin.offline = offline;
        plugin.audition.store(manual, Ordering::Release);
        let mut left = [0.; 64];
        let mut right = [0.; 64];
        let mut buf = Buffer::default();
        // SAFETY: both channels are disjoint and live through processing.
        unsafe {
            buf.set_slices(64, |channels| {
                channels.push(&mut left);
                channels.push(&mut right);
            });
        }
        let mut aux = AuxiliaryBuffers {
            inputs: &mut [],
            outputs: &mut [],
        };
        assert_no_alloc::assert_no_alloc(|| {
            plugin.process(&mut buf, &mut aux, &mut host);
        });
        left
    };
    assert_eq!(render(&mut plugin, false, false, true), [0.25; 64]);
    assert_eq!(render(&mut plugin, true, false, true), [0.; 64]);
    for (mode, beat) in [
        (LoopPreviewParam::Quarter, 0.),
        (LoopPreviewParam::TwoAndFour, 1.),
    ] {
        Arc::get_mut(&mut plugin.params).unwrap().loop_mode = EnumParam::new("Loop", mode);
        plugin.loop_beat = beat;
        assert_eq!(render(&mut plugin, false, false, false), [0.25; 64]);
        assert_eq!(render(&mut plugin, false, true, true), [0.; 64]);
    }
}

#[test]
fn direct_preserves_stacked_color_latency_across_wrap() {
    let mut plugin = ShynkickPlugin::default();
    plugin.cursor = plugin.direct.len() - 1;
    let delay = 4 * 4096;
    let impulse = [1., -1.];
    assert_eq!(plugin.align_direct(impulse, delay), [0.; 2]);
    for _ in 1..delay {
        assert_eq!(plugin.align_direct([0.; 2], delay), [0.; 2]);
    }
    assert_eq!(plugin.align_direct([0.; 2], delay), impulse);
}
