//! Real-time audio-thread zero-allocation verification (`assert_no_alloc`).
//!
//! Runs in its own integration test binary so `AllocDisabler` can act as the
//! `#[global_allocator]` without interfering with allocation-heavy unit tests.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use jishyn_dsp::{
    DirectDest, EngineMode, FilterBusDest, FilterMode, FilterRouting, FilterSlope, FxBusTopology,
    FxSlotParams, FxType, InsertMode, InsertPosition, MAX_FX_STACK, MAX_VOICES, ModDestination,
    ModMatrixSource, ModSeqMode, ModSeqPlayMode, ModSeqRetrig, ModSlot, NoiseType, OscPitchMode,
    PolyMode, SynthEngine, SynthParams, WarpMode, WavetableBank,
};

#[global_allocator]
static ALLOC_GUARD: AllocDisabler = AllocDisabler;

#[test]
fn curve_band_render_and_retired_guard_zero_alloc() {
    use jishyn_dsp::curve_dynamics::*;
    let mut band = CurveCompBand::new(192000.);
    let (mut publisher, reader) = CurvePublisher::new(&TransferCurve::default());
    let old = reader.load();
    let mut curve = TransferCurvePreset::HardComparator.to_curve(CurveFloorDb::Db72);
    curve.neg = TransferCurve::default().neg;
    publisher.publish(&curve);
    let mut p = CurveBandParams {
        external_sc: true,
        sc_filter: DetectorFilterMode::Bp,
        polarity: CurvePolarityMode::Asym,
        ..Default::default()
    };
    assert_no_alloc(|| {
        drop(old);
        for mode in [
            CurveDynamicsMode::Comp,
            CurveDynamicsMode::Shape,
            CurveDynamicsMode::Comp,
        ] {
            p.mode = mode;
            for ms in [0., 10., 2.] {
                p.lookahead_ms = ms;
                let lut = reader.load();
                for i in 0..2048 {
                    let x = (i as f32 * 0.1).sin();
                    std::hint::black_box(band.process_sample(x, -x, 0.2, x, &p, &lut));
                }
            }
        }
    });
}

#[test]
fn curve_multiband_render_zero_alloc() {
    use jishyn_dsp::curve_dynamics::*;
    let mut mb = MultibandCurveComp::new(48000.);
    let lut = TransferCurvePreset::Glue4to1
        .to_curve(CurveFloorDb::Db96)
        .bake();
    let mut p = MbCurveCompParams::default();
    p.bands[0].lookahead_ms = 5.;
    p.bands[1].mode = CurveDynamicsMode::Shape;
    p.bands[2].external_sc = true;
    p.master.lookahead_ms = 10.;
    assert_no_alloc(|| {
        for count in [MbBandCount::Three, MbBandCount::Four, MbBandCount::Three] {
            p.count = count;
            for mode in [CurveDynamicsMode::Comp, CurveDynamicsMode::Shape] {
                p.master.mode = mode;
                for i in 0..2048 {
                    let x = (i as f32 * 0.1).sin();
                    std::hint::black_box(mb.process_sample(x, -x, 0.2, x, &p, [&lut; 5]));
                }
            }
        }
    });
}

