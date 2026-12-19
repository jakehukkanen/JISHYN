use super::*;
use jishyn_dsp::{FxBusTopology::*, LayerKind::*};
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
fn lane_routes() {
    let mut p = ShynkickPlugin::default();
    p.refresh();
    // Mute one downstream bus at a time to identify the path from each source.
    for (topology, b_to_a, c_to_b, c_to_a) in [
        (Parallel, false, false, false),
        (Serial, false, true, false),
        (SerialAll, true, true, true),
        (ABToC, true, false, true),
        (AToC, false, false, true),
        (BToC, true, false, false),
    ] {
        p.fx.topology = topology;
        for (source, mute, blocked) in [
            (0, 1, c_to_b),
            (0, 2, c_to_a),
            (1, 2, b_to_a),
            (2, 0, false),
        ] {
            p.rack.reset();
            p.fx.buses[mute].muted = true;
            let mut x = [(0., 0.); 3];
            x[source] = (0.25, 0.25);
            let out = p.rack.process_buses_sample(
                x[0],
                x[1],
                x[2],
                &p.fx,
                &[0.; NUM_MOD_DESTS],
                120.,
                None,
            );
            assert_eq!(out.0 == 0., blocked, "{topology:?} {source} {mute}");
            p.fx.buses[mute].muted = false;
        }
    }
}

#[derive(Default)]
struct Host {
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
        unreachable!("no tempo-dependent FX or preview")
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
    render(&mut plugin, &mut host, true);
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