#[test]
fn audio_thread_polyphony_mpe_voice_stealing_and_all_fx_zero_alloc() {
    let bank = WavetableBank::new();
    let wt = bank.factory_table(jishyn_dsp::FactoryWavetable::BasicShapes);
    let tables = [wt, wt, wt, wt];

    let mut engine = Box::new(SynthEngine::new(48_000.0));
    let mut params = SynthParams::default();
    params.engine_mode = EngineMode::Hq;
    params.poly_mode = PolyMode::Poly;
    params.mpe_enabled = true;
    params.mpe_pitch_bend_range = 48.0;
    params.dc_blocker = true;
    params.master_limiter = true;
    params.amp_attack_s = 0.002;
    params.amp_decay_s = 0.08;
    params.amp_sustain = 0.7;
    params.amp_release_s = 0.05;

    for (i, osc) in params.oscs.iter_mut().enumerate() {
        osc.enabled = true;
        osc.level = 0.4;
        osc.unison = 4;
        osc.detune = 0.3;
        osc.spread = 0.7;
        osc.warp1_mode = WarpMode::from_index(i);
        osc.warp1_amount = 0.4;
        osc.pitch_mode = if i % 2 == 0 {
            OscPitchMode::Semitones
        } else {
            OscPitchMode::Ratio
        };
        osc.hz_offset = if i == 2 { 12.5 } else { 0.0 };
    }
    params.oscs[0].warp2_mode = WarpMode::SoftClip;
    params.oscs[0].warp2_amount = 0.6;
    params.oscs[1].warp2_mode = WarpMode::Fm1;
    params.oscs[1].warp2_amount = 0.35;
    params.oscs[2].warp2_mode = WarpMode::Fm2;
    params.oscs[2].warp2_amount = 0.25;
    params.oscs[3].warp1_mode = WarpMode::LinearFold;
    params.oscs[3].warp1_amount = 0.7;
    params.oscs[3].warp2_mode = WarpMode::Bitcrush;
    params.oscs[3].warp2_amount = 0.5;

    params.noise.enabled = true;
    params.audio_mod_smooth = false;
    params.oscs[0].warp1_mode = WarpMode::FmNoise;
    params.oscs[1].warp1_mode = WarpMode::RmNoise;
    params.noise.noise_type = NoiseType::Pink;
    params.noise.level = 0.2;

    params.filters[0].enabled = true;
    params.filters[0].mode = FilterMode::Scream;
    params.filters[0].slope = FilterSlope::Db24;
    params.filters[1].enabled = true;
    params.filters[1].mode = FilterMode::Comb;
    params.filters[1].slope = FilterSlope::Db12;

    params.routing.filter_routing = FilterRouting::Parallel;
    params.routing.filter_out_bus = [FilterBusDest::BusA, FilterBusDest::BusB];
    params.routing.osc_direct[3] = DirectDest::Sub;
    params.routing.feedback_amount = 0.25;
    params.routing.inserts[0].enabled = true;
    params.routing.inserts[0].mode = InsertMode::TubeToMech;
    params.routing.inserts[0].position = InsertPosition::PreFilter;
    params.routing.inserts[0].drive = 0.5;
    params.routing.inserts[1].enabled = true;
    params.routing.inserts[1].mode = InsertMode::SineFold;
    params.routing.inserts[1].position = InsertPosition::PostFilter;
    params.routing.inserts[1].drive = 0.4;

    params.sub_bus.enabled = true;
    params.sub_bus.drive_clamp();

    params.modseqs[0].mode = ModSeqMode::Performer;
    params.modseqs[0].retrig = ModSeqRetrig::PolyVoice;
    params.modseqs[1].mode = ModSeqMode::Mseg;
    params.modseqs[1].retrig = ModSeqRetrig::MonoGlobal;
    params.modseqs[1].play_mode = ModSeqPlayMode::PingPong;

    // Populate representative ModMatrix routes across synth + FX destinations
    let routes = [
        (ModMatrixSource::Env2, ModDestination::Filter1Cutoff, 0.5),
        (ModMatrixSource::ModSeq1, ModDestination::Osc1WtPos, 0.6),
        (ModMatrixSource::ModSeq2, ModDestination::BusALevel, 0.25),
        (ModMatrixSource::Aftertouch, ModDestination::Filter2Res, 0.4),
        (ModMatrixSource::Slide, ModDestination::Osc2ModDepth, 0.5),
        (ModMatrixSource::Velocity, ModDestination::Insert1Drive, 0.3),
        (
            ModMatrixSource::Macro1,
            ModDestination::fx_bus_slot_param(0, 0, 0),
            0.4,
        ),
        (
            ModMatrixSource::Macro2,
            ModDestination::fx_bus_slot_param(1, 0, 1),
            -0.3,
        ),
        (
            ModMatrixSource::Macro3,
            ModDestination::fx_bus_slot_param(2, 0, 2),
            0.25,
        ),
    ];
    for (idx, (src, dst, depth)) in routes.into_iter().enumerate() {
        params.mod_matrix.slots[idx] = ModSlot {
            source: src,
            destination: dst,
            depth,
            bipolar: idx % 2 == 0,
            enabled: true,
            bypassed: false,
            aux_source: if idx == 0 {
                ModMatrixSource::ModWheel
            } else {
                ModMatrixSource::None
            },
            curve: 0.2,
        };
    }
    params.mod_matrix.rebuild_index();
    params
        .mod_matrix
        .assign_or_update(
            ModMatrixSource::Noise,
            ModDestination::filter_cutoff(0),
            0.2,
        )
        .unwrap();
    params
        .mod_matrix
        .assign_or_update(ModMatrixSource::Osc1, ModDestination::osc_pitch(1), 0.1)
        .unwrap();
    params.macros = [0.6, 0.4, 0.5, 0.2, 0.1, 0.7, 0.8, 0.9];

    let all_fx: Vec<FxType> = FxType::ALL
        .into_iter()
        .filter(|&ty| ty != FxType::Off)
        .collect();
    let topologies = [
        FxBusTopology::Parallel,
        FxBusTopology::Serial,
        FxBusTopology::SerialAll,
        FxBusTopology::ABToC,
        FxBusTopology::AToC,
        FxBusTopology::BToC,
    ];

    // Pre-provision all FX types distributed across Buses A/B/C off the RT thread,
    // and queue a pending swap command on Bus A slot 0 so the RT thread exercises lock-free swap + retire!
    for (idx, &fx_ty) in all_fx.iter().enumerate() {
        let mut slot = FxSlotParams::init_patch_slot(idx);
        slot.fx_type = fx_ty;
        slot.enabled = true;
        slot.stack = ((idx % MAX_FX_STACK) + 1) as u8;
        slot.params = FxSlotParams::default_params_for_type(fx_ty);
        if matches!(
            fx_ty,
            FxType::Delay | FxType::Reverb | FxType::TubeResonator
        ) {
            slot.params[3] = 0.5;
        }
        slot.eq_params = FxSlotParams::default_eq_params_for_type(fx_ty);
        slot.extra_params = FxSlotParams::default_extra_params_for_type(fx_ty);
        let bus = idx % 3;
        let slot_idx = idx / 3;
        match bus {
            0 => params.fx_bus_a.slots[slot_idx] = slot,
            1 => params.fx_bus_b.slots[slot_idx] = slot,
            _ => params.fx_bus_c.slots[slot_idx] = slot,
        }
    }
    engine.prepare_fx_for_params(&params);
    let swap_queue = engine.fx_swap_queue();
    let bus0_slot0_ty = params.fx_bus_a.slots[0].fx_type;
    swap_queue.provision_slot(0, 0, bus0_slot0_ty, 2);

    let (non_finite_count, peak) = assert_no_alloc(|| {
        let mut non_finite = 0usize;
        let mut max_peak = 0.0_f32;

        // Trigger more than MAX_VOICES notes to force voice stealing + TailVoice crossfade
        for n in 0..(MAX_VOICES + 12) {
            let ch = ((n % 15) + 1) as u8;
            let note = (36 + (n % 48)) as u8;
            engine.note_on(ch, note, 0.8, Some(n as i32), &params);
            engine.set_pitch_bend_ch(ch, 0.55, &params);
            engine.set_aftertouch_ch(ch, 0.4, &params);
            engine.set_slide_ch(ch, 0.6, &params);
            engine.set_poly_pressure(ch, note, Some(n as i32), 0.5);
            engine.set_poly_tuning(ch, note, Some(n as i32), 0.75);
            engine.set_poly_brightness(ch, note, Some(n as i32), 0.65);

            for _ in 0..8 {
                let (l, r) = engine.process_sample_with_tables(&params, tables);
                if !l.is_finite() || !r.is_finite() {
                    non_finite += 1;
                }
                max_peak = max_peak.max(l.abs()).max(r.abs());
            }
        }

        // Sweep all topologies + unprovisioned slot 29 (exercises mark_needs_provision with 0 alloc)
        params.fx_bus_a.slots[29].fx_type = FxType::Delay;
        params.fx_bus_a.slots[29].enabled = true;
        for &topo in &topologies {
            params.fx_bus_topology = topo;
            for _ in 0..32 {
                let (l, r) = engine.process_sample_with_tables(&params, tables);
                if !l.is_finite() || !r.is_finite() {
                    non_finite += 1;
                }
                max_peak = max_peak.max(l.abs()).max(r.abs());
            }
        }

        params.engine_mode = EngineMode::Vintage2007;
        // Release all notes and process release tail
        engine.all_notes_off();
        // The entire mix is aligned to the longest path, including stacked spectral stages.
        let latency = params.fx_rack_order.latency_samples(
            [&params.fx_bus_a, &params.fx_bus_b, &params.fx_bus_c],
            params.fx_bus_topology,
            48000.,
        );
        for _ in 0..latency + 128 {
            let (l, r) = engine.process_sample_with_tables(&params, tables);
            if !l.is_finite() || !r.is_finite() {
                non_finite += 1;
            }
            max_peak = max_peak.max(l.abs()).max(r.abs());
        }

        (non_finite, max_peak)
    });

    // Verify garbage engine was retired cleanly off-RT and unprovisioned slot 29 was flagged
    let masks = swap_queue.take_provision_masks();
    assert_ne!(
        masks[0] & (1u32 << 29),
        0,
        "Expected unprovisioned slot 29 to set provision mask bit"
    );
    swap_queue.drain_garbage();

    assert_eq!(
        non_finite_count, 0,
        "Audio thread emitted non-finite samples"
    );
    assert!(
        peak > 0.001,
        "Expected audible signal during RT no-alloc torture test"
    );
    assert!(
        peak <= 1.0,
        "Safety limiter should keep output bounded <= 1.0, got {peak}"
    );
}

trait SubBusClampHelper {
    fn drive_clamp(&mut self);
}

impl SubBusClampHelper for jishyn_dsp::SubBusParams {
    fn drive_clamp(&mut self) {
        self.lp_cutoff_hz = 120.0;
        self.clip_drive_db = 6.0;
        self.level = 0.8;
    }
}

#[test]
fn talk_wah_rack_and_voice_zero_alloc() {
    use jishyn_dsp::{
        FilterParams, FxRackParams, FxRackState, filter::FilterState, mod_matrix::NUM_MOD_DESTS,
    };
    let mut rack = FxRackParams::default();
    let mut state = FxRackState::new(48000.);
    let mut voice = FilterState::new(2000.);
    let params = FilterParams {
        mode: FilterMode::TalkWah,
        drive: 0.5,
        ..FilterParams::default()
    };
    rack.buses[0].slots[0] = FxSlotParams {
        fx_type: FxType::TalkWah,
        enabled: true,
        stack: 4,
        params: FxSlotParams::default_params_for_type(FxType::TalkWah),
        eq_params: FxSlotParams::default_eq_params_for_type(FxType::TalkWah),
        ..FxSlotParams::default()
    };
    state.prepare_for_params(&rack);
    let offsets = [0.; NUM_MOD_DESTS];
    assert_no_alloc(|| {
        for bright in [false, true] {
            for stack in 1..=4 {
                rack.buses[0].slots[0].stack = stack;
                rack.buses[0].slots[0].talk_wah_bright = bright;
                for _ in 0..512 {
                    let input =
                        voice.process_stereo(0.1, -0.1, &params, 64., 48000., EngineMode::Hq);
                    let (l, r) = state.process_buses_sample(
                        input,
                        (0., 0.),
                        (0., 0.),
                        &rack,
                        &offsets,
                        120.,
                        None,
                    );
                    assert!(l.is_finite() && r.is_finite());
                }
            }
        }
    });
}

#[test]
fn phaser_filter_and_fx_polarity_zero_alloc() {
    use jishyn_dsp::{FilterParams, FilterState, fx::modulation::PhaserStereo};

    let mut filter = FilterState::new(1200.0);
    let mut fx = PhaserStereo::new(48_000.0);
    let mut params = FilterParams {
        cutoff_hz: 1200.0,
        slope: FilterSlope::Db48,
        resonance: 0.9,
        ..FilterParams::default_filter_1()
    };
    let p = FxSlotParams::default_params_for_type(FxType::Phaser);
    let eq = FxSlotParams::default_eq_params_for_type(FxType::Phaser);
    assert_no_alloc(|| {
        for mode in [FilterMode::PhaserPos, FilterMode::PhaserNeg] {
            params.mode = mode;
            for i in 0..1024 {
                let (l, r) =
                    filter.process_stereo(0.1, -0.1, &params, 60., 48_000., EngineMode::Hq);
                let (l, r, _) = fx.process(l, r, p, eq, 5, i >= 512);
                assert!(l.is_finite() && r.is_finite());
            }
        }
    });
}

#[test]
fn henshyn_all_modes_and_resolutions_zero_alloc() {
    use jishyn_dsp::henshyn::*;
    let mut engine = HenshynStereo::new(48000.);
    let telemetry = HenshynTelemetry::default();
    let mut left = [0.1; HENSHYN_MAX_FFT];
    let mut right = [-0.1; HENSHYN_MAX_FFT];
    let mut sc = [0.25; HENSHYN_MAX_FFT];
    assert_no_alloc(|| {
        for mode in [
            HenshynMode::Cepstral,
            HenshynMode::Geometric,
            HenshynMode::Weave,
            HenshynMode::Carve,
        ] {
            for resolution in [
                HenshynResolution::UltraTight,
                HenshynResolution::Tight,
                HenshynResolution::Standard,
                HenshynResolution::High,
                HenshynResolution::Chord,
            ] {
                for sc_listen in [false, true] {
                    let p = HenshynProcessParams {
                        mode,
                        resolution,
                        sc_listen,
                        hi_split_hz: 4500.,
                        sc_flt_freq_hz: 900.,
                        sc_flt_type: HenshynScFilterType::Bp,
                        formant_snap: true,
                        lo_split_hz: if sc_listen { 0. } else { 120. },
                        formant_st: 7.,
                        snap: 0.9,
                        ..Default::default()
                    };
                    left.fill(0.1);
                    right.fill(-0.2);
                    engine.process(&mut left, &mut right, &[&mut sc], &p, &telemetry);
                    assert!(left.iter().chain(&right).all(|x| x.is_finite()));
                }
            }
        }
    });
}

#[test]
fn reference_playback_and_retirement() {
    use jishyn_dsp::{LoadedSample, ReferenceAnalysis, ReferenceAuditionState};
    use std::sync::Arc;
    let mut state = ReferenceAuditionState::default();
    let queue = state.queue();
    let make = |x: f32| {
        Arc::new(ReferenceAnalysis {
            sample: LoadedSample::new(vec![x; 128], vec![x; 128], 48000., String::new()),
            waveform_bins: [x; 1024],
            peak_linear: x.abs(),
            pitch_trace: vec![(0., 50.)],
        })
    };
    let first = make(1.);
    let weak = Arc::downgrade(&first);
    queue.enqueue(0, Some(first)).unwrap();
    assert_no_alloc(|| {
        state.begin_block(false, true);
        state.trigger(1., 1.);
        for _ in 0..48 {
            assert_eq!(state.process_sample(false, 1., 1.), [0.; 2]);
        }
        assert_eq!(state.process_sample(false, 1., 1.), [1.; 2]);
    });
    queue.enqueue(0, Some(make(-1.))).unwrap();
    assert_no_alloc(|| {
        state.begin_block(false, true);
        state.trigger(-1., 0.5);
        assert_eq!(state.process_sample(false, 0.5, 1.), [-0.5; 2]);
    });
    assert_eq!(weak.strong_count(), 1);
    queue.drain_garbage();
    assert_eq!(weak.strong_count(), 0);
}

#[test]
fn j_color_all_modes_and_resolutions_zero_alloc() {
    use jishyn_dsp::color::*;
    let mut engine = ColorStereo::new(48000.);
    let t = ColorTelemetry::default();
    let mut p = ColorProcessParams {
        lo_split_hz: 100.,
        hi_split_hz: 12000.,
        thresh_db: -36.,
        ..Default::default()
    };
    p.notes[1] = PitchClassState::Suppress;
    let mut l = [0.; 4096];
    let mut r = l;
    assert_no_alloc(|| {
        for res in [
            ColorResolution::ChordHq,
            ColorResolution::Standard,
            ColorResolution::High,
            ColorResolution::Chord,
        ] {
            p.resolution = res;
            for mode in [ColorMode::Remap, ColorMode::Color, ColorMode::Resonate] {
                p.mode = mode;
                for midi in [
                    ColorMidiMode::Off,
                    ColorMidiMode::Live,
                    ColorMidiMode::Latch,
                ] {
                    p.midi_mode = midi;
                    engine.note_on(60);
                    for mute in [true, false] {
                        p.gate_mute = mute;
                        for (i, x) in l.iter_mut().enumerate() {
                            *x = (i as f32 * 0.06).sin();
                        }
                        r.copy_from_slice(&l);
                        engine.process(&mut l, &mut r, &p, &t);
                    }
                    engine.note_off(60);
                }
            }
        }
        engine.reset();
    });
}

#[test]
fn jishyn_fx_rack_color_slot_zero_alloc() {
    use jishyn_dsp::{
        ColorMidiMode, FxRackParams, FxRackState,
        mod_matrix::{ModUiTelemetry, NUM_MOD_DESTS},
    };
    let mut rack = FxRackParams::default();
    let mut state = FxRackState::new(48000.);
    let tel = ModUiTelemetry::default();
    rack.buses[0].slots[0] = FxSlotParams {
        enabled: true,
        fx_type: FxType::Color,
        color_midi_mode: ColorMidiMode::Live,
        params: [1., 1., 0., 1.],
        ..Default::default()
    };
    let queue = state.swap_queue();
    queue.provision_slot(0, 0, FxType::Color, 1);
    assert_no_alloc(|| {
        state.note_on(60);
        for i in 0..8192 {
            let x = (i as f32 * 0.06).sin();
            let y = state.process_buses_sample(
                (x, x),
                (0., 0.),
                (0., 0.),
                &rack,
                &[0.; NUM_MOD_DESTS],
                120.,
                Some(&tel),
            );
            assert!(y.0.is_finite() && y.1.is_finite());
        }
        state.note_off(60);
        state.clear_midi();
    });
    assert_ne!(
        tel.color_telemetry(0, 0)
            .peak_out
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    queue.provision_slot(0, 0, FxType::Off, 1);
    rack.buses[0].slots[0].fx_type = FxType::Off;
    assert_no_alloc(|| {
        state.process_buses_sample(
            (0., 0.),
            (0., 0.),
            (0., 0.),
            &rack,
            &[0.; NUM_MOD_DESTS],
            120.,
            Some(&tel),
        );
    });
}

#[test]
fn parametric_eq_no_allocation_or_drop() {
    use jishyn_dsp::parametric_eq::*;
    let mut dsp = ParametricEqStereo::new(48000.);
    let telemetry = EqTelemetry::default();
    let mut p = EqProcessParams::default();
    let mut l = [0.1; 4096];
    let mut r = l;
    assert_no_alloc(|| {
        for phase in [EqPhaseMode::ZeroLatency, EqPhaseMode::LinearPhase] {
            p.phase_mode = phase;
            for active in [false, true] {
                p.bands[0].used = active;
                dsp.process(&mut l, &mut r, &p, &telemetry);
            }
            p.bands[0].shape = EqShape::LowCut;
            p.bands[0].slope = EqSlope::Db96;
            dsp.process(&mut l, &mut r, &p, &telemetry);
            p.bands[0].solo = true;
            p.mix = 0.5;
            dsp.process(&mut l, &mut r, &p, &telemetry);
            p = Default::default();
            dsp.reset();
        }
    });
}

#[test]
fn rack_eq_and_comp_provision_modulate_and_retire_without_allocation() {
    use jishyn_dsp::{
        EqPhaseMode, EqSlotConfig, FxEqBank, FxRackParams, FxRackState,
        mod_matrix::{ModDestination, ModUiTelemetry, NUM_MOD_DESTS},
    };
    let mut rack = FxRackParams::default();
    let mut state = FxRackState::new(48000.);
    let tel = ModUiTelemetry::default();
    let mut bank = FxEqBank::default();
    let mut config = EqSlotConfig::default();
    config.bands[15].used = true;
    let mut offsets = [0.; NUM_MOD_DESTS];
    offsets[ModDestination::fx_bus_slot_param(0, 0, 49).index()] = 0.1;
    let queue = state.swap_queue();
    assert!(rack.order.insert_at(0, 0, 0));
    let mut curves = jishyn_dsp::FxCurveBank::default();
    curves.set(
        0,
        0,
        jishyn_dsp::TransferCurvePreset::Glue4to1.to_curve(Default::default()),
    );
    offsets[ModDestination::fx_bus_slot_param(0, 0, 8).index()] = 1.;
    let mut bands = [jishyn_dsp::MbBandSettings::default(); 5];
    bands[0].values[8] = 0.5;
    bands[2].mode = jishyn_dsp::CurveDynamicsMode::Shape;
    bands[4].values[8] = 0.2;
    curves.set_bands(0, 0, bands);
    for ty in [
        FxType::ParametricEq,
        FxType::Comp,
        FxType::MultibandComp,
        FxType::Off,
    ] {
        queue.provision_slot(0, 0, ty, 1);
        rack.buses[0].slots[0] = FxSlotParams {
            fx_type: ty,
            enabled: true,
            params: FxSlotParams::default_params_for_type(ty),
            eq_params: FxSlotParams::default_eq_params_for_type(ty),
            extra_params: FxSlotParams::default_extra_params_for_type(ty),
            mbc_band_count: jishyn_dsp::MbBandCount::Four,
            ..Default::default()
        };
        assert_no_alloc(|| {
            for phase in [EqPhaseMode::ZeroLatency, EqPhaseMode::LinearPhase] {
                config.phase_mode = phase;
                bank.set(0, 0, config);
                state.load_curve_bank(&curves, rack.buses.each_mut());
                state.load_eq_bank(&bank, rack.buses.each_mut());
                for _ in 0..4096 {
                    let out = state.process_buses_sample(
                        (0.2, 0.2),
                        (0., 0.),
                        (0., 0.),
                        &rack,
                        &offsets,
                        120.,
                        Some(&tel),
                    );
                    assert!(out.0.is_finite() && out.1.is_finite());
                }
            }
        });
    }
}
#[test]
fn meter_process_zero_alloc() {
    use jishyn_dsp::meter::*;
    let mut e = MeterEngine::new(48000.);
    let mut p = MeterProcessParams {
        ext_overlay: true,
        ..Default::default()
    };
    let x = [0.1; 8400];
    assert_no_alloc::assert_no_alloc(|| {
        for (i, size) in [
            SpecFftSize::Fft2048,
            SpecFftSize::Fft4096,
            SpecFftSize::Fft8192,
            SpecFftSize::Fft16384,
        ]
        .into_iter()
        .enumerate()
        {
            p.spec_fft = size;
            p.scope_trig = [
                ScopeTrigger::Free,
                ScopeTrigger::Rising,
                ScopeTrigger::Falling,
                ScopeTrigger::Pitch,
            ][i];
            for smooth in [
                SpecSmooth::Off,
                SpecSmooth::Oct24,
                SpecSmooth::Oct12,
                SpecSmooth::Oct6,
                SpecSmooth::Oct3,
            ] {
                p.spec_smooth = smooth;
                e.process(&x, &x, Some((&x, &x)), &p);
            }
        }
    });
}
