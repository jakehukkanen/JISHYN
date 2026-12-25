use std::path::PathBuf;

use jishyn_dsp::{
    AdsrStage, AmpAdsr, EngineMode, FRAME_LEN, MAX_VOICES, NUM_MIP_LEVELS, PolyMode, SynthEngine,
    SynthParams, WarpMode, Wavetable, WavetableBank,
};

#[test]
fn factory_wavetables_have_valid_frames_and_mips() {
    let bank = WavetableBank::new();
    for wt in &bank.factory {
        assert!(!wt.raw_frames.is_empty());
        assert_eq!(wt.mip_maps.len(), NUM_MIP_LEVELS);
        for level in &wt.mip_maps {
            assert_eq!(level.len(), wt.num_frames);
        }
        // Check non-zero energy
        let energy: f32 = wt.raw_frames[0].iter().map(|s| s * s).sum();
        assert!(
            energy > 10.0,
            "Factory table {} has too little energy",
            wt.name
        );
    }
}

#[test]
fn basic_shapes_snaps_cleanly_across_four_waveforms() {
    let bank = WavetableBank::new();
    let snapped = bank.factory_table(jishyn_dsp::FactoryWavetable::BasicShapes);
    let interp = bank.factory_table(jishyn_dsp::FactoryWavetable::BasicShapesInterp);

    assert_eq!(snapped.num_frames, 4);
    assert!(!snapped.interpolate_frames);
    assert_eq!(interp.num_frames, 64);
    assert!(interp.interpolate_frames);

    // Within each quarter, sample_2007, sample_hq, and fill_preview must be bit-for-bit identical.
    let quarters = [
        (0.0_f32, 0.249_f32),
        (0.25_f32, 0.499_f32),
        (0.50_f32, 0.749_f32),
        (0.75_f32, 1.0_f32),
    ];
    for &(lo, hi) in &quarters {
        let mut prev_lo = [0.0_f32; 64];
        let mut prev_hi = [0.0_f32; 64];
        snapped.fill_preview(lo, &mut prev_lo);
        snapped.fill_preview(hi, &mut prev_hi);
        assert_eq!(prev_lo, prev_hi, "fill_preview should snap in [{lo}, {hi}]");

        for &p in &[0.0_f32, 0.125, 0.25, 0.5, 0.75, 0.99] {
            assert_eq!(
                snapped.sample_2007(lo, p).to_bits(),
                snapped.sample_2007(hi, p).to_bits(),
                "sample_2007 should snap in [{lo}, {hi}] at p={p}"
            );
            assert_eq!(
                snapped.sample_hq(lo, p, 1e-4).to_bits(),
                snapped.sample_hq(hi, p, 1e-4).to_bits(),
                "sample_hq should snap in [{lo}, {hi}] at p={p}"
            );
        }
    }

    // Frame 0: Upwards Saw (-1 at p=0, positive near p=0.99)
    assert!(snapped.sample_2007(0.0, 0.0) < -0.95);
    assert!(snapped.sample_2007(0.0, 0.99) > 0.95);
    assert!(snapped.sample_hq(0.0, 0.25, 1e-4) < -0.45);
    assert!(snapped.sample_hq(0.0, 0.75, 1e-4) > 0.45);

    // Frame 1: Sine (0 at p=0, +1 at p=0.25)
    assert!(snapped.sample_2007(0.3, 0.0).abs() < 1e-4);
    assert!((snapped.sample_2007(0.3, 0.25) - 1.0).abs() < 1e-4);

    // Frame 2: Zero-crossing aligned Triangle (0 at p=0, +1 at p=0.25, 0 at p=0.5, -1 at p=0.75)
    assert!(snapped.sample_2007(0.6, 0.0).abs() < 1e-4);
    assert!((snapped.sample_2007(0.6, 0.25) - 1.0).abs() < 1e-4);
    assert!(snapped.sample_2007(0.6, 0.5).abs() < 1e-4);
    assert!((snapped.sample_2007(0.6, 0.75) + 1.0).abs() < 1e-4);

    // Frame 3: Square (+1 at p=0.25, -1 at p=0.75)
    assert!((snapped.sample_2007(0.9, 0.25) - 1.0).abs() < 1e-4);
    assert!((snapped.sample_2007(0.9, 0.75) + 1.0).abs() < 1e-4);
}

#[test]
fn engine_2007_and_hq_produce_clean_audio() {
    let bank = WavetableBank::new();
    for mode in [EngineMode::Vintage2007, EngineMode::Hq] {
        let mut engine = SynthEngine::new(48000.0);
        let mut params = SynthParams::default();
        params.engine_mode = mode;

        engine.note_on(0, 60, 0.9, None, &params);
        let mut peak = 0.0_f32;
        for _ in 0..2048 {
            let (l, r) = engine.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak > 0.05, "Expected audible output in {:?}", mode);
    }
}

#[test]
fn pre_fader_cross_pm_and_feedback_stability() {
    let bank = WavetableBank::new();
    let mut engine = SynthEngine::new(44100.0);
    let mut params = SynthParams::default();

    // OSC 1 is silent (level = 0.0) but enabled, modulating OSC 2 via PM
    params.oscs[0].level = 0.0;
    params.oscs[0].warp2_mode = WarpMode::Fm2; // backward mod 2 -> 1
    params.oscs[0].warp2_amount = 0.9;

    params.oscs[1].level = 0.8;
    params.oscs[1].warp2_mode = WarpMode::Fm1; // forward mod 1 -> 2
    params.oscs[1].warp2_amount = 0.85;

    // Self-modulation on OSC 3
    params.oscs[2].level = 0.5;
    params.oscs[2].warp2_mode = WarpMode::Fm3;
    params.oscs[2].warp2_amount = 1.0;

    engine.note_on(0, 57, 1.0, None, &params);
    let mut peak = 0.0_f32;
    for _ in 0..4096 {
        let (l, r) = engine.process_sample(&params, &bank);
        assert!(l.is_finite() && r.is_finite());
        assert!(l.abs() < 4.0 && r.abs() < 4.0, "Feedback blew up: {l}, {r}");
        peak = peak.max(l.abs()).max(r.abs());
    }
    assert!(peak > 0.05);
}

#[test]
fn polyphonic_16_voices_and_click_free_stealing() {
    let bank = WavetableBank::new();
    let mut engine = SynthEngine::new(44100.0);
    let params = SynthParams::default();

    // Trigger 72 notes on 64-voice engine
    for i in 0..72u8 {
        let n = 36 + (i % 60);
        engine.note_on(0, n, 0.8, None, &params);
        for _ in 0..32 {
            let (l, r) = engine.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
        }
    }
    assert_eq!(engine.active_voice_count(), MAX_VOICES);
    // Tail voices should be active from stealing
    assert!(engine.tail_voices.iter().any(|tv| tv.active));

    // Process 10 ms so 3 ms tail voices finish cleanly
    for _ in 0..441 {
        let _ = engine.process_sample(&params, &bank);
    }
    assert!(!engine.tail_voices.iter().any(|tv| tv.active));
}

#[test]
fn mono_legato_preserves_single_voice_and_glides() {
    let bank = WavetableBank::new();
    let mut engine = SynthEngine::new(44100.0);
    let mut params = SynthParams::default();
    params.poly_mode = PolyMode::MonoLegato;
    params.glide_ms = 50.0;

    engine.note_on(0, 60, 0.8, None, &params);
    for _ in 0..1000 {
        let _ = engine.process_sample(&params, &bank);
    }
    assert_eq!(engine.active_voice_count(), 1);

    engine.note_on(0, 72, 0.8, None, &params);
    assert_eq!(engine.active_voice_count(), 1);
    assert!((engine.voices[0].target_midi_note - 72.0).abs() < 1e-4);
    // Mid-glide should be between 60 and 72
    for _ in 0..200 {
        let _ = engine.process_sample(&params, &bank);
    }
    assert!(engine.voices[0].current_midi_note > 60.1);
    assert!(engine.voices[0].current_midi_note < 71.9);

    // Release 72 should glide back to 60 without releasing envelope
    engine.note_off(0, 72, None, &params);
    assert!(!engine.voices[0].releasing);
    assert!((engine.voices[0].target_midi_note - 60.0).abs() < 1e-4);
}

#[test]
fn adsr_envelope_lifecycle() {
    let mut env = AmpAdsr::new();
    assert_eq!(env.stage(), AdsrStage::Idle);

    env.reset_and_trigger();
    assert_eq!(env.stage(), AdsrStage::Attack);

    for _ in 0..500 {
        env.process(44100.0, 0.005, 0.02, 0.5, 0.02);
    }
    assert!(env.level() > 0.5);

    env.release();
    assert_eq!(env.stage(), AdsrStage::Release);
    for _ in 0..5000 {
        env.process(44100.0, 0.005, 0.02, 0.5, 0.02);
    }
    assert_eq!(env.stage(), AdsrStage::Idle);
    assert_eq!(env.level(), 0.0);
}

#[test]
fn warp_modes_produce_finite_audio() {
    let bank = WavetableBank::new();
    for idx in 0..12 {
        let mode = WarpMode::from_index(idx);
        let mut engine = SynthEngine::new(48000.0);
        let mut params = SynthParams::default();
        params.oscs[0].warp1_mode = mode;
        params.oscs[0].warp1_amount = 0.75;
        params.oscs[0].unison = 4;
        engine.note_on(0, 64, 0.9, None, &params);
        for _ in 0..512 {
            let (l, r) = engine.process_sample(&params, &bank);
            assert!(
                l.is_finite() && r.is_finite(),
                "Non-finite output for {mode:?}"
            );
        }
    }
}

#[test]
fn wav_file_roundtrip_loads_2048_sample_frames() {
    let tmp_path: PathBuf = std::env::temp_dir().join("jishyn_test_wt.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44100,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    {
        let mut writer = hound::WavWriter::create(&tmp_path, spec).unwrap();
        for f in 0..2 {
            for i in 0..FRAME_LEN {
                let phase = i as f32 / FRAME_LEN as f32;
                let s = if f == 0 {
                    (std::f32::consts::TAU * phase).sin()
                } else {
                    2.0 * phase - 1.0
                };
                writer.write_sample(s).unwrap();
            }
        }
        writer.finalize().unwrap();
    }

    let wt = Wavetable::load_from_wav(&tmp_path).unwrap();
    assert_eq!(wt.num_frames, 2);
    assert_eq!(wt.mip_maps.len(), NUM_MIP_LEVELS);
    let _ = std::fs::remove_file(&tmp_path);
}

#[test]
fn default_amp_sustain_is_100_percent() {
    let params = SynthParams::default();
    assert!((params.amp_sustain - 1.0).abs() < 1e-6);
}

#[test]
fn phase_180_deg_cancels_0_deg_and_updates_realtime() {
    let bank = WavetableBank::new();
    bank.select_factory(1, jishyn_dsp::FactoryWavetable::BasicShapes);
    let mut engine = SynthEngine::new(48000.0);
    let mut params = SynthParams::default();
    params.amp_attack_s = 0.001;
    params.amp_sustain = 1.0;

    // OSC 1 at 0 deg, OSC 2 at 180 deg on identical pure sine (BasicShapes wt_pos = 0.3 -> Sine frame)
    params.oscs[0].wt_pos = 0.3;
    params.oscs[0].level = 0.8;
    params.oscs[0].pan = 0.0;
    params.oscs[0].retrig = true;
    params.oscs[0].phase_offset = (0.0_f32 / 360.0).rem_euclid(1.0).fract();

    params.oscs[1].wt_pos = 0.3;
    params.oscs[1].level = 0.8;
    params.oscs[1].pan = 0.0;
    params.oscs[1].retrig = true;
    params.oscs[1].phase_offset = (180.0_f32 / 360.0).rem_euclid(1.0).fract();

    engine.note_on(0, 60, 1.0, None, &params);
    let mut cancel_peak = 0.0_f32;
    for _ in 0..512 {
        let (l, r) = engine.process_sample(&params, &bank);
        cancel_peak = cancel_peak.max(l.abs()).max(r.abs());
    }
    assert!(
        cancel_peak < 1e-4,
        "Expected 0° + 180° sine phase cancellation, got peak {cancel_peak}"
    );

    // Turning PHASE in real time without a new NoteOn should un-cancel immediately
    // (expected amplitude ~0.198 with constant-power pan * level=0.8 * headroom=0.35 * -3dB master)
    params.oscs[1].phase_offset = 0.0;
    let mut active_peak = 0.0_f32;
    for _ in 0..512 {
        let (l, r) = engine.process_sample(&params, &bank);
        active_peak = active_peak.max(l.abs()).max(r.abs());
    }
    assert!(
        active_peak > 0.15,
        "Expected real-time PHASE knob movement to un-cancel waveform, got {active_peak}"
    );
}

#[test]
fn retrig_off_preserves_and_randomizes_phases() {
    let bank = WavetableBank::new();
    let mut engine = SynthEngine::new(44100.0);
    let mut params = SynthParams::default();
    params.oscs[0].retrig = false;
    params.oscs[0].unison = 4;

    engine.note_on(0, 60, 1.0, None, &params);
    let phases_v0 = engine.voices[0].oscillators[0].phases;
    assert!(
        phases_v0[0] > 0.0 && phases_v0[0] < 1.0,
        "Expected randomized non-zero phase when retrig=false, got {:?}",
        phases_v0[0]
    );
    assert!(
        (phases_v0[0] - phases_v0[1]).abs() > 1e-4 && (phases_v0[1] - phases_v0[2]).abs() > 1e-4,
        "Expected distinct unison phases when retrig=false, got {:?}",
        phases_v0
    );

    for _ in 0..128 {
        let _ = engine.process_sample(&params, &bank);
    }

    // Triggering a second voice should receive a different randomized phase set
    engine.note_on(0, 64, 1.0, None, &params);
    let phases_v1 = engine.voices[1].oscillators[0].phases;
    assert!(
        (phases_v0[0] - phases_v1[0]).abs() > 1e-4,
        "Expected second voice to get independent randomized phases"
    );
}

#[test]
fn cross_mod_immediate_and_bidirectional() {
    let bank = WavetableBank::new();

    // Case A: Backward modulation (OSC 1 modulated by OSC 2, B >= A) while OSC 2 level == 0.0
    {
        let mut engine_unmod = SynthEngine::new(48000.0);
        let mut engine_mod = SynthEngine::new(48000.0);

        let mut params_base = SynthParams::default();
        params_base.amp_attack_s = 0.001;
        params_base.oscs[0].level = 0.8;
        params_base.oscs[1].level = 0.0; // Silent modulator
        params_base.oscs[1].pitch_semitones = 7.0;

        engine_unmod.note_on(0, 60, 1.0, None, &params_base);
        engine_mod.note_on(0, 60, 1.0, None, &params_base);

        // Advance past attack while unmodulated
        for _ in 0..256 {
            let _ = engine_unmod.process_sample(&params_base, &bank);
            let _ = engine_mod.process_sample(&params_base, &bank);
        }

        // Now enable OSC 2 -> OSC 1 PM immediately on the already-playing voice
        let mut params_mod = params_base;
        params_mod.oscs[0].warp2_mode = WarpMode::Fm2;
        params_mod.oscs[0].warp2_amount = 0.9;

        let mut diff_energy = 0.0_f32;
        for _ in 0..512 {
            let (lu, _) = engine_unmod.process_sample(&params_base, &bank);
            let (lm, rm) = engine_mod.process_sample(&params_mod, &bank);
            assert!(lm.is_finite() && rm.is_finite());
            diff_energy += (lm - lu).powi(2);
        }
        assert!(
            diff_energy > 0.25,
            "Expected immediate backward PM (OSC 2 -> OSC 1) even at OSC 2 level=0, diff={diff_energy}"
        );
    }

    // Case B: Forward modulation (OSC 2 modulated by OSC 1, B < A) while OSC 1 level == 0.0
    {
        let mut engine_unmod = SynthEngine::new(48000.0);
        let mut engine_mod = SynthEngine::new(48000.0);

        let mut params_base = SynthParams::default();
        params_base.amp_attack_s = 0.001;
        params_base.oscs[0].level = 0.0; // Silent modulator
        params_base.oscs[0].pitch_semitones = 7.0;
        params_base.oscs[1].level = 0.8;

        engine_unmod.note_on(0, 60, 1.0, None, &params_base);
        engine_mod.note_on(0, 60, 1.0, None, &params_base);

        for _ in 0..256 {
            let _ = engine_unmod.process_sample(&params_base, &bank);
            let _ = engine_mod.process_sample(&params_base, &bank);
        }

        let mut params_mod = params_base;
        params_mod.oscs[1].warp2_mode = WarpMode::Rm1;
        params_mod.oscs[1].warp2_amount = 0.9;

        let mut diff_energy = 0.0_f32;
        for _ in 0..512 {
            let (lu, _) = engine_unmod.process_sample(&params_base, &bank);
            let (lm, rm) = engine_mod.process_sample(&params_mod, &bank);
            assert!(lm.is_finite() && rm.is_finite());
            diff_energy += (lm - lu).powi(2);
        }
        assert!(
            diff_energy > 0.25,
            "Expected immediate forward RM (OSC 1 -> OSC 2) even at OSC 1 level=0, diff={diff_energy}"
        );
    }
}

#[test]
fn bend_warp_is_symmetric_around_center() {
    use jishyn_dsp::warp_phase_bend;
    for mode in [WarpMode::BendPlus, WarpMode::BendMinus] {
        let center = warp_phase_bend(0.5, mode, 0.75);
        assert!(
            (center - 0.5).abs() < 1e-6,
            "Center phase 0.5 should remain 0.5 for {mode:?}, got {center}"
        );

        for &d in &[0.05_f32, 0.15, 0.25, 0.4] {
            let left = warp_phase_bend(0.5 - d, mode, 0.75);
            let right = warp_phase_bend(0.5 + d, mode, 0.75);
            assert!(
                ((left + right) - 1.0).abs() < 1e-5,
                "Expected symmetric warp around 0.5 for {mode:?}: left={left}, right={right}"
            );
            if mode == WarpMode::BendPlus {
                // Pinches toward 0.5 (closer to 0.5 than unwarped 0.5 - d)
                assert!(left > 0.5 - d && right < 0.5 + d);
            } else {
                // Expands toward 0.0 and 1.0 (farther from 0.5 than unwarped 0.5 - d)
                assert!(left < 0.5 - d && right > 0.5 + d);
            }
        }
    }
}

#[test]
fn dual_warp_order_fm_then_bend_differs_from_bend_then_fm() {
    let bank = WavetableBank::new();

    let mut base_params = SynthParams::default();
    base_params.oscs[0].level = 0.0;
    base_params.oscs[1].level = 1.0;

    let mut params_a = base_params;
    params_a.oscs[1].warp1_mode = WarpMode::Fm1;
    params_a.oscs[1].warp1_amount = 0.65;
    params_a.oscs[1].warp2_mode = WarpMode::BendPlus;
    params_a.oscs[1].warp2_amount = 0.75;

    let mut params_b = base_params;
    params_b.oscs[1].warp1_mode = WarpMode::BendPlus;
    params_b.oscs[1].warp1_amount = 0.75;
    params_b.oscs[1].warp2_mode = WarpMode::Fm1;
    params_b.oscs[1].warp2_amount = 0.65;

    let mut eng_a = SynthEngine::new(48_000.0);
    let mut eng_b = SynthEngine::new(48_000.0);
    eng_a.note_on(0, 60, 1.0, None, &params_a);
    eng_b.note_on(0, 60, 1.0, None, &params_b);

    let mut diff_energy = 0.0_f32;
    for _ in 0..512 {
        let (la, ra) = eng_a.process_sample(&params_a, &bank);
        let (lb, rb) = eng_b.process_sample(&params_b, &bank);
        assert!(la.is_finite() && ra.is_finite() && lb.is_finite() && rb.is_finite());
        diff_energy += (la - lb).powi(2);
    }
    assert!(
        diff_energy > 0.1,
        "Expected FM -> Bend+ and Bend+ -> FM to produce distinct waveforms, diff={diff_energy}"
    );
}

#[test]
fn dual_warp_bend_spectrum_fm_rm_and_dual_feedback_produce_finite_audio() {
    let bank = WavetableBank::new();
    let combos = [
        (WarpMode::BendPlus, 0.7, WarpMode::Spectrum, 0.6),
        (WarpMode::Spectrum, 0.6, WarpMode::Spectrum, 0.5),
        (WarpMode::Fm2, 0.65, WarpMode::Rm3, 0.8),
        (WarpMode::Fm2, 0.5, WarpMode::Fm3, 0.5),
    ];

    let render_combo = |w1: WarpMode, a1: f32, w2: WarpMode, a2: f32| -> Vec<f32> {
        let mut engine = SynthEngine::new(48_000.0);
        let mut params = SynthParams::default();
        params.oscs[0].level = 0.8;
        params.oscs[0].warp1_mode = w1;
        params.oscs[0].warp1_amount = a1;
        params.oscs[0].warp2_mode = w2;
        params.oscs[0].warp2_amount = a2;
        params.oscs[1].level = 0.0;
        params.oscs[1].pitch_semitones = 7.0;
        params.oscs[2].level = 0.0;
        params.oscs[2].pitch_semitones = 12.0;

        engine.note_on(0, 60, 1.0, None, &params);
        let mut out = Vec::with_capacity(1024);
        let mut peak = 0.0_f32;
        for _ in 0..1024 {
            let (l, r) = engine.process_sample(&params, &bank);
            assert!(
                l.is_finite() && r.is_finite(),
                "Non-finite audio for ({w1:?}, {w2:?})"
            );
            peak = peak.max(l.abs()).max(r.abs());
            out.push(l);
        }
        assert!(
            peak > 0.05,
            "Expected non-silent audio for ({w1:?}, {w2:?})"
        );
        out
    };

    for (w1, a1, w2, a2) in combos {
        let _ = render_combo(w1, a1, w2, a2);
    }

    // Verify WARP2 actively contributes when paired with a feedback FM1 tap
    let fm2_only_50 = render_combo(WarpMode::Fm2, 0.5, WarpMode::None, 0.0);
    let fm2_and_fm3 = render_combo(WarpMode::Fm2, 0.5, WarpMode::Fm3, 0.5);
    let diff_fm: f32 = fm2_only_50
        .iter()
        .zip(&fm2_and_fm3)
        .map(|(a, b)| (a - b).powi(2))
        .sum();
    assert!(
        diff_fm > 0.1,
        "Expected (Fm2, Fm3) to differ from (Fm2, None), diff={diff_fm}"
    );

    let fm2_only_65 = render_combo(WarpMode::Fm2, 0.65, WarpMode::None, 0.0);
    let fm2_and_rm3 = render_combo(WarpMode::Fm2, 0.65, WarpMode::Rm3, 0.8);
    let diff_rm: f32 = fm2_only_65
        .iter()
        .zip(&fm2_and_rm3)
        .map(|(a, b)| (a - b).powi(2))
        .sum();
    assert!(
        diff_rm > 0.1,
        "Expected (Fm2, Rm3) to differ from (Fm2, None), diff={diff_rm}"
    );
}

#[test]
fn noise_generator_white_pink_brown_and_stereo_decorrelation() {
    use jishyn_dsp::{NoiseType, SynthEngine, SynthParams, WavetableBank};

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render_noise = |noise_type: NoiseType, color: f32, stereo: f32| {
        let mut params = SynthParams::default();
        for osc in &mut params.oscs {
            osc.level = 0.0;
        }
        params.amp_attack_s = 0.001;
        params.filters[0].enabled = false;
        params.noise.enabled = true;
        params.noise.noise_type = noise_type;
        params.noise.color = color;
        params.noise.stereo = stereo;
        params.noise.level = 1.0;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 60, 0.8, None, &params);
        let mut out = Vec::with_capacity(2048);
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
            out.push((l, r));
        }
        out
    };

    for nt in [NoiseType::White, NoiseType::Pink, NoiseType::Brown] {
        let out = render_noise(nt, 0.0, 0.5);
        let rms =
            (out[256..].iter().map(|(l, _)| l * l).sum::<f32>() / (out.len() - 256) as f32).sqrt();
        assert!(
            rms > 0.01,
            "Expected audible RMS for noise type {nt:?}, got {rms}"
        );
    }

    let mono_out = render_noise(NoiseType::White, 0.0, 0.0);
    for &(l, r) in &mono_out {
        assert!(
            (l - r).abs() < 1e-6,
            "Expected identical L/R when stereo=0, got l={l}, r={r}"
        );
    }

    let stereo_out = render_noise(NoiseType::White, 0.0, 1.0);
    let stereo_diff: f32 = stereo_out[256..].iter().map(|(l, r)| (l - r).powi(2)).sum();
    assert!(
        stereo_diff > 0.05,
        "Expected decorrelated L/R when stereo=1.0, diff={stereo_diff}"
    );

    let dark = render_noise(NoiseType::White, -1.0, 0.0);
    let bright = render_noise(NoiseType::White, 1.0, 0.0);
    let hf_ratio = |buf: &[(f32, f32)]| -> f32 {
        let slice = &buf[256..];
        let e_tot: f32 = slice.iter().map(|(l, _)| l * l).sum::<f32>().max(1e-6);
        let e_diff: f32 = slice.windows(2).map(|w| (w[1].0 - w[0].0).powi(2)).sum();
        e_diff / e_tot
    };
    let dark_hf = hf_ratio(&dark);
    let bright_hf = hf_ratio(&bright);
    assert!(
        bright_hf > dark_hf * 2.0,
        "Expected bright color (+1) to have higher HF ratio than dark (-1): bright={bright_hf}, dark={dark_hf}"
    );
}

#[test]
fn dual_multimode_filters_all_topologies_stable_and_audible() {
    use jishyn_dsp::{
        EngineMode, FilterMode, FilterParams, FilterSlope, SynthEngine, SynthParams, WavetableBank,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;
    let modes = [
        (FilterMode::Lp, FilterSlope::Db12),
        (FilterMode::Lp, FilterSlope::Db24),
        (FilterMode::Bp, FilterSlope::Db12),
        (FilterMode::Hp, FilterSlope::Db12),
        (FilterMode::Scream, FilterSlope::Db12),
        (FilterMode::Daft, FilterSlope::Db12),
        (FilterMode::Comb, FilterSlope::Db12),
    ];

    for engine_mode in [EngineMode::Vintage2007, EngineMode::Hq] {
        for (mode, slope) in modes {
            // Musical high-resonance / driven check
            let mut params = SynthParams::default();
            params.engine_mode = engine_mode;
            params.amp_attack_s = 0.002;
            params.oscs[0].wt_pos = 0.75;
            params.filters[0] = FilterParams {
                enabled: true,
                mode,
                slope,
                cutoff_hz: 900.0,
                resonance: 0.85,
                drive: 0.75,
                keytrack: 0.5,
                aux: 0.75,
                mix: 1.,
            };
            params.filters[1].enabled = false;

            let mut eng = SynthEngine::new(sample_rate);
            eng.note_on(0, 60, 0.8, None, &params);
            let mut energy = 0.0_f32;
            for _ in 0..2048 {
                let (l, r) = eng.process_sample(&params, &bank);
                assert!(
                    l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0,
                    "Filter unstable for {mode:?} ({engine_mode:?}): l={l}, r={r}"
                );
                energy += l * l;
            }
            let rms = (energy / 2048.0).sqrt();
            assert!(
                rms > 0.01,
                "Expected audible signal through {mode:?} ({engine_mode:?}), rms={rms}"
            );

            // Extreme self-oscillation stability check
            params.filters[0].resonance = 1.0;
            params.filters[0].drive = 1.0;
            let mut eng_ext = SynthEngine::new(sample_rate);
            eng_ext.note_on(0, 60, 0.8, None, &params);
            for _ in 0..2048 {
                let (l, r) = eng_ext.process_sample(&params, &bank);
                assert!(
                    l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0,
                    "Self-oscillation blew up for {mode:?} ({engine_mode:?}): l={l}, r={r}"
                );
            }
        }
    }
}

#[test]
fn serial_and_parallel_filter_routing_and_source_balance() {
    use jishyn_dsp::{
        FilterMode, FilterParams, FilterRouting, FilterSlope, SynthEngine, SynthParams,
        WavetableBank,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render = |routing: FilterRouting, osc1_bal: f32, flt_mix: f32| {
        let mut params = SynthParams::default();
        params.master_gain = 1.0;
        params.amp_attack_s = 0.002;
        params.oscs[0].level = 1.0;
        params.oscs[0].wt_pos = 0.75; // rich harmonic waveform
        params.filters[0] = FilterParams {
            enabled: true,
            mode: FilterMode::Lp,
            slope: FilterSlope::Db24,
            cutoff_hz: 400.0,
            resonance: 0.2,
            drive: 0.0,
            keytrack: 0.0,
            aux: 1.0,
            mix: 1.,
        };
        params.filters[1] = FilterParams {
            enabled: true,
            mode: FilterMode::Hp,
            slope: FilterSlope::Db12,
            cutoff_hz: 4_000.0,
            resonance: 0.2,
            drive: 0.0,
            keytrack: 0.0,
            aux: 1.0,
            mix: 1.,
        };
        params.routing.filter_routing = routing;
        params.routing.osc_filter_balance[0] = osc1_bal;
        params.routing.filter_mix = flt_mix;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 60, 0.8, None, &params);
        let mut buf = Vec::with_capacity(2048);
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
            buf.push(l);
        }
        buf
    };

    // Serial F1 (LP400) -> F2 (HP4000) with mix=F2 leaves almost no energy
    let serial = render(FilterRouting::Serial, -1.0, 1.0);
    // Parallel F1 + F2 with centered source send and mix passes lows + highs
    let parallel = render(FilterRouting::Parallel, 0.0, 0.0);

    let rms =
        |b: &[f32]| (b[256..].iter().map(|s| s * s).sum::<f32>() / (b.len() - 256) as f32).sqrt();
    let serial_rms = rms(&serial);
    let parallel_rms = rms(&parallel);
    let diff: f32 = serial
        .iter()
        .zip(parallel.iter())
        .map(|(a, b)| (a - b).powi(2))
        .sum();

    assert!(
        parallel_rms > serial_rms * 2.0 && diff > 0.01,
        "Expected Parallel ({parallel_rms}) and Serial ({serial_rms}) routing to differ strongly (diff={diff})"
    );

    // Verify per-source balance routes OSC1 exclusively to F1 vs F2 in Parallel
    let to_f1_only = render(FilterRouting::Parallel, -1.0, -1.0);
    let muted_by_send_to_f2 = render(FilterRouting::Parallel, 1.0, -1.0);
    let f1_rms = rms(&to_f1_only);
    let muted_rms = rms(&muted_by_send_to_f2);
    assert!(
        f1_rms > 0.005 && muted_rms < f1_rms * 0.1,
        "Expected osc_filter_balance=-1.0 routed to F1 to be audible ({f1_rms}) vs balance=+1.0 with mix=-1.0 muted ({muted_rms})"
    );
}

#[test]
fn insert_waveshaper_modes_positions_and_voice_feedback() {
    use jishyn_dsp::{
        FilterMode, FilterParams, FilterSlope, InsertMode, InsertPosition, SynthEngine,
        SynthParams, WavetableBank,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render = |mode: InsertMode, pos: InsertPosition, feedback: f32| {
        let mut params = SynthParams::default();
        params.amp_attack_s = 0.002;
        params.oscs[0].wt_pos = 0.0;
        params.filters[0] = FilterParams {
            enabled: true,
            mode: FilterMode::Lp,
            slope: FilterSlope::Db12,
            cutoff_hz: 1_800.0,
            resonance: 0.25,
            drive: 0.0,
            keytrack: 0.0,
            aux: 1.0,
            mix: 1.,
        };
        params.filters[1] = FilterParams {
            enabled: true,
            mode: FilterMode::Lp,
            slope: FilterSlope::Db12,
            cutoff_hz: 4_000.0,
            resonance: 0.15,
            drive: 0.0,
            keytrack: 0.0,
            aux: 1.0,
            mix: 1.,
        };
        params.routing.inserts[0].mode = mode;
        params.routing.inserts[0].position = pos;
        params.routing.inserts[0].drive = 0.8;
        params.routing.inserts[0].mix = 1.0;
        params.routing.feedback_amount = feedback;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 60, 0.8, None, &params);
        let mut buf = Vec::with_capacity(2048);
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(
                l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0,
                "Insert/feedback unstable for {mode:?} @ {pos:?}: l={l}, r={r}"
            );
            buf.push(l);
        }
        buf
    };

    let baseline = render(InsertMode::Off, InsertPosition::BetweenFilters, 0.0);

    for mode in [
        InsertMode::SineShaper,
        InsertMode::Parabolic,
        InsertMode::Bitcrush,
    ] {
        for pos in [
            InsertPosition::PreFilter,
            InsertPosition::BetweenFilters,
            InsertPosition::PostFilter,
        ] {
            let out = render(mode, pos, 0.85);
            let rms =
                (out[256..].iter().map(|s| s * s).sum::<f32>() / (out.len() - 256) as f32).sqrt();
            let diff: f32 = out
                .iter()
                .zip(baseline.iter())
                .map(|(a, b)| (a - b).powi(2))
                .sum();
            assert!(
                rms > 0.01 && diff > 0.01,
                "Expected audible waveshaping for {mode:?} @ {pos:?}: rms={rms}, diff={diff}"
            );
        }
    }
}

#[test]
fn direct_out_bypasses_filters_inserts_and_feedback() {
    use jishyn_dsp::{
        DirectDest, FilterMode, FilterParams, FilterSlope, InsertMode, InsertPosition, SynthEngine,
        SynthParams, WavetableBank,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render = |osc_direct: bool, filters_on: bool| {
        let mut params = SynthParams::default();
        params.master_gain = 1.0;
        params.amp_attack_s = 0.001;
        params.oscs[0].level = 1.0;
        params.oscs[0].wt_pos = 0.0;
        params.routing.osc_direct[0] = if osc_direct {
            DirectDest::BusA
        } else {
            DirectDest::Off
        };
        params.filters[0] = FilterParams {
            enabled: filters_on,
            mode: FilterMode::Lp,
            slope: FilterSlope::Db24,
            cutoff_hz: 80.0, // heavy attenuation when routed through filter
            resonance: 0.0,
            drive: 0.0,
            keytrack: 0.0,
            aux: 1.0,
            mix: 1.,
        };
        params.routing.inserts[0].mode = if filters_on {
            InsertMode::SoftClip
        } else {
            InsertMode::Off
        };
        params.routing.inserts[0].position = InsertPosition::PreFilter;
        params.routing.inserts[0].drive = 1.0;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 84, 0.8, None, &params);
        let mut buf = Vec::with_capacity(2048);
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
            buf.push(l);
        }
        buf
    };

    let direct_with_heavy_filter = render(true, true);
    let direct_without_filter = render(true, false);
    let filtered = render(false, true);

    let max_diff: f32 = direct_with_heavy_filter
        .iter()
        .zip(direct_without_filter.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        max_diff < 1e-6,
        "Direct out should completely bypass filters/inserts, max_diff={max_diff}"
    );

    let rms =
        |b: &[f32]| (b[1024..].iter().map(|s| s * s).sum::<f32>() / (b.len() - 1024) as f32).sqrt();
    let direct_rms = rms(&direct_with_heavy_filter);
    let filtered_rms = rms(&filtered);
    assert!(
        direct_rms > filtered_rms * 10.0,
        "Direct out ({direct_rms}) should remain full amplitude even when Filter 1 is at 80 Hz (filtered={filtered_rms})"
    );
}

#[test]
fn osc_keytrack_off_locks_pitch_to_c3() {
    use jishyn_dsp::{SynthEngine, SynthParams, WavetableBank};

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render_note = |note: u8, keytrack: bool| {
        let mut params = SynthParams::default();
        params.amp_attack_s = 0.001;
        params.filters[0].enabled = false;
        params.oscs[0].keytrack = keytrack;
        params.oscs[0].pitch_semitones = 3.0; // verify tuning offset still applies

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, note, 0.8, None, &params);
        let mut buf = Vec::with_capacity(1024);
        for _ in 0..1024 {
            let (l, _) = eng.process_sample(&params, &bank);
            buf.push(l);
        }
        buf
    };

    let c3 = render_note(60, false);
    let c5_locked = render_note(84, false);
    let c5_tracked = render_note(84, true);

    let diff_locked: f32 = c3
        .iter()
        .zip(c5_locked.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        diff_locked < 1e-5,
        "Expected keytrack=false on C5 to match C3 identically, max_diff={diff_locked}"
    );

    let diff_tracked: f32 = c3
        .iter()
        .zip(c5_tracked.iter())
        .map(|(a, b)| (a - b).powi(2))
        .sum();
    assert!(
        diff_tracked > 0.5,
        "Expected keytrack=true on C5 to differ from C3, diff={diff_tracked}"
    );
}

#[test]
fn multi_filters_and_dual_inserts_are_stable_and_audible() {
    use jishyn_dsp::{
        EngineMode, FilterMode, FilterParams, FilterSlope, InsertMode, InsertPosition, SynthEngine,
        SynthParams, WavetableBank, evaluate_filter_response_db,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    for mode in [
        FilterMode::HpPeak,
        FilterMode::HpNotch,
        FilterMode::LpNotch,
        FilterMode::LpPeak,
    ] {
        let fp = FilterParams {
            enabled: true,
            mode,
            slope: FilterSlope::Db12,
            cutoff_hz: 600.0,
            resonance: 0.75,
            drive: 0.5,
            keytrack: 0.0,
            aux: 0.65,
            mix: 1.,
        };
        assert!(evaluate_filter_response_db(&fp, 1_000.0).is_finite());

        let mut params = SynthParams::default();
        params.engine_mode = EngineMode::Hq;
        params.amp_attack_s = 0.002;
        params.oscs[0].wt_pos = 0.75;
        params.filters[0] = fp;
        params.routing.inserts[0].mode = InsertMode::SoftClip;
        params.routing.inserts[0].position = InsertPosition::PreFilter;
        params.routing.inserts[0].drive = 0.7;
        params.routing.inserts[1].mode = InsertMode::Parabolic;
        params.routing.inserts[1].position = InsertPosition::PostFilter;
        params.routing.inserts[1].drive = 0.6;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 60, 0.8, None, &params);
        let mut energy = 0.0_f32;
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(
                l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0,
                "Multi-filter/dual-insert unstable for {mode:?}: l={l}, r={r}"
            );
            energy += l * l;
        }
        let rms = (energy / 2048.0).sqrt();
        assert!(
            rms > 0.01,
            "Expected audible output for {mode:?}, rms={rms}"
        );
    }
}

#[test]
fn filter_slopes_6_to_48_db_per_octave_audio_and_response() {
    use jishyn_dsp::{
        FilterMode, FilterParams, FilterSlope, SynthEngine, SynthParams, WavetableBank,
        evaluate_filter_response_db,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;
    let slopes = [
        FilterSlope::Db6,
        FilterSlope::Db12,
        FilterSlope::Db24,
        FilterSlope::Db36,
        FilterSlope::Db48,
    ];

    for mode in [FilterMode::Lp, FilterMode::Bp, FilterMode::Hp] {
        let mut prev_stopband_db = f32::INFINITY;
        let stopband_freq = match mode {
            FilterMode::Lp => 8_000.0,
            FilterMode::Hp => 125.0,
            FilterMode::Bp => 8_000.0,
            _ => 8_000.0,
        };

        for slope in slopes {
            let fp = FilterParams {
                enabled: true,
                mode,
                slope,
                cutoff_hz: 1_000.0,
                resonance: 0.35,
                drive: 0.0,
                keytrack: 0.0,
                aux: 1.0,
                mix: 1.,
            };
            let db = evaluate_filter_response_db(&fp, stopband_freq);
            assert!(
                db.is_finite() && db <= prev_stopband_db + 0.01,
                "Expected steeper stopband attenuation for {mode:?} {slope:?}: db={db}, prev={prev_stopband_db}"
            );
            prev_stopband_db = db;

            // Verify audio stability at high resonance (resonance = 1.0)
            let mut params = SynthParams::default();
            params.amp_attack_s = 0.002;
            params.oscs[0].wt_pos = 0.75;
            params.filters[0] = FilterParams {
                resonance: 1.0,
                ..fp
            };
            let mut eng = SynthEngine::new(sample_rate);
            eng.note_on(0, 60, 0.8, None, &params);
            for _ in 0..2048 {
                let (l, r) = eng.process_sample(&params, &bank);
                assert!(
                    l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0,
                    "Filter slope unstable at max resonance for {mode:?} {slope:?}: l={l}, r={r}"
                );
            }
        }
    }
}

#[test]
fn tube_mech_and_cascaded_insert_shapers_per_voice_isolation() {
    use jishyn_dsp::{InsertMode, InsertPosition, SynthEngine, SynthParams, WavetableBank};

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    for mode in [
        InsertMode::Tube,
        InsertMode::Mech,
        InsertMode::TubeToMech,
        InsertMode::MechToTube,
    ] {
        let mut params = SynthParams::default();
        params.master_gain = 1.0;
        params.amp_attack_s = 0.002;
        params.oscs[0].wt_pos = 0.25;
        params.routing.inserts[0].mode = mode;
        params.routing.inserts[0].position = InsertPosition::PostFilter;
        params.routing.inserts[0].drive = 0.85;
        params.routing.inserts[0].mix = 1.0;

        // Render note A alone, note B alone, and A+B chord together
        let mut eng_a = SynthEngine::new(sample_rate);
        eng_a.note_on(0, 48, 0.8, None, &params);

        let mut eng_b = SynthEngine::new(sample_rate);
        eng_b.note_on(0, 55, 0.8, None, &params);

        let mut eng_chord = SynthEngine::new(sample_rate);
        eng_chord.note_on(0, 48, 0.8, None, &params);
        eng_chord.note_on(0, 55, 0.8, None, &params);

        let mut peak = 0.0_f32;
        let mut max_intermod_err = 0.0_f32;
        for _ in 0..1024 {
            let (la, ra) = eng_a.process_sample(&params, &bank);
            let (lb, rb) = eng_b.process_sample(&params, &bank);
            let (lc, rc) = eng_chord.process_sample(&params, &bank);

            assert!(
                lc.is_finite() && rc.is_finite() && lc.abs() < 2.5 && rc.abs() < 2.5,
                "Insert mode {mode:?} blew up: lc={lc}, rc={rc}"
            );
            peak = peak.max(la.abs()).max(ra.abs());
            max_intermod_err = max_intermod_err
                .max((lc - (la + lb)).abs())
                .max((rc - (ra + rb)).abs());
        }

        assert!(
            peak > 0.05 && peak <= 1.2,
            "Unexpected peak for {mode:?}: {peak}"
        );
        assert!(
            max_intermod_err < 1e-4,
            "Expected zero polyphonic intermodulation for {mode:?}, err={max_intermod_err}"
        );
    }
}

#[test]
fn mod_matrix_32_slots_envelopes_and_modseq_modulate_destinations() {
    use jishyn_dsp::{
        MAX_MODSEQ_STEPS, ModDestination, ModMatrixSource, ModSeqPlayMode, ModSeqRetrig,
        ModSeqShapePreset, ModSeqSyncMode, ModSlot, SynthEngine, SynthParams, WavetableBank,
        evaluate_adsr_preview, evaluate_modseq_curve,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    // 1. Verify all 32 modulation matrix slots evaluate simultaneously + bipolar/unipolar math
    let mut params = SynthParams::default();
    params.master_gain = 1.0;
    params.amp_attack_s = 0.001;
    params.filters[0].enabled = false;
    params.oscs[0].level = 0.25;
    for slot in &mut params.mod_matrix.slots[..32] {
        *slot = ModSlot {
            source: ModMatrixSource::ModWheel,
            destination: ModDestination::Osc1Level,
            depth: 0.01,
            bipolar: false,
            enabled: true,
            ..ModSlot::default()
        };
    }
    params.mod_matrix.rebuild_index();
    let mut eng_lo = SynthEngine::new(sample_rate);
    eng_lo.set_mod_wheel(0.0);
    eng_lo.note_on(0, 60, 1.0, None, &params);
    let mut eng_hi = SynthEngine::new(sample_rate);
    eng_hi.set_mod_wheel(1.0);
    eng_hi.note_on(0, 60, 1.0, None, &params);

    let rms_of = |e: &mut SynthEngine, p: &SynthParams, n: usize| {
        let mut s = 0.0_f32;
        for _ in 0..n {
            let (l, r) = e.process_sample(p, &bank);
            assert!(l.is_finite() && r.is_finite());
            s += l * l + r * r;
        }
        (s / (2.0 * n as f32)).sqrt()
    };
    let rms_lo = rms_of(&mut eng_lo, &params, 512);
    let rms_hi = rms_of(&mut eng_hi, &params, 512);
    assert!(
        rms_hi > rms_lo * 2.0,
        "Expected 32 ModWheel slots (+0.32 total level) to boost RMS substantially: lo={rms_lo}, hi={rms_hi}"
    );
    // Telemetry should reflect summed dest_offset (~0.32) and MW level (~1.0)
    let tel = eng_hi.telemetry();
    assert!((tel.dest_offset(ModDestination::Osc1Level) - 0.32).abs() < 1e-3);
    assert!((tel.source_level(ModMatrixSource::ModWheel) - 1.0).abs() < 1e-3);

    // 2. Bipolar Aftertouch + Env2 + Velocity + Keytrack checks
    let mut bp_params = SynthParams::default();
    bp_params.filters[0].enabled = false;
    bp_params.oscs[0].level = 0.5;
    bp_params.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::Aftertouch,
        destination: ModDestination::Osc1Level,
        depth: 0.4,
        bipolar: true,
        enabled: true,
        ..ModSlot::default()
    };
    bp_params.mod_matrix.slots[1] = ModSlot {
        source: ModMatrixSource::Env2,
        destination: ModDestination::Filter1Cutoff,
        depth: 0.5,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    bp_params.mod_matrix.slots[2] = ModSlot {
        source: ModMatrixSource::Velocity,
        destination: ModDestination::Osc1WtPos,
        depth: 0.5,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    bp_params.mod_matrix.slots[3] = ModSlot {
        source: ModMatrixSource::Keytrack,
        destination: ModDestination::Osc1Pitch,
        depth: 0.25,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    bp_params.mod_matrix.rebuild_index();
    bp_params.mod_envs[0].attack_s = 0.001;
    bp_params.mod_envs[0].sustain = 1.0;

    let mut eng_bp = SynthEngine::new(sample_rate);
    eng_bp.set_aftertouch(0.0); // bipolar -> -1.0 -> -0.4 offset
    eng_bp.note_on(0, 72, 0.8, None, &bp_params);
    for _ in 0..256 {
        eng_bp.process_sample(&bp_params, &bank);
    }
    let tel_bp = eng_bp.telemetry();
    assert!((tel_bp.dest_offset(ModDestination::Osc1Level) - (-0.4)).abs() < 1e-3);
    assert!(tel_bp.dest_offset(ModDestination::Filter1Cutoff) > 0.2);
    assert!((tel_bp.dest_offset(ModDestination::Osc1WtPos) - 0.4).abs() < 1e-3);
    assert!(tel_bp.dest_offset(ModDestination::Osc1Pitch) > 0.1);
    assert!(evaluate_adsr_preview(&bp_params.mod_envs[0], 0.5).is_finite());

    // 3. ModSeq curve presets, tension, Loop / OneShot / PingPong, PolyVoice & MonoGlobal
    let mut seq_params = SynthParams::default();
    ModSeqShapePreset::RampUp.apply_to_sequence(&mut seq_params.modseq_steps.seqs[0], 8);
    seq_params.modseq_steps.seqs[0][0].tension = 0.5;
    seq_params.modseqs[0].sync_mode = ModSeqSyncMode::Free;
    seq_params.modseqs[0].rate_norm = 0.767; // ~10.0 Hz
    seq_params.modseqs[0].play_mode = ModSeqPlayMode::OneShot;
    seq_params.modseqs[0].retrig = ModSeqRetrig::MonoGlobal;
    seq_params.modseqs[0].smooth = 0.0;
    let c0 = evaluate_modseq_curve(&seq_params.modseq_steps.seqs[0], 8, 0.0);
    let c1 = evaluate_modseq_curve(&seq_params.modseq_steps.seqs[0], 8, 0.99);
    assert!(
        c1 > c0 + 0.7,
        "RampUp curve expected to rise: c0={c0}, c1={c1}"
    );

    let mut ms_steps = seq_params.modseq_steps.seqs[0];
    ModSeqShapePreset::SampleAndHold.apply_to_sequence(&mut ms_steps, MAX_MODSEQ_STEPS);
    assert!(ms_steps[0].start_level == ms_steps[0].end_level);

    seq_params.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModSeq1,
        destination: ModDestination::Osc1Warp,
        depth: 0.75,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    seq_params.mod_matrix.rebuild_index();
    let mut eng_ms = SynthEngine::new(sample_rate);
    eng_ms.note_on(0, 60, 0.9, None, &seq_params);
    for _ in 0..8000 {
        let (l, r) = eng_ms.process_sample(&seq_params, &bank);
        assert!(l.is_finite() && r.is_finite());
    }
    let tel_ms = eng_ms.telemetry();
    // At 10 Hz over 0.166 s, OneShot should be completed near phase 1.0 (offset ~0.75)
    assert!(tel_ms.modseq_phase(0) > 0.95);
    assert!(tel_ms.dest_offset(ModDestination::Osc1Warp) > 0.6);

    // PingPong reverses direction cleanly without exceeding [0, 1)
    seq_params.modseqs[1].play_mode = ModSeqPlayMode::PingPong;
    seq_params.modseqs[1].retrig = ModSeqRetrig::PolyVoice;
    for _ in 0..4000 {
        eng_ms.process_sample(&seq_params, &bank);
    }
    let p1 = eng_ms.telemetry().modseq_phase(1);
    assert!((0.0..=1.0).contains(&p1));
}

#[test]
fn test_modseq_stamps_and_mseg_curve() {
    use jishyn_dsp::{
        LfoPreset, MAX_MODSEQ_STEPS, MAX_MSEG_NODES, ModDestination, ModMatrixSource, ModSeqMode,
        ModSeqStep, ModSeqStepShape, ModSeqSyncMode, ModSlot, MsegCurve, MsegNode,
        evaluate_modseq_curve, evaluate_modseq_curve_with_swing, evaluate_mseg_curve,
        evaluate_step_shape,
    };

    // 1. Verify all 18 MODSEQ palette curves (single-cycle + 2x/3x subdivisions) evaluate cleanly
    assert_eq!(ModSeqStepShape::PALETTE.len(), 18);
    for &shape in &ModSeqStepShape::PALETTE {
        let step = ModSeqStep::stamped(shape, 0.8, 0.0);
        for k in 0..=20 {
            let t = k as f32 / 20.0;
            let v = evaluate_step_shape(step, t);
            assert!(v.is_finite() && (0.0..=1.0).contains(&v));
        }
    }
    let ramp2x = ModSeqStep::stamped(ModSeqStepShape::RampDown2x, 0.8, 0.0);
    assert!(evaluate_step_shape(ramp2x, 0.1) > evaluate_step_shape(ramp2x, 0.4));
    assert!(evaluate_step_shape(ramp2x, 0.6) > evaluate_step_shape(ramp2x, 0.9));
    let sqr2x = ModSeqStep::stamped(ModSeqStepShape::Square2x, 0.8, 0.0);
    assert!((evaluate_step_shape(sqr2x, 0.1) - 0.8).abs() < 1e-4);
    assert!(evaluate_step_shape(sqr2x, 0.35).abs() < 1e-4);
    assert!((evaluate_step_shape(sqr2x, 0.6) - 0.8).abs() < 1e-4);
    assert!(evaluate_step_shape(sqr2x, 0.85).abs() < 1e-4);
    let tri3x = ModSeqStep::stamped(ModSeqStepShape::TriSine3x, 0.8, 0.0);
    assert!(evaluate_step_shape(tri3x, 1.0 / 6.0) > 0.75);
    assert!(evaluate_step_shape(tri3x, 3.0 / 6.0) > 0.75);
    assert!(evaluate_step_shape(tri3x, 5.0 / 6.0) > 0.75);

    let mut steps = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
    for (idx, &shape) in ModSeqStepShape::PALETTE
        .iter()
        .take(MAX_MODSEQ_STEPS)
        .enumerate()
    {
        steps[idx] = ModSeqStep::stamped(shape, 0.8, 0.0);
    }

    // Default straight evaluation vs experimental alternating groove swing
    let arches = [ModSeqStep::stamped(ModSeqStepShape::SineArchUp, 1.0, 0.0); MAX_MODSEQ_STEPS];
    // Centered at t = 0.5 of step 0 and step 1 (1.0 - centered)
    let p0_straight = evaluate_modseq_curve(&arches, 8, (0.5) / 8.0);
    let p1_straight = evaluate_modseq_curve(&arches, 8, (1.5) / 8.0);
    assert!((p0_straight - 1.0).abs() < 1e-4 && (p1_straight - 1.0).abs() < 1e-4);
    let p0_early = evaluate_modseq_curve(&arches, 8, (0.28) / 8.0);
    let p1_early = evaluate_modseq_curve(&arches, 8, (1.28) / 8.0);
    assert!((p0_early - p1_early).abs() < 1e-4);
    // Experimental swing warps even steps early while odd steps stay centered
    let p0_swing_early = evaluate_modseq_curve_with_swing(&arches, 8, (0.28) / 8.0, true);
    let p1_swing_early = evaluate_modseq_curve_with_swing(&arches, 8, (1.28) / 8.0, true);
    assert!(
        p0_swing_early > p1_swing_early + 0.15,
        "Experimental groove swing should shift step 0 peak early relative to step 1"
    );
    // Step 0 = Flat (0.8), Step 7 = SineArchUp (~0 at start, ~0.8 at mid), Step 10 = Pulse (0.8 first half, 0.0 second half)
    assert!((evaluate_modseq_curve(&steps, 16, 0.5 / 16.0) - 0.8).abs() < 1e-4);
    assert!(evaluate_modseq_curve(&steps, 16, 7.01 / 16.0) < 0.06);
    assert!((evaluate_modseq_curve(&steps, 16, 7.5 / 16.0) - 0.8).abs() < 1e-3);
    assert!((evaluate_modseq_curve(&steps, 16, 10.25 / 16.0) - 0.8).abs() < 1e-4);
    assert!(evaluate_modseq_curve(&steps, 16, 10.75 / 16.0).abs() < 1e-4);

    // 2. Verify all 9 LFO presets (including Sine) & multi-node MSEG curve + zero-allocation evaluation
    assert_eq!(LfoPreset::ALL.len(), 9);
    for &preset in &LfoPreset::ALL {
        let curve = preset.to_mseg();
        for k in 0..=20 {
            let v = evaluate_mseg_curve(&curve, k as f32 / 20.0);
            assert!(v.is_finite() && (0.0..=1.0).contains(&v));
        }
    }
    let sine_curve = LfoPreset::Sine.to_mseg();
    assert!((evaluate_mseg_curve(&sine_curve, 0.0) - 0.5).abs() < 1e-4);
    assert!((evaluate_mseg_curve(&sine_curve, 0.25) - 1.0).abs() < 1e-4);
    assert!((evaluate_mseg_curve(&sine_curve, 0.5) - 0.5).abs() < 1e-4);
    assert!((evaluate_mseg_curve(&sine_curve, 0.75) - 0.0).abs() < 1e-4);
    assert!((evaluate_mseg_curve(&sine_curve, 1.0) - 0.5).abs() < 1e-4);
    let mid_rise = evaluate_mseg_curve(&sine_curve, 0.125);
    assert!(
        mid_rise > 0.75 && mid_rise < 0.95,
        "Sine 1/8th phase expected ~0.85, got {mid_rise}"
    );

    let mut mseg = MsegCurve {
        nodes: [MsegNode::default(); MAX_MSEG_NODES],
        num_nodes: 3,
    };
    mseg.nodes[0] = MsegNode {
        time_x: 0.0,
        level_y: 0.1,
        tension: 0.0,
    };
    mseg.nodes[1] = MsegNode {
        time_x: 0.25,
        level_y: 1.0,
        tension: 0.0,
    };
    mseg.nodes[2] = MsegNode {
        time_x: 1.0,
        level_y: 0.0,
        tension: 0.0,
    };
    assert!((evaluate_mseg_curve(&mseg, 0.0) - 0.1).abs() < 1e-5);
    assert!((evaluate_mseg_curve(&mseg, 0.25) - 1.0).abs() < 1e-5);
    assert!((evaluate_mseg_curve(&mseg, 0.625) - 0.5).abs() < 1e-5);

    let bank = WavetableBank::new();
    let mut params = SynthParams::default();
    params.modseqs[0].mode = ModSeqMode::Mseg;
    params.modseqs[0].sync_mode = ModSeqSyncMode::Free;
    params.modseqs[0].rate_norm = 0.634; // ~4.0 Hz
    params.modseqs[0].smooth = 0.0;
    params.modseq_steps.msegs[0] = mseg;
    params.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModSeq1,
        destination: ModDestination::Filter1Cutoff,
        depth: 0.5,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    params.mod_matrix.rebuild_index();

    let mut engine = SynthEngine::new(48_000.0);
    engine.note_on(0, 60, 1.0, None, &params);
    for _ in 0..3000 {
        let (l, r) = engine.process_sample(&params, &bank);
        assert!(l.is_finite() && r.is_finite());
    }
    let tel = engine.telemetry();
    assert!(tel.modseq_phase(0) > 0.2 && tel.modseq_phase(0) < 0.35);
    assert!(tel.dest_offset(ModDestination::Filter1Cutoff) > 0.35);
}

#[test]
fn modseq_32_steps_half_speed_spans_and_row_modulation() {
    use jishyn_dsp::{
        MAX_MODSEQ_STEPS, MODSEQ_PALETTE_TILES, ModDestination, ModMatrixSource, ModSeqParams,
        ModSeqPlayMode, ModSeqRetrig, ModSeqRowMode, ModSeqRowStart, ModSeqState, ModSeqStep,
        ModSeqStepShape, ModSeqStepSpan, ModSeqSyncMode, ModSlot, MsegCurve, evaluate_step_shape,
        resolve_modseq_step,
    };

    assert_eq!(MAX_MODSEQ_STEPS, 32);
    assert_eq!(MODSEQ_PALETTE_TILES.len(), 36);

    // 1. Half-speed spans are continuous across adjacent steps
    for shape in [
        ModSeqStepShape::RampUp,
        ModSeqStepShape::RampDown,
        ModSeqStepShape::ExpUp,
        ModSeqStepShape::LogUp,
        ModSeqStepShape::SineArchUp,
        ModSeqStepShape::Triangle,
        ModSeqStepShape::SCurve,
    ] {
        let s_a = ModSeqStep::stamped_with_span(shape, 0.9, 0.0, ModSeqStepSpan::HalfFirst);
        let s_b = ModSeqStep::stamped_with_span(shape, 0.9, 0.0, ModSeqStepSpan::HalfSecond);
        let end_a = evaluate_step_shape(s_a, 1.0);
        let start_b = evaluate_step_shape(s_b, 0.0);
        assert!(
            (end_a - start_b).abs() < 1e-4,
            "Half-speed continuity failed for {shape:?}: end_a={end_a}, start_b={start_b}"
        );
    }

    // 2. Step resolution for Row 1 / Row 2 in Continue and LoopRow modes
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row1, ModSeqRowMode::Continue, 0.0, 0.0).0,
        0
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row1, ModSeqRowMode::Continue, 0.0, 0.5).0,
        16
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.0).0,
        16
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.5).0,
        0
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row2, ModSeqRowMode::LoopRow, 0.0, 0.25).0,
        20
    );

    // 3. LoopRow keeps constant per-step speed (32 steps @ 2 Bars = 16 steps per 1 Bar)
    let mut ms_loop = ModSeqState::new();
    let p_loop = ModSeqParams {
        sync_mode: ModSeqSyncMode::Straight,
        rate_norm: 0.25, // "2 Bars" at 120 BPM = 0.25 Hz (4s for 32 steps, 2s for 16 steps)
        play_mode: ModSeqPlayMode::Loop,
        num_steps: 32,
        smooth: 0.0,
        start_row: ModSeqRowStart::Row2,
        row_mode: ModSeqRowMode::LoopRow,
        ..ModSeqParams::default()
    };
    let mut steps = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
    for c in 0..16 {
        steps[c] = ModSeqStep::stamped(ModSeqStepShape::Flat, 0.2, 0.0);
        steps[16 + c] = ModSeqStep::stamped(ModSeqStepShape::Flat, 0.85, 0.0);
    }
    // 1.0 second at 120 BPM = 0.5 bars = 8 steps -> halfway through Row 2 (phase ~ 0.5)
    let val_r2 = ms_loop.advance_with_mseg(1.0, 120.0, &p_loop, &steps, &MsegCurve::default());
    assert!(
        (val_r2 - 0.85).abs() < 1e-4,
        "Expected Row 2 value 0.85, got {val_r2}"
    );
    assert!(
        (ms_loop.phase - 0.5).abs() < 1e-3,
        "Expected half-row phase 0.5, got {}",
        ms_loop.phase
    );

    // 4. Mod Matrix ModSeq1Row switches seamlessly between Row 1 and Row 2 mid-playback
    let bank = WavetableBank::new();
    let mut params = SynthParams::default();
    params.modseqs[0].num_steps = 32;
    params.modseqs[0].row_mode = ModSeqRowMode::LoopRow;
    params.modseqs[0].retrig = ModSeqRetrig::PolyVoice;
    params.modseqs[0].smooth = 0.0;
    params.modseq_steps.seqs[0] = steps;
    params.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModWheel,
        destination: ModDestination::ModSeq1Row,
        depth: 1.0,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    params.mod_matrix.slots[1] = ModSlot {
        source: ModMatrixSource::ModSeq1,
        destination: ModDestination::Osc1Warp,
        depth: 1.0,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    params.mod_matrix.rebuild_index();

    let mut eng = SynthEngine::new(48_000.0);
    eng.set_mod_wheel(0.0);
    eng.note_on(0, 60, 0.9, None, &params);
    for _ in 0..1000 {
        eng.process_sample(&params, &bank);
    }
    assert!((eng.telemetry().dest_offset(ModDestination::Osc1Warp) - 0.2).abs() < 0.05);

    eng.set_mod_wheel(1.0);
    for _ in 0..1000 {
        eng.process_sample(&params, &bank);
    }
    assert!((eng.telemetry().dest_offset(ModDestination::Osc1Warp) - 0.85).abs() < 0.05);

    // 5. Block-size / tick-rate invariance across 44.1 kHz and 48 kHz (1-step vs 512-step)
    for sr in [44_100.0_f32, 48_000.0_f32] {
        let mut ms_fine = ModSeqState::new();
        let mut ms_coarse = ModSeqState::new();
        let dt_fine = 1.0 / sr;
        let dt_coarse = 512.0 / sr;
        let mut out_fine = 0.0;
        let mut out_coarse = 0.0;
        for _ in 0..4 {
            for _ in 0..512 {
                out_fine = ms_fine.advance_with_mseg(
                    dt_fine,
                    120.0,
                    &p_loop,
                    &steps,
                    &MsegCurve::default(),
                );
            }
            out_coarse = ms_coarse.advance_with_mseg(
                dt_coarse,
                120.0,
                &p_loop,
                &steps,
                &MsegCurve::default(),
            );
        }
        assert!(
            (out_fine - out_coarse).abs() < 1e-4 && (ms_fine.phase - ms_coarse.phase).abs() < 1e-4,
            "Sample-rate {sr} block invariance failed: fine={out_fine}, coarse={out_coarse}"
        );
    }

    // 6. OneShot & PingPong with Row2 + Continue / LoopRow and partial Row 2 lengths (20, 24, 31)
    assert_eq!(
        resolve_modseq_step(20, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.0).0,
        16
    );
    assert_eq!(
        resolve_modseq_step(20, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.25).0,
        1
    );
    assert_eq!(
        resolve_modseq_step(24, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.5).0,
        4
    );
    assert_eq!(
        resolve_modseq_step(31, ModSeqRowStart::Row2, ModSeqRowMode::Continue, 0.0, 0.45).0,
        29
    );

    let mut ms_oneshot = ModSeqState::new();
    let p_oneshot = ModSeqParams {
        play_mode: ModSeqPlayMode::OneShot,
        sync_mode: ModSeqSyncMode::Free,
        rate_norm: 0.767, // ~10 Hz
        num_steps: 24,
        smooth: 0.0,
        start_row: ModSeqRowStart::Row2,
        row_mode: ModSeqRowMode::Continue,
        ..ModSeqParams::default()
    };
    for _ in 0..20 {
        ms_oneshot.advance_with_mseg(0.02, 120.0, &p_oneshot, &steps, &MsegCurve::default());
    }
    assert!(ms_oneshot.completed);

    let mut ms_pp = ModSeqState::new();
    let p_pp = ModSeqParams {
        play_mode: ModSeqPlayMode::PingPong,
        ..p_oneshot
    };
    for _ in 0..20 {
        let v = ms_pp.advance_with_mseg(0.02, 120.0, &p_pp, &steps, &MsegCurve::default());
        assert!(v.is_finite() && (0.0..=1.0).contains(&v));
    }

    // 7. NaN and out-of-range row_mod safety
    assert_eq!(
        resolve_modseq_step(
            32,
            ModSeqRowStart::Row1,
            ModSeqRowMode::LoopRow,
            f32::NAN,
            0.0
        )
        .0,
        0
    );
    assert_eq!(
        resolve_modseq_step(
            32,
            ModSeqRowStart::Row2,
            ModSeqRowMode::LoopRow,
            f32::NAN,
            0.0
        )
        .0,
        16
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row2, ModSeqRowMode::LoopRow, -10.0, 0.0).0,
        0
    );
    assert_eq!(
        resolve_modseq_step(32, ModSeqRowStart::Row1, ModSeqRowMode::LoopRow, 10.0, 0.0).0,
        16
    );

    // 8. 4-step (12th-note) Quarter1..=Quarter4 triplet spans and fill_modseq_row_with_tile
    use jishyn_dsp::fill_modseq_row_with_tile;
    let q_spans = [
        ModSeqStepSpan::Quarter1,
        ModSeqStepSpan::Quarter2,
        ModSeqStepSpan::Quarter3,
        ModSeqStepSpan::Quarter4,
    ];
    for shape in [
        ModSeqStepShape::RampDown3x,
        ModSeqStepShape::TriSine3x,
        ModSeqStepShape::Square3x,
    ] {
        for w in q_spans.windows(2) {
            let s_a = ModSeqStep::stamped_with_span(shape, 1.0, 0.0, w[0]);
            let s_b = ModSeqStep::stamped_with_span(shape, 1.0, 0.0, w[1]);
            let end_a = evaluate_step_shape(s_a, 1.0);
            let start_b = evaluate_step_shape(s_b, 0.0);
            assert!(
                (end_a - start_b).abs() < 1e-4,
                "Quarter boundary continuity failed for {shape:?}: {end_a} vs {start_b}"
            );
        }
    }
    // Verify RampDown3x falls across cycle 1 and Square3x pulses inside Quarter1
    let ramp_q1 = ModSeqStep::stamped_with_span(
        ModSeqStepShape::RampDown3x,
        1.0,
        0.0,
        ModSeqStepSpan::Quarter1,
    );
    assert!(evaluate_step_shape(ramp_q1, 0.1) > evaluate_step_shape(ramp_q1, 0.8));
    let sqr_q1 = ModSeqStep::stamped_with_span(
        ModSeqStepShape::Square3x,
        1.0,
        0.0,
        ModSeqStepSpan::Quarter1,
    );
    assert!((evaluate_step_shape(sqr_q1, 0.1) - 1.0).abs() < 1e-4);
    assert!(evaluate_step_shape(sqr_q1, 0.8).abs() < 1e-4);

    // Verify 2-step (24th-note) triplet tiles MODSEQ_PALETTE_TILES[27..=29]
    for (idx, expected_shape) in [
        (27usize, ModSeqStepShape::RampDown3x),
        (28, ModSeqStepShape::TriSine3x),
        (29, ModSeqStepShape::Square3x),
    ] {
        let tile = MODSEQ_PALETTE_TILES[idx];
        assert_eq!(tile.shape, expected_shape);
        assert_eq!(tile.stamp_steps, 2);
        let mut seq_24 = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
        fill_modseq_row_with_tile(&mut seq_24, 0, tile);
        assert_eq!(seq_24[0].span, ModSeqStepSpan::HalfFirst);
        assert_eq!(seq_24[1].span, ModSeqStepSpan::HalfSecond);
        let end_a = evaluate_step_shape(seq_24[0], 1.0);
        let start_b = evaluate_step_shape(seq_24[1], 0.0);
        assert!(
            (end_a - start_b).abs() < 1e-4,
            "24th-note Half boundary continuity failed for {expected_shape:?}: {end_a} vs {start_b}"
        );
    }
    // Verify 4-step TriSine3x produces 3 peaks at 1/6, 3/6, 5/6 of the 4-step span
    let tri_tile = MODSEQ_PALETTE_TILES[31]; // 4-step TriSine3x
    assert_eq!(tri_tile.stamp_steps, 4);
    let mut seq_fill = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
    fill_modseq_row_with_tile(&mut seq_fill, 1, tri_tile);
    assert_eq!(seq_fill[0], ModSeqStep::default());
    assert_eq!(seq_fill[16].span, ModSeqStepSpan::Quarter1);
    assert_eq!(seq_fill[17].span, ModSeqStepSpan::Quarter2);
    assert_eq!(seq_fill[18].span, ModSeqStepSpan::Quarter3);
    assert_eq!(seq_fill[19].span, ModSeqStepSpan::Quarter4);
    // Peaks at 1/6 (step 16, local_t=2/3), 3/6 (step 18, local_t=0.0), 5/6 (step 19, local_t=1/3)
    assert!(evaluate_step_shape(seq_fill[16], 2.0 / 3.0) > 0.99);
    assert!(evaluate_step_shape(seq_fill[18], 0.0) > 0.99);
    assert!(evaluate_step_shape(seq_fill[19], 1.0 / 3.0) > 0.99);
}

#[test]
fn osc_pitch_range_minus_48_to_plus_48_and_auto_sleep() {
    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let render = |note: u8, pitch_semitones: f32| {
        let mut params = SynthParams::default();
        params.amp_attack_s = 0.001;
        params.filters[0].enabled = false;
        params.filters[1].enabled = false;
        params.oscs[0].keytrack = true;
        params.oscs[0].pitch_semitones = pitch_semitones;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, note, 0.9, None, &params);
        // Skip attack transient so steady-state periodic waveform is measured cleanly
        for _ in 0..512 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
        }
        let mut buf = Vec::with_capacity(32_768);
        for _ in 0..32_768 {
            let (l, r) = eng.process_sample(&params, &bank);
            assert!(l.is_finite() && r.is_finite());
            buf.push(l);
        }
        buf
    };

    let dft_mag = |buf: &[f32], freq_hz: f32| -> f32 {
        let step = core::f32::consts::TAU * freq_hz / sample_rate;
        let mut re = 0.0_f32;
        let mut im = 0.0_f32;
        for (i, &s) in buf.iter().enumerate() {
            let angle = step * i as f32;
            re += s * angle.cos();
            im -= s * angle.sin();
        }
        (re * re + im * im).sqrt() / buf.len() as f32
    };

    // Note 57 = A3 (220 Hz): -48 st = 13.75 Hz, 0 st = 220 Hz, +48 st = 3520 Hz
    let buf_m4 = render(57, -48.0);
    let buf_0 = render(57, 0.0);
    let buf_p4 = render(57, 48.0);

    let peak_m4 = buf_m4.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let peak_0 = buf_0.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let peak_p4 = buf_p4.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(peak_m4 > 0.05 && peak_0 > 0.05 && peak_p4 > 0.05);

    let m4_fund = dft_mag(&buf_m4, 13.75);
    let m4_oct = dft_mag(&buf_m4, 27.5);
    let m4_base = dft_mag(&buf_m4, 220.0);
    assert!(
        m4_fund > m4_oct * 1.5 && m4_fund > m4_base * 3.0,
        "Expected -48 st fundamental at 13.75 Hz: fund={m4_fund}, 27.5Hz={m4_oct}, 220Hz={m4_base}"
    );

    let z_fund = dft_mag(&buf_0, 220.0);
    let z_sub = dft_mag(&buf_0, 110.0);
    let z_low = dft_mag(&buf_0, 13.75);
    assert!(
        z_fund > z_sub * 3.0 && z_fund > z_low * 3.0,
        "Expected 0 st fundamental at 220 Hz: fund={z_fund}, 110Hz={z_sub}, 13.75Hz={z_low}"
    );

    let p4_fund = dft_mag(&buf_p4, 3520.0);
    let p4_sub = dft_mag(&buf_p4, 1760.0);
    let p4_base = dft_mag(&buf_p4, 220.0);
    assert!(
        p4_fund > p4_sub * 3.0 && p4_fund > p4_base * 3.0,
        "Expected +48 st fundamental at 3520 Hz: fund={p4_fund}, 1760Hz={p4_sub}, 220Hz={p4_base}"
    );

    // Fractional cents (+0.50 st = +50 cents -> 220 * 2^(0.5/12) Hz)
    let buf_cents = render(57, 0.50);
    let cents_target_hz = 220.0 * 2.0_f32.powf(0.5 / 12.0);
    let cents_fund = dft_mag(&buf_cents, cents_target_hz);
    let cents_orig = dft_mag(&buf_cents, 220.0);
    assert!(
        cents_fund > cents_orig * 3.0,
        "Expected +0.50 st fundamental at {cents_target_hz} Hz: target={cents_fund}, 220Hz={cents_orig}"
    );

    // Exact pitch equivalence with +/- 48 MIDI semitones
    let equiv_m4 = render(12, 0.0);
    let ref_m4 = render(60, -48.0);
    let diff_m4: f32 = equiv_m4
        .iter()
        .zip(ref_m4.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        diff_m4 < 1e-4,
        "note 60 @ -48 st must match note 12 @ 0 st, diff={diff_m4}"
    );

    let equiv_p4 = render(96, 0.0);
    let ref_p4 = render(48, 48.0);
    let diff_p4: f32 = equiv_p4
        .iter()
        .zip(ref_p4.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        diff_p4 < 1e-4,
        "note 48 @ +48 st must match note 96 @ 0 st, diff={diff_p4}"
    );

    // Auto-sleep: level == 0.0 on all oscs yields exact silence
    let mut sleep_params = SynthParams::default();
    sleep_params.amp_attack_s = 0.001;
    sleep_params.oscs[0].level = 0.0;
    let mut sleep_eng = SynthEngine::new(sample_rate);
    sleep_eng.note_on(0, 60, 0.9, None, &sleep_params);
    for _ in 0..256 {
        let (l, r) = sleep_eng.process_sample(&sleep_params, &bank);
        assert_eq!(l, 0.0);
        assert_eq!(r, 0.0);
    }

    // Auto-sleep wakes cross-modulator chain (OSC 1 <- OSC 2 <- OSC 3) even with OSC 2 & 3 at level == 0.0
    let mut chain_base = SynthParams::default();
    chain_base.amp_attack_s = 0.001;
    chain_base.filters[0].enabled = false;
    chain_base.filters[1].enabled = false;
    chain_base.oscs[0].level = 0.8;
    chain_base.oscs[0].warp2_mode = WarpMode::Fm2;
    chain_base.oscs[0].warp2_amount = 0.7;
    chain_base.oscs[1].level = 0.0;
    chain_base.oscs[1].warp2_mode = WarpMode::Fm3;
    chain_base.oscs[1].warp2_amount = 0.8;
    chain_base.oscs[2].level = 0.0;
    chain_base.oscs[2].pitch_semitones = 7.0;

    let mut chain_alt = chain_base;
    chain_alt.oscs[2].pitch_semitones = 19.0;

    let mut e1 = SynthEngine::new(sample_rate);
    let mut e2 = SynthEngine::new(sample_rate);
    e1.note_on(0, 60, 0.9, None, &chain_base);
    e2.note_on(0, 60, 0.9, None, &chain_alt);
    let mut max_chain_diff = 0.0_f32;
    for _ in 0..1024 {
        let (l1, _) = e1.process_sample(&chain_base, &bank);
        let (l2, _) = e2.process_sample(&chain_alt, &bank);
        max_chain_diff = max_chain_diff.max((l1 - l2).abs());
    }
    assert!(
        max_chain_diff > 1e-2,
        "Silent cross-modulator OSC 3 must wake through OSC 2 when OSC 1 uses OSC 2, diff={max_chain_diff}"
    );
}

#[test]
fn mod_matrix_modseq_rate_modulation_free_and_sync() {
    use jishyn_dsp::{
        ModDestination, ModMatrixSource, ModSeqPlayMode, ModSeqRetrig, ModSeqSyncMode, ModSlot,
        modseq_division_label, modseq_rate_hz,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    assert_eq!(ModDestination::modseq_rate(0), ModDestination::ModSeq1Rate);
    assert_eq!(ModDestination::modseq_rate(3), ModDestination::ModSeq4Rate);
    assert_eq!(ModDestination::ModSeq1Rate.name(), "MS1 RATE");
    assert_eq!(
        modseq_division_label(ModSeqSyncMode::Straight, 0.35),
        "1 Bar"
    );
    assert_eq!(modseq_division_label(ModSeqSyncMode::Straight, 0.56), "1/4");
    assert_eq!(modseq_division_label(ModSeqSyncMode::Triplet, 0.5), "1/8T");
    assert_eq!(modseq_division_label(ModSeqSyncMode::Dotted, 0.5), "1/8D");

    // 1. Free mode (PolyVoice): modulating rate_norm +0.25 increases exponential Hz cleanly
    let mut free_params = SynthParams::default();
    free_params.modseqs[0].sync_mode = ModSeqSyncMode::Free;
    free_params.modseqs[0].rate_norm = 0.45;
    free_params.modseqs[0].play_mode = ModSeqPlayMode::Loop;
    free_params.modseqs[0].retrig = ModSeqRetrig::PolyVoice;
    free_params.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModWheel,
        destination: ModDestination::ModSeq1Rate,
        depth: 0.25,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    free_params.mod_matrix.rebuild_index();

    let run_phase = |params: &SynthParams, mod_wheel: f32, samples: usize| -> f32 {
        let mut eng = SynthEngine::new(sample_rate);
        eng.set_mod_wheel(mod_wheel);
        eng.note_on(0, 60, 0.9, None, params);
        for _ in 0..samples {
            let (l, r) = eng.process_sample(params, &bank);
            assert!(l.is_finite() && r.is_finite());
        }
        eng.telemetry().modseq_phase(0)
    };

    let base_hz = modseq_rate_hz(ModSeqSyncMode::Free, 0.45, 120.0);
    let mod_hz = modseq_rate_hz(ModSeqSyncMode::Free, 0.70, 120.0);
    let free_base = run_phase(&free_params, 0.0, 2400);
    let free_fast = run_phase(&free_params, 1.0, 2400);
    assert!(
        mod_hz > base_hz * 5.0 && free_fast > free_base * 4.5,
        "Expected Free rate_norm modulation speedup: base={free_base}, fast={free_fast}"
    );

    // 2. Straight sync mode (PolyVoice): modulating rate_norm steps to a faster rhythmic division
    let mut sync_poly = SynthParams::default();
    sync_poly.tempo_bpm = 120.0;
    sync_poly.modseqs[0].sync_mode = ModSeqSyncMode::Straight;
    sync_poly.modseqs[0].rate_norm = 0.15; // 2 Bars
    sync_poly.modseqs[0].play_mode = ModSeqPlayMode::Loop;
    sync_poly.modseqs[0].retrig = ModSeqRetrig::PolyVoice;
    sync_poly.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModWheel,
        destination: ModDestination::ModSeq1Rate,
        depth: 0.20, // -> 0.35 (1/4)
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    sync_poly.mod_matrix.rebuild_index();

    let sync_poly_base = run_phase(&sync_poly, 0.0, 4800);
    let sync_poly_fast = run_phase(&sync_poly, 1.0, 4800);
    assert!(
        sync_poly_fast > sync_poly_base * 3.9,
        "Expected Straight sync PolyVoice speedup: base={sync_poly_base}, fast={sync_poly_fast}"
    );

    // 3. Straight sync mode (MonoGlobal): global ModWheel drives global_modseqs[0]
    let mut sync_mono = sync_poly;
    sync_mono.modseqs[0].retrig = ModSeqRetrig::MonoGlobal;
    let sync_mono_base = run_phase(&sync_mono, 0.0, 4800);
    let sync_mono_fast = run_phase(&sync_mono, 1.0, 4800);
    assert!(
        sync_mono_fast > sync_mono_base * 3.9,
        "Expected Straight sync MonoGlobal speedup: base={sync_mono_base}, fast={sync_mono_fast}"
    );
}

#[test]
fn master_fx_rack_8_slots_stacking_and_modulation() {
    use jishyn_dsp::{
        FX_SCOPE_LEN, FxSlotParams, FxType, ModDestination, ModMatrixSource, ModSlot, NUM_FX_SLOTS,
    };

    for slot_idx in 0..NUM_FX_SLOTS {
        let init_slot = FxSlotParams::init_patch_slot(slot_idx);
        assert_eq!(init_slot.fx_type, FxType::Off);
        assert!(init_slot.enabled);
    }
    for fx_ty in [
        FxType::Distortion,
        FxType::Chorus,
        FxType::Delay,
        FxType::Reverb,
        FxType::JSatClipper,
        FxType::Filter,
    ] {
        assert_eq!(FxSlotParams::default_params_for_type(fx_ty)[3], 1.0);
    }
    assert_eq!(
        ModDestination::fx_param(3, 1),
        ModDestination::FxSlotParam {
            bus: 0,
            slot: 3,
            param: 1
        }
    );
    assert!(ModDestination::fx_param(3, 1).is_fx_slot(3));
    assert!(!ModDestination::fx_param(3, 1).is_fx_slot(2));

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    // 1. Full 8-slot chain runs cleanly & records live telemetry scopes
    let mut init_params = SynthParams::default();
    let test_types = [
        FxType::Ott,
        FxType::Distortion,
        FxType::Delay,
        FxType::JSatClipper,
        FxType::Reverb,
        FxType::Chorus,
    ];
    for (idx, &fx_type) in test_types.iter().enumerate() {
        init_params.fx_bus_a.slots[idx] = FxSlotParams {
            fx_type,
            enabled: true,
            stack: 1,
            params: FxSlotParams::default_params_for_type(fx_type),
            eq_params: FxSlotParams::default_eq_params_for_type(fx_type),
            ..FxSlotParams::default()
        };
    }

    let mut eng = SynthEngine::new(sample_rate);
    eng.prepare_fx_for_params(&init_params);
    eng.note_on(0, 57, 1.0, None, &init_params);
    let mut max_abs = 0.0_f32;
    for _ in 0..8_192 {
        let (l, r) = eng.process_sample(&init_params, &bank);
        assert!(l.is_finite() && r.is_finite());
        max_abs = max_abs.max(l.abs()).max(r.abs());
    }
    assert!(
        max_abs > 0.01 && max_abs <= 2.0,
        "Unexpected init FX output peak {max_abs}"
    );

    let mut pre_buf = [0.0_f32; FX_SCOPE_LEN];
    let mut post_buf = [0.0_f32; FX_SCOPE_LEN];
    let _ = eng
        .telemetry()
        .fx_scope(0, 3)
        .read_snapshot(&mut pre_buf, &mut post_buf);
    assert!(
        pre_buf.iter().any(|&v| v > 0.0),
        "Expected live FX scope telemetry"
    );

    // 2. Series STACK 4 vs STACK 1 changes output energy and J-SAT ceiling clipping limits post peak
    let run_peak = |stack: u8, ceil_norm: f32, mod_wheel: f32| -> f32 {
        let mut p = SynthParams::default();
        p.dc_blocker = true;
        p.fx_bus_a.slots = [FxSlotParams::default(); NUM_FX_SLOTS];
        p.fx_bus_a.slots[0] = FxSlotParams {
            fx_type: FxType::Distortion,
            enabled: true,
            stack,
            params: [0.0, 0.75, 0.5, 1.0],
            ..FxSlotParams::default()
        };
        p.fx_bus_a.slots[1] = FxSlotParams {
            fx_type: FxType::JSatClipper,
            enabled: true,
            stack: 1,
            // Drive +12 dB (0.50), Ceiling configurable, Knee 0% (hard clip), Mix 100%
            params: [0.50, ceil_norm, 0.0, 1.0],
            clipper_dc_block: false,
            ..FxSlotParams::default()
        };
        p.mod_matrix.slots[0] = ModSlot {
            source: ModMatrixSource::ModWheel,
            destination: ModDestination::fx_param(1, 1),
            depth: 0.7,
            bipolar: false,
            enabled: true,
            ..ModSlot::default()
        };
        p.mod_matrix.rebuild_index();
        let mut e = SynthEngine::new(sample_rate);
        e.prepare_fx_for_params(&p);
        e.set_mod_wheel(mod_wheel);
        e.note_on(0, 48, 1.0, None, &p);
        let mut pk = 0.0_f32;
        for i in 0..4_096 {
            let (l, r) = e.process_sample(&p, &bank);
            assert!(l.is_finite() && r.is_finite());
            if i > 256 {
                pk = pk.max(l.abs()).max(r.abs());
            }
        }
        pk
    };

    let low_ceil_peak = run_peak(1, 0.15, 0.0);
    let mod_raised_peak = run_peak(1, 0.15, 1.0);
    assert!(
        mod_raised_peak > low_ceil_peak * 1.5,
        "ModWheel -> Fx2P2 (Ceiling) must raise clipped output peak: low={low_ceil_peak}, mod={mod_raised_peak}"
    );

    let stack1_pk = run_peak(1, 1.0, 0.0);
    let stack4_pk = run_peak(4, 1.0, 0.0);
    assert!(
        (stack4_pk - stack1_pk).abs() > 1e-4,
        "Series STACK 4 should alter FX output compared to STACK 1 ({stack1_pk} vs {stack4_pk})"
    );
}

#[test]
fn filter_notch_peak_and_normalized_cutoff_modulation() {
    use jishyn_dsp::filter::{
        FilterMode, FilterParams, cutoff_hz_to_norm, cutoff_norm_to_hz, evaluate_filter_response_db,
    };

    // Normalized cutoff curve round-trip check
    for &hz in &[20.0_f32, 120.0, 1000.0, 5000.0, 20_000.0] {
        let norm = cutoff_hz_to_norm(hz);
        let back = cutoff_norm_to_hz(norm);
        assert!(
            (back - hz).abs() < hz * 1e-4 + 1e-3,
            "Cutoff norm round-trip mismatch for {hz}: norm={norm}, back={back}"
        );
    }

    // Notch cuts at cutoff, Peak boosts at cutoff
    let notch_params = FilterParams {
        enabled: true,
        mode: FilterMode::Notch,
        cutoff_hz: 1000.0,
        resonance: 0.6,
        ..FilterParams::default()
    };
    let notch_at_fc = evaluate_filter_response_db(&notch_params, 1000.0);
    let notch_low = evaluate_filter_response_db(&notch_params, 100.0);
    assert!(
        notch_at_fc < notch_low - 6.0,
        "Notch response expected deep dip at fc"
    );

    let peak_params = FilterParams {
        enabled: true,
        mode: FilterMode::Peak,
        cutoff_hz: 1000.0,
        resonance: 0.6,
        ..FilterParams::default()
    };
    let peak_at_fc = evaluate_filter_response_db(&peak_params, 1000.0);
    let peak_low = evaluate_filter_response_db(&peak_params, 100.0);
    assert!(
        peak_at_fc > peak_low + 3.0,
        "Peak response expected boost at fc"
    );

    let bank = WavetableBank::new();
    for mode in [FilterMode::Notch, FilterMode::Peak] {
        let mut p = SynthParams::default();
        p.filters[0].enabled = true;
        p.filters[0].mode = mode;
        p.filters[0].cutoff_hz = 1200.0;
        p.filters[0].resonance = 0.55;
        let mut eng = SynthEngine::new(48_000.0);
        eng.note_on(0, 60, 1.0, None, &p);
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&p, &bank);
            assert!(l.is_finite() && r.is_finite());
        }
    }
}

#[test]
fn fx_filter_all_modes_and_macro_mod_sources() {
    use jishyn_dsp::{
        FilterMode, FxFilterSlope, FxSlotParams, FxType, ModDestination, ModMatrixSource, ModSlot,
    };

    let bank = WavetableBank::new();
    // All FxType::Filter modes process cleanly with finite audible output
    for mode_idx in 0..=FilterMode::PeakNotch as usize {
        let mut p = SynthParams::default();
        p.oscs[0].wt_pos = 0.75; // rich harmonics so HP/BP/Notch/Comb modes are audible
        p.fx_bus_a.slots[0] = FxSlotParams {
            fx_type: FxType::Filter,
            enabled: true,
            stack: 1,
            params: [0.45, 0.4, 0.25, 1.0],
            filter_mode: FilterMode::from_index(mode_idx),
            filter_slope: FxFilterSlope::Db24,
            ..FxSlotParams::default()
        };
        let mut eng = SynthEngine::new(48_000.0);
        eng.note_on(0, 57, 1.0, None, &p);
        let mut peak = 0.0_f32;
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(&p, &bank);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(
            peak > 0.005,
            "FxType::Filter mode {mode_idx} produced silence"
        );
    }

    // Macro1..Macro8 modulate destinations cleanly
    assert_eq!(ModMatrixSource::MACROS.len(), 8);
    assert_eq!(ModMatrixSource::Macro1.short_label(), "M1");
    assert_eq!(ModMatrixSource::Macro8.short_label(), "M8");

    let mut mp = SynthParams::default();
    mp.filters[0].enabled = true;
    mp.filters[0].cutoff_hz = 200.0;
    mp.macros[0] = 0.0;
    mp.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::Macro1,
        destination: ModDestination::Filter1Cutoff,
        depth: 0.75,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    mp.filters[1].mix = 0.8;
    mp.mod_matrix.slots[1] = ModSlot {
        destination: ModDestination::Filter2Mix,
        depth: 0.5,
        ..mp.mod_matrix.slots[0]
    };
    mp.mod_matrix.rebuild_index();
    let run_rms_and_fc = |params: &SynthParams| -> (f32, f32) {
        let mut eng = SynthEngine::new(48_000.0);
        eng.note_on(0, 60, 1.0, None, params);
        let mut sum_sq = 0.0_f32;
        for _ in 0..2048 {
            let (l, r) = eng.process_sample(params, &bank);
            sum_sq += 0.5 * (l * l + r * r);
        }
        let live = eng.telemetry().filter_live(1);
        assert!((live[4] - (0.8 + params.macros[0] * 0.5).min(1.)).abs() < 0.001);
        assert_eq!(live[3], params.filters[1].aux);
        ((sum_sq / 2048.0).sqrt(), eng.telemetry().filter_live(0)[0])
    };

    let (rms_low, fc_low) = run_rms_and_fc(&mp);
    mp.macros[0] = 1.0;
    let (rms_high, fc_high) = run_rms_and_fc(&mp);
    assert!(
        rms_high > rms_low * 1.15 && fc_high > fc_low * 10.0,
        "Expected Macro1 -> Filter1Cutoff to brighten output and raise live cutoff telemetry: low=({rms_low}, {fc_low} Hz), high=({rms_high}, {fc_high} Hz)"
    );
}

#[test]
fn mod_matrix_aux_source_curve_and_master_safety_stages() {
    use jishyn_dsp::mod_matrix::{
        ModDestination, ModMatrixSource, ModSlot, NUM_ACTIVE_SOURCES, NUM_MOD_DESTS,
    };

    // Aux modulator + curve shaping + swap_slots
    let mut matrix = jishyn_dsp::ModMatrixState::default();
    matrix.slots[0] = ModSlot {
        source: ModMatrixSource::ModWheel,
        destination: ModDestination::Filter1Cutoff,
        depth: 1.0,
        bipolar: false,
        enabled: true,
        bypassed: false,
        aux_source: ModMatrixSource::Macro1,
        curve: 0.5,
    };
    matrix.rebuild_index();
    let mut sources = [0.0_f32; NUM_ACTIVE_SOURCES];
    sources[ModMatrixSource::ModWheel.active_index().unwrap()] = 0.5;
    let mut deltas = [0.0_f32; NUM_MOD_DESTS];
    matrix.evaluate_destinations(&sources, &mut deltas);
    assert!(
        deltas[ModDestination::Filter1Cutoff.index()].abs() < 1e-6,
        "Aux source at 0 should scale modulation to 0"
    );
    sources[ModMatrixSource::Macro1.active_index().unwrap()] = 1.0;
    matrix.evaluate_destinations(&sources, &mut deltas);
    let curved = deltas[ModDestination::Filter1Cutoff.index()];
    assert!(
        curved > 0.0 && curved < 0.5,
        "Positive curve should attenuate mid-range value below linear 0.5, got {curved}"
    );
    matrix.swap_slots(0, 1);
    assert!(matrix.slots[1].enabled && !matrix.slots[0].enabled);

    // Master limiter clamps peaks to <= -0.1 dBFS (~0.9886) and DC blocker removes DC offset
    let bank = WavetableBank::new();
    let mut params = SynthParams::default();
    params.master_gain = 16.0;
    params.dc_blocker = true;
    params.master_limiter = true;
    params.oscs[0].level = 1.0;
    let mut eng = SynthEngine::new(48_000.0);
    eng.note_on(0, 48, 1.0, None, &params);
    let mut max_abs = 0.0_f32;
    for _ in 0..4096 {
        let (l, r) = eng.process_sample(&params, &bank);
        max_abs = max_abs.max(l.abs()).max(r.abs());
    }
    assert!(
        max_abs <= 0.989,
        "Master safety limiter must keep output <= -0.1 dBFS, got {max_abs}"
    );
    let (pk_l, pk_r, rms_l, rms_r, _, _) = eng.telemetry().master_meters();
    assert!(pk_l > 0.0 && pk_r > 0.0 && rms_l > 0.0 && rms_r > 0.0);
}

#[test]
fn filter_bandreject_peakpeak_notchnotch_and_combo_slopes() {
    use jishyn_dsp::{
        FilterMode, FilterParams, FilterSlope, SynthEngine, SynthParams, WavetableBank,
        evaluate_filter_response_db,
    };

    for m in [
        FilterMode::Scream,
        FilterMode::Daft,
        FilterMode::Comb,
        FilterMode::Bandreject,
    ] {
        assert!(
            m.has_fixed_12db_slope(),
            "{m:?} should report fixed 12 dB slope"
        );
    }
    for m in [
        FilterMode::Lp,
        FilterMode::Bp,
        FilterMode::Hp,
        FilterMode::Notch,
        FilterMode::Peak,
        FilterMode::HpPeak,
        FilterMode::HpNotch,
        FilterMode::LpNotch,
        FilterMode::LpPeak,
        FilterMode::PeakPeak,
        FilterMode::NotchNotch,
    ] {
        assert!(
            !m.has_fixed_12db_slope(),
            "{m:?} should allow variable slope"
        );
    }
    assert!(FilterMode::PeakPeak.is_multi());
    assert!(FilterMode::NotchNotch.is_multi());

    // Bandreject dips at cutoff and widens rejected band as resonance increases
    let br_narrow = FilterParams {
        enabled: true,
        mode: FilterMode::Bandreject,
        cutoff_hz: 1_000.0,
        resonance: 0.1,
        aux: 1.0,
        ..FilterParams::default()
    };
    let br_wide = FilterParams {
        resonance: 0.9,
        ..br_narrow
    };
    assert!(
        evaluate_filter_response_db(&br_narrow, 1_000.0)
            < evaluate_filter_response_db(&br_narrow, 100.0) - 8.0
    );
    assert!(
        evaluate_filter_response_db(&br_wide, 600.0)
            < evaluate_filter_response_db(&br_narrow, 600.0) - 2.0
    );

    // Peak+Peak boosts both peaks; Notch+Notch attenuates both notches (cutoff & freq2)
    let pp = FilterParams {
        enabled: true,
        mode: FilterMode::PeakPeak,
        slope: FilterSlope::Db24,
        cutoff_hz: 400.0,
        resonance: 0.7,
        aux: 0.72,
        ..FilterParams::default()
    };
    let nn = FilterParams {
        mode: FilterMode::NotchNotch,
        ..pp
    };
    let freq2 = jishyn_dsp::filter::aux_to_freq2_hz(pp.aux);
    assert!(evaluate_filter_response_db(&pp, 400.0) > 4.0);
    assert!(evaluate_filter_response_db(&pp, freq2) > 4.0);
    assert!(evaluate_filter_response_db(&nn, 400.0) < -10.0);
    assert!(evaluate_filter_response_db(&nn, freq2) < -10.0);

    // Combo filter modes are affected by FilterSlope in response and audio
    for mode in [
        FilterMode::HpPeak,
        FilterMode::HpNotch,
        FilterMode::LpNotch,
        FilterMode::LpPeak,
    ] {
        let stop_hz = match mode {
            FilterMode::HpPeak | FilterMode::HpNotch => 350.0,
            _ => 2_800.0,
        };
        let db12 = evaluate_filter_response_db(
            &FilterParams {
                enabled: true,
                mode,
                slope: FilterSlope::Db12,
                cutoff_hz: 1_000.0,
                resonance: 0.4,
                aux: 0.65,
                ..FilterParams::default()
            },
            stop_hz,
        );
        let db48 = evaluate_filter_response_db(
            &FilterParams {
                enabled: true,
                mode,
                slope: FilterSlope::Db48,
                cutoff_hz: 1_000.0,
                resonance: 0.4,
                aux: 0.65,
                ..FilterParams::default()
            },
            stop_hz,
        );
        assert!(
            db48 < db12 - 12.0,
            "Expected combo {mode:?} 48dB to attenuate stopband more than 12dB: db12={db12}, db48={db48}"
        );
    }

    let bank = WavetableBank::new();
    for mode in [
        FilterMode::Bandreject,
        FilterMode::PeakPeak,
        FilterMode::NotchNotch,
    ] {
        for slope in [
            FilterSlope::Db6,
            FilterSlope::Db12,
            FilterSlope::Db24,
            FilterSlope::Db36,
            FilterSlope::Db48,
        ] {
            let mut p = SynthParams::default();
            p.oscs[0].wt_pos = 0.75;
            p.filters[0] = FilterParams {
                enabled: true,
                mode,
                slope,
                cutoff_hz: 900.0,
                resonance: 0.65,
                drive: 0.4,
                keytrack: 0.0,
                aux: 0.65,
                mix: 1.,
            };
            let mut eng = SynthEngine::new(48_000.0);
            eng.note_on(0, 57, 0.9, None, &p);
            let mut peak = 0.0_f32;
            for _ in 0..2048 {
                let (l, r) = eng.process_sample(&p, &bank);
                assert!(l.is_finite() && r.is_finite() && l.abs() < 8.0 && r.abs() < 8.0);
                peak = peak.max(l.abs()).max(r.abs());
            }
            assert!(peak > 0.005, "Filter {mode:?} {slope:?} produced silence");
        }
    }
}

#[test]
fn fx_phaser_processes_stereo_and_idle_recovery() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModUiTelemetry, NUM_MOD_DESTS,
    };

    let mut rack = FxRackState::new(48_000.0);
    let mut rack_params = FxRackParams::default();
    rack_params.buses[0].slots[0] = FxSlotParams {
        fx_type: FxType::Phaser,
        enabled: true,
        stack: 1,
        params: [0.65, 0.85, 0.65, 1.0],
        eq_params: FxSlotParams::default_eq_params_for_type(FxType::Phaser),
        ..FxSlotParams::default()
    };
    rack.prepare_for_params(&rack_params);
    let deltas = [0.0_f32; NUM_MOD_DESTS];
    let tel = ModUiTelemetry::new();

    let mut stereo_diff = 0.0_f32;
    let mut out_peak = 0.0_f32;
    for i in 0..4096 {
        let phase = ((i as f32) * 180.0 / 48_000.0).fract();
        let x = (phase * 2.0 - 1.0) * 0.4;
        let (l, r) = rack.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &rack_params,
            &deltas,
            120.0,
            Some(&tel),
        );
        assert!(l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0);
        out_peak = out_peak.max(l.abs()).max(r.abs());
        stereo_diff = stereo_diff.max((l - r).abs());
    }
    assert!(out_peak > 0.05, "Phaser output too quiet: {out_peak}");
    assert!(
        stereo_diff > 0.01,
        "Quadrature phaser should create stereo movement: {stereo_diff}"
    );

    let mut tail_peak = 0.0_f32;
    for _ in 0..8192 {
        let (l, r) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &rack_params,
            &deltas,
            120.0,
            None,
        );
        assert!(l.is_finite() && r.is_finite());
        tail_peak = tail_peak.max(l.abs()).max(r.abs());
    }
    // Check final tail block settles cleanly to zero
    let mut end_peak = 0.0_f32;
    for _ in 0..512 {
        let (l, r) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &rack_params,
            &deltas,
            120.0,
            None,
        );
        end_peak = end_peak.max(l.abs()).max(r.abs());
    }
    assert!(
        end_peak < 1e-6 && tail_peak < 2.0,
        "Phaser idle decay failed: end_peak={end_peak}"
    );
}

#[test]
fn fx_phaser_manual_freq_at_zero_rate_and_pole_counts_and_bipolar_feedback() {
    use jishyn_dsp::fx::modulation::PhaserStereo;
    use jishyn_dsp::{
        PHASER_POLE_COUNTS, phaser_feedback, phaser_freq_hz, phaser_phase_deg, phaser_pole_count,
        phaser_rate_hz,
    };

    assert_eq!(phaser_rate_hz(0.0), 0.0);
    assert!((phaser_rate_hz(1.0) - 10.0).abs() < 1e-5);
    assert!((phaser_freq_hz(0.0) - 20.0).abs() < 1e-4);
    assert!((phaser_freq_hz(1.0) - 10_000.0).abs() < 1.0);
    assert!((phaser_feedback(0.5) - 0.0).abs() < 1e-6);
    assert!((phaser_feedback(0.0) + 0.95).abs() < 1e-5);
    assert!((phaser_feedback(1.0) - 0.95).abs() < 1e-5);
    assert!((phaser_phase_deg(0.5) - 90.0).abs() < 1e-5);
    assert_eq!(PHASER_POLE_COUNTS, [2, 4, 6, 8, 12, 16]);
    assert_eq!(phaser_pole_count(0), 2);
    assert_eq!(phaser_pole_count(5), 16);

    // Manual FREQ sweep at RATE = 0.0 Hz: L channel LFO is stationary (zero drift),
    // and changing FREQ produces distinct output.
    let run_static = |freq_norm: f32, poles_idx: usize, fb_norm: f32| -> (f32, f32) {
        let mut ph = PhaserStereo::new(48_000.0);
        let mut last = (0.0_f32, 0.0_f32);
        for i in 0..512 {
            let x = ((i as f32 * 440.0 / 48_000.0).fract() * 2.0 - 1.0) * 0.4;
            let (l, r, _) = ph.process(
                x,
                x,
                [0.0, 0.65, freq_norm, 1.0],
                [fb_norm, 0.50, 0.0, 1.0],
                poles_idx,
                false,
            );
            assert!(l.is_finite() && r.is_finite());
            last = (l, r);
        }
        last
    };

    let (l_low, _) = run_static(0.15, 2, 0.75);
    let (l_high, _) = run_static(0.85, 2, 0.75);
    assert!(
        (l_low - l_high).abs() > 0.01,
        "Manual FREQ at 0 Hz rate should alter phaser response: l_low={l_low}, l_high={l_high}"
    );

    // Pole counts 2..16 all produce valid distinct output.
    let (l_2, _) = run_static(0.50, 0, 0.75);
    let (l_16, _) = run_static(0.50, 5, 0.75);
    assert!(
        (l_2 - l_16).abs() > 0.005,
        "2-pole vs 16-pole phaser should differ: l_2={l_2}, l_16={l_16}"
    );

    // Negative vs positive bipolar feedback should produce distinct output.
    let (l_neg, _) = run_static(0.50, 2, 0.10);
    let (l_pos, _) = run_static(0.50, 2, 0.90);
    assert!(
        (l_neg - l_pos).abs() > 0.01,
        "Negative vs positive feedback should differ: l_neg={l_neg}, l_pos={l_pos}"
    );

    // High-feedback (16-pole, +95%) tail must not hard-cut at 4096 silent samples.
    let mut ph_tail = PhaserStereo::new(48_000.0);
    for i in 0..512 {
        let x = ((i as f32 * 440.0 / 48_000.0).fract() * 2.0 - 1.0) * 0.4;
        ph_tail.process(
            x,
            x,
            [0.25, 0.65, 0.50, 1.0],
            [1.0, 0.50, 0.0, 1.0],
            5,
            false,
        );
    }
    let mut tail_at_4100 = 0.0_f32;
    for s in 0..4200 {
        let (l, r, _) = ph_tail.process(
            0.0,
            0.0,
            [0.25, 0.65, 0.50, 1.0],
            [1.0, 0.50, 0.0, 1.0],
            5,
            false,
        );
        if s >= 4096 {
            tail_at_4100 = tail_at_4100.max(l.abs()).max(r.abs());
        }
    }
    assert!(
        tail_at_4100 > 1e-6,
        "16-pole +95% feedback tail was hard-cut too early: {tail_at_4100}"
    );
}

#[test]
fn parallel_fx_buses_and_sub_bus_routing_and_modulation() {
    use jishyn_dsp::{
        DirectDest, FilterBusDest, FilterRouting, FxBusTopology, FxSlotParams, FxType,
        ModDestination, ModMatrixSource, ModSlot, SynthEngine, SynthParams, WavetableBank,
    };

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    // 1. DirectDest::Sub bypasses Filter 1 (even at 30 Hz cutoff) and Bus A/B muted levels,
    //    Sub LP Cutoff rolls off high harmonics, and Sub Clip Drive saturates cleanly.
    let run_sub = |lp_cutoff_hz: f32, drive_db: f32, sub_enabled: bool| -> f32 {
        let mut p = SynthParams::default();
        p.amp_attack_s = 0.001;
        p.oscs[0].level = 0.8;
        p.oscs[0].wt_pos = 0.8; // bright wave
        p.routing.osc_direct[0] = DirectDest::Sub;
        p.filters[0].cutoff_hz = 30.0; // would crush highs if not direct
        p.fx_bus_a.level = 0.0;
        p.fx_bus_b.level = 0.0;
        p.sub_bus.enabled = sub_enabled;
        p.sub_bus.lp_cutoff_hz = lp_cutoff_hz;
        p.sub_bus.clip_drive_db = drive_db;
        p.sub_bus.level = 1.0;

        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, 72, 1.0, None, &p); // C5 (523 Hz)
        let mut sq = 0.0_f32;
        for _ in 0..4096 {
            let (l, r) = eng.process_sample(&p, &bank);
            assert!(l.is_finite() && r.is_finite());
            sq += 0.5 * (l * l + r * r);
        }
        (sq / 4096.0).sqrt()
    };

    let rms_sub_open = run_sub(2_000.0, 0.0, true);
    let rms_sub_driven = run_sub(2_000.0, 24.0, true);
    let rms_sub_low = run_sub(80.0, 0.0, true);
    let rms_sub_off = run_sub(80.0, 24.0, false);
    assert!(
        rms_sub_open > 0.01,
        "Sub bus should carry bright C5 direct signal: open={rms_sub_open}, low={rms_sub_low}, off={rms_sub_off}"
    );
    assert!(
        rms_sub_driven > rms_sub_open * 2.0 && rms_sub_driven < 1.0,
        "Sub Clipper +24 dB drive must saturate & boost RMS cleanly: dry={rms_sub_open}, driven={rms_sub_driven}"
    );
    assert!(
        rms_sub_low < rms_sub_open * 0.25,
        "Sub LP 80 Hz must attenuate C5: {rms_sub_low} vs {rms_sub_open}"
    );
    assert!(
        rms_sub_off > rms_sub_low * 3.0 && rms_sub_off < rms_sub_driven * 0.7,
        "Disabled Sub bus must bypass LP & clipper and pass clean Direct Out through: off={rms_sub_off}, low={rms_sub_low}, driven={rms_sub_driven}"
    );

    // 2. Parallel Filter routing: Filter 1 -> Bus A (panned Left), Filter 2 -> Bus B (panned Right)
    let mut mp = SynthParams::default();
    mp.fx_bus_topology = FxBusTopology::Parallel;
    mp.amp_attack_s = 0.001;
    mp.oscs[0].enabled = true;
    mp.oscs[0].level = 0.8;
    mp.oscs[1].enabled = true;
    mp.oscs[1].level = 0.8;
    mp.routing.filter_routing = FilterRouting::Parallel;
    mp.routing.osc_filter_balance[0] = -1.0; // Osc 1 -> Filter 1 only
    mp.routing.osc_filter_balance[1] = 1.0; // Osc 2 -> Filter 2 only
    mp.routing.filter_out_bus = [FilterBusDest::BusA, FilterBusDest::BusB];
    mp.filters[1].enabled = true;
    mp.filters[1].cutoff_hz = 20_000.0;
    mp.fx_bus_a.pan = -1.0; // hard left
    mp.fx_bus_b.pan = 1.0; // hard right
    mp.fx_bus_b.slots[0] = FxSlotParams {
        fx_type: FxType::Distortion,
        enabled: true,
        stack: 1,
        params: [0.0, 0.5, 0.5, 1.0],
        ..FxSlotParams::default()
    };

    let mut eng = SynthEngine::new(sample_rate);
    eng.note_on(0, 57, 1.0, None, &mp);
    let (mut l_sq, mut r_sq) = (0.0_f32, 0.0_f32);
    for _ in 0..2048 {
        let (l, r) = eng.process_sample(&mp, &bank);
        l_sq += l * l;
        r_sq += r * r;
    }
    assert!(
        l_sq > 0.01 && r_sq > 0.01,
        "Expected both Bus A (L) and Bus B (R) active: l={l_sq}, r={r_sq}"
    );

    // Now mute Bus A via Macro1 -> BusALevel (-1.0 depth), leaving only Right channel (Bus B)
    mp.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::Macro1,
        destination: ModDestination::BusALevel,
        depth: -1.0,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    mp.mod_matrix.rebuild_index();
    mp.macros[0] = 1.0;
    let mut eng_muted = SynthEngine::new(sample_rate);
    eng_muted.note_on(0, 57, 1.0, None, &mp);
    let (mut ml_sq, mut mr_sq) = (0.0_f32, 0.0_f32);
    for _ in 0..2048 {
        let (l, r) = eng_muted.process_sample(&mp, &bank);
        ml_sq += l * l;
        mr_sq += r * r;
    }
    assert!(
        ml_sq < 1e-6 && mr_sq > 0.01,
        "Expected Bus A muted on L while Bus B remains on R: l={ml_sq}, r={mr_sq}"
    );

    // 3. Serial Bus Topology (A -> B): Bus A output feeds Bus B, and FilterBusDest::Both avoids double-feeding Bus B.
    let run_serial = |f1_dest: FilterBusDest, bus_b_level: f32| -> (f32, f32) {
        let mut sp = SynthParams::default();
        sp.amp_attack_s = 0.001;
        sp.oscs[0].enabled = true;
        sp.oscs[0].level = 0.8;
        sp.routing.osc_filter_balance[0] = -1.0;
        sp.routing.filter_out_bus[0] = f1_dest;
        sp.fx_bus_topology = FxBusTopology::Serial;
        sp.fx_bus_a.level = 1.0;
        sp.fx_bus_b.level = bus_b_level;
        sp.fx_bus_b.pan = 1.0; // hard right: only Bus B output reaches master

        let mut eng_s = SynthEngine::new(sample_rate);
        eng_s.note_on(0, 57, 1.0, None, &sp);
        let (mut sl_sq, mut sr_sq) = (0.0_f32, 0.0_f32);
        for _ in 0..2048 {
            let (l, r) = eng_s.process_sample(&sp, &bank);
            sl_sq += l * l;
            sr_sq += r * r;
        }
        (sl_sq, sr_sq)
    };

    let (ser_a_l, ser_a_r) = run_serial(FilterBusDest::BusA, 1.0);
    let (ser_both_l, ser_both_r) = run_serial(FilterBusDest::Both, 1.0);
    let (ser_muted_l, ser_muted_r) = run_serial(FilterBusDest::BusA, 0.0);
    assert!(
        ser_a_l < 1e-6 && ser_a_r > 0.01,
        "Serial A -> B must feed Bus A into Bus B (panned hard right): l={ser_a_l}, r={ser_a_r}"
    );
    assert!(
        ser_muted_l < 1e-6 && ser_muted_r < 1e-6,
        "Serial A -> B must mute master output when Bus B level is 0: l={ser_muted_l}, r={ser_muted_r}"
    );
    assert!(
        (ser_both_r - ser_a_r).abs() < 1e-5 && ser_both_l < 1e-6,
        "Serial FilterBusDest::Both must route via Bus A -> Bus B once without double-feeding: both_r={ser_both_r}, bus_a_r={ser_a_r}"
    );
}

#[test]
fn fx_diopser_stages_stacking_dispersion_and_idle() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModUiTelemetry, NUM_MOD_DESTS,
        diopser_freq_hz, evaluate_diopser_ripple,
    };

    let deltas = [0.0_f32; NUM_MOD_DESTS];
    let tel = ModUiTelemetry::new();

    // Verify ripple curve peaks around center frequency for all stage counts
    let p_diop = [0.5, 0.85, 0.0, 1.0];
    let center_hz = diopser_freq_hz(p_diop[0]);
    for stages_idx in 0..5 {
        let peak_val = evaluate_diopser_ripple(p_diop, stages_idx, 1, center_hz);
        let far_val = evaluate_diopser_ripple(p_diop, stages_idx, 1, 20_000.0);
        assert!(
            peak_val > far_val * 2.0,
            "Diopser ripple should peak near center {center_hz} Hz (stages_idx={stages_idx}: peak={peak_val}, far={far_val})"
        );

        let mut rack = FxRackState::new(48_000.0);
        let mut rp = FxRackParams::default();
        rp.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Diopser,
            enabled: true,
            stack: 2,
            params: [0.45, 0.75, 0.35, 1.0],
            diopser_stages: stages_idx as u8,
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&rp);

        // Transient impulse dispersion + clean decay to silence
        let mut max_abs = 0.0_f32;
        for i in 0..4096 {
            let imp = if i == 0 { 0.8 } else { 0.0 };
            let (l, r) = rack.process_buses_sample(
                (imp, imp),
                (0.0, 0.0),
                (0.0, 0.0),
                &rp,
                &deltas,
                120.0,
                Some(&tel),
            );
            assert!(l.is_finite() && r.is_finite());
            max_abs = max_abs.max(l.abs()).max(r.abs());
        }
        assert!(
            max_abs > 0.1 && max_abs <= 1.5,
            "Unexpected Diopser impulse peak {max_abs}"
        );

        for _ in 0..140_000 {
            let _ = rack.process_buses_sample(
                (0.0, 0.0),
                (0.0, 0.0),
                (0.0, 0.0),
                &rp,
                &deltas,
                120.0,
                None,
            );
        }
        let (end_l, end_r) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &rp,
            &deltas,
            120.0,
            None,
        );
        assert!(
            end_l.abs() < 1e-6 && end_r.abs() < 1e-6,
            "Diopser did not settle idle cleanly"
        );
    }
}

#[test]
fn fx_reverb_delay_chorus_eq_subtabs_and_bus_b_modulation() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModDestination, ModUiTelemetry,
        NUM_MOD_DESTS,
    };

    let deltas = [0.0_f32; NUM_MOD_DESTS];

    // Delay Ping-Pong: feed Left channel only -> Right channel receives bounced taps
    let mut rack = FxRackState::new(48_000.0);
    let mut rp = FxRackParams::default();
    rp.buses[1].slots[0] = FxSlotParams {
        fx_type: FxType::Delay,
        enabled: true,
        stack: 1,
        params: [0.0, 0.65, 0.1, 1.0], // 1/16 note (~125 ms at 120 BPM = 6000 samples)
        eq_params: [0.0, 1.0, 1.0, 0.5], // Ping-Pong = 100%, Width = 100%
        ..FxSlotParams::default()
    };
    rack.prepare_for_params(&rp);

    let mut right_energy = 0.0_f32;
    for i in 0..24_000 {
        let in_l = if i < 64 { 0.5 } else { 0.0 };
        let (_l, r) = rack.process_buses_sample(
            (0.0, 0.0),
            (in_l, 0.0),
            (0.0, 0.0),
            &rp,
            &deltas,
            120.0,
            None,
        );
        if i > 10_000 {
            right_energy += r * r;
        }
    }
    assert!(
        right_energy > 0.05,
        "Ping-Pong Delay fed on L should bounce to R: {right_energy}"
    );

    // Reverb Pre-Delay: 0 ms vs 250 ms delays wet onset, and Bus B Eq P5..P8 modulation works cleanly
    let tel = ModUiTelemetry::new();
    let measure_reverb_early_wet = |predelay_norm: f32, mod_eq_cutoff: f32| -> f32 {
        let mut r = FxRackState::new(48_000.0);
        let mut p = FxRackParams::default();
        p.buses[1].slots[2] = FxSlotParams {
            fx_type: FxType::Reverb,
            enabled: true,
            stack: 1,
            params: [0.6, 0.7, 0.2, 1.0],
            eq_params: [0.0, 1.0, predelay_norm, 0.5],
            ..FxSlotParams::default()
        };
        r.prepare_for_params(&p);
        let mut d = [0.0_f32; NUM_MOD_DESTS];
        // Modulate Bus B Slot 2 Eq Param 0 (LOW CUT = P5)
        d[ModDestination::fx_bus_slot_param(1, 2, 4).index()] = mod_eq_cutoff;

        let mut energy = 0.0_f32;
        // First 4800 samples (100 ms) at 48 kHz
        for i in 0..4800 {
            let x = if i < 32 { 0.7 } else { 0.0 };
            let (ol, or) =
                r.process_buses_sample((0.0, 0.0), (x, x), (0.0, 0.0), &p, &d, 120.0, Some(&tel));
            if i > 200 {
                energy += ol * ol + or * or;
            }
        }
        energy
    };

    let immediate = measure_reverb_early_wet(0.0, 0.0);
    let predelayed = measure_reverb_early_wet(1.0, 0.0); // 250 ms pre-delay > 100 ms window
    let high_passed = measure_reverb_early_wet(0.0, 1.0); // 2 kHz low-cut attenuates wet tail
    assert!(
        immediate > 1e-4,
        "Immediate reverb should produce tail in first 100ms"
    );
    assert!(
        predelayed < 1e-6,
        "250ms pre-delay should hold reverb wet before 100ms: {predelayed}"
    );
    assert!(
        high_passed < immediate,
        "Bus B Reverb Low Cut EQ modulation should reduce energy: {high_passed} vs {immediate}"
    );

    // Chorus with EQ Low Cut + Feedback runs finite & cleanly
    let mut rc = FxRackState::new(48_000.0);
    let mut cp = FxRackParams::default();
    cp.buses[0].slots[1] = FxSlotParams {
        fx_type: FxType::Chorus,
        enabled: true,
        stack: 1,
        params: [0.4, 0.6, 0.8, 1.0],
        eq_params: [0.4, 0.6, 0.8, 0.5],
        ..FxSlotParams::default()
    };
    rc.prepare_for_params(&cp);
    let mut chorus_pk = 0.0_f32;
    for i in 0..2048 {
        let s = (i as f32 * 0.04).sin() * 0.4;
        let (l, r) =
            rc.process_buses_sample((s, s), (0.0, 0.0), (0.0, 0.0), &cp, &deltas, 120.0, None);
        assert!(l.is_finite() && r.is_finite());
        chorus_pk = chorus_pk.max(l.abs()).max(r.abs());
    }
    assert!(chorus_pk > 0.05 && chorus_pk < 3.0);
}

#[test]
fn mpe_per_voice_pitch_bend_pressure_slide_and_master_broadcast() {
    use jishyn_dsp::{
        ModDestination, ModMatrixSource, ModSlot, SynthEngine, SynthParams, WavetableBank,
    };

    let bank = WavetableBank::new();
    let sr = 48_000.0;
    let mut p = SynthParams::default();
    p.mpe_enabled = true;
    p.mpe_pitch_bend_range = 48.0;
    p.pitch_bend_range = 2.0;
    p.amp_attack_s = 0.001;
    p.oscs[0].enabled = true;
    p.oscs[0].level = 0.8;
    p.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::Slide,
        destination: ModDestination::Osc1Warp,
        depth: 1.0,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    p.mod_matrix.slots[1] = ModSlot {
        source: ModMatrixSource::Aftertouch,
        destination: ModDestination::Osc1Level,
        depth: -0.5,
        bipolar: false,
        enabled: true,
        ..ModSlot::default()
    };
    p.mod_matrix.rebuild_index();

    let mut eng = SynthEngine::new(sr);
    // Note on Member Ch 2 (channel=1) and Member Ch 3 (channel=2)
    eng.note_on(1, 60, 1.0, Some(101), &p);
    eng.note_on(2, 60, 1.0, Some(102), &p);

    // Bend ONLY Ch 2 (+24 st) and set Ch 2 Slide=1.0, Ch 3 Aftertouch=1.0
    eng.set_pitch_bend_ch(1, 0.75, &p); // (0.75 * 2 - 1) = +0.5 * 48 = +24 st
    eng.set_slide_ch(1, 1.0, &p);
    eng.set_aftertouch_ch(2, 1.0, &p);

    for _ in 0..1024 {
        let _ = eng.process_sample(&p, &bank);
    }

    let v1 = eng
        .voices
        .iter()
        .find(|v| v.active && v.channel == 1)
        .expect("member ch 1 active");
    let v2 = eng
        .voices
        .iter()
        .find(|v| v.active && v.channel == 2)
        .expect("member ch 2 active");

    assert!(
        (v1.pitch_bend_smoothed - 0.5).abs() < 1e-3,
        "Member ch 1 pitch bend should smooth to +0.5: {}",
        v1.pitch_bend_smoothed
    );
    assert!(
        v2.pitch_bend_smoothed.abs() < 1e-4,
        "Member ch 2 pitch bend must stay isolated at 0: {}",
        v2.pitch_bend_smoothed
    );
    assert!(
        v1.slide_smoothed > 0.99 && v2.slide_smoothed < 1e-4,
        "Slide (CC74) must isolate per member channel: v1={}, v2={}",
        v1.slide_smoothed,
        v2.slide_smoothed
    );
    assert!(
        v2.aftertouch_smoothed > 0.99 && v1.aftertouch_smoothed < 1e-4,
        "Pressure (AT) must isolate per member channel: v1={}, v2={}",
        v1.aftertouch_smoothed,
        v2.aftertouch_smoothed
    );
    assert!(
        v1.mod_offsets[ModDestination::Osc1Warp.index()] > 0.95
            && v2.mod_offsets[ModDestination::Osc1Warp.index()].abs() < 1e-3,
        "Slide mod matrix routing must only affect voice on ch 1"
    );
    assert!(
        v2.mod_offsets[ModDestination::Osc1Level.index()] < -0.45
            && v1.mod_offsets[ModDestination::Osc1Level.index()].abs() < 1e-3,
        "Aftertouch mod matrix routing must only affect voice on ch 2"
    );

    // Master channel (channel=0) pitch bend broadcasts globally + PolyTuning targets voice_id
    eng.set_pitch_bend_ch(0, 1.0, &p);
    eng.set_poly_tuning(2, 60, Some(102), 7.0);
    for _ in 0..1024 {
        let (l, r) = eng.process_sample(&p, &bank);
        assert!(l.is_finite() && r.is_finite());
    }
    let v2_after = eng
        .voices
        .iter()
        .find(|v| v.active && v.channel == 2)
        .unwrap();
    assert!((v2_after.poly_tuning_smoothed - 7.0).abs() < 1e-2);
}

#[test]
fn fx_tube_resonator_tune_filter_dirty_lfo_and_idle() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, NUM_MOD_DESTS,
        evaluate_tube_res_scope_response, format_tube_res_tune, tube_res_tune_hz,
    };

    let mod_offsets = [0.0_f32; NUM_MOD_DESTS];

    let defs = FxSlotParams::default_params_for_type(FxType::TubeResonator);
    let eq_defs = FxSlotParams::default_eq_params_for_type(FxType::TubeResonator);
    assert_eq!(format_tube_res_tune(defs[0]), "C1");
    assert!((tube_res_tune_hz(defs[0]) - 32.703197).abs() < 0.01);
    assert!(format_tube_res_tune(defs[0] + 0.25 / 72.0).contains("+25c"));
    assert_eq!(format_tube_res_tune(1.0), "C6");
    assert!((eq_defs[0] - 0.5).abs() < 1e-6);
    assert!(
        (eq_defs[3] - 1.0).abs() < 1e-6,
        "Tube Res. damping must default to 100%"
    );

    let mut base_params = FxRackParams::default();
    base_params.buses[0].slots[0] = FxSlotParams {
        enabled: true,
        fx_type: FxType::TubeResonator,
        stack: 1,
        params: defs,
        eq_params: eq_defs,
        tube_res_filter_enabled: true,
        ..FxSlotParams::default()
    };

    let run_burst = |params: &FxRackParams| -> Vec<f32> {
        let mut rack = FxRackState::new(48_000.0);
        rack.prepare_for_params(params);
        let mut out = Vec::with_capacity(4096);
        for n in 0..4096 {
            let x = if n < 64 {
                ((n as f32 * 0.37).sin()) * 0.5
            } else {
                0.0
            };
            let (l, r) = rack.process_buses_sample(
                (x, -x * 0.8),
                (0.0, 0.0),
                (0.0, 0.0),
                params,
                &mod_offsets,
                120.0,
                None,
            );
            assert!(l.is_finite() && r.is_finite());
            out.push(l);
        }
        out
    };

    let out_flt_on = run_burst(&base_params);
    let mut flt_off_params = base_params.clone();
    flt_off_params.buses[0].slots[0].tube_res_filter_enabled = false;
    let out_flt_off = run_burst(&flt_off_params);

    let energy_on: f32 = out_flt_on[64..].iter().map(|s| s * s).sum();
    let energy_off: f32 = out_flt_off[64..].iter().map(|s| s * s).sum();
    assert!(energy_on > 1e-4 && energy_off > 1e-4);
    let flt_diff: f32 = out_flt_on
        .iter()
        .zip(out_flt_off.iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        flt_diff > 1.0,
        "Filter On vs Off must noticeably shape tail"
    );

    // Verify Dirty (tube_res_dirty_lfo = true) vs Clean (tube_res_dirty_lfo = false) LFO behavior
    let mut dirty_p = base_params.clone();
    dirty_p.buses[0].slots[0].tube_res_dirty_lfo = true;
    dirty_p.buses[0].slots[0].eq_params[0] = 1.0; // LFO AMT 100%
    dirty_p.buses[0].slots[0].eq_params[1] = 0.85; // fast LFO
    dirty_p.buses[0].slots[0].eq_params[2] = 0.6; // longer feedback decay

    let mut clean_p = dirty_p.clone();
    clean_p.buses[0].slots[0].tube_res_dirty_lfo = false;

    let out_dirty = run_burst(&dirty_p);
    let out_clean = run_burst(&clean_p);
    let lfo_mode_diff: f32 = out_dirty[128..]
        .iter()
        .zip(out_clean[128..].iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        lfo_mode_diff > 0.01,
        "Dirty vs Clean LFO must produce distinct Pitch LFO modulation (diff={lfo_mode_diff})"
    );

    // Scope response evaluator should return bounded finite values
    for i in 0..=32 {
        let freq_hz = 20.0 * (1000.0_f32).powf(i as f32 / 32.0);
        let (mag, bp_env) = evaluate_tube_res_scope_response(defs, eq_defs, true, 0.0, freq_hz);
        assert!(mag.is_finite() && (0.0..=1.0).contains(&mag));
        assert!(bp_env.is_finite() && (0.0..=1.0).contains(&bp_env));
    }

    // Long silence should decay cleanly to idle without NaNs
    let mut rack = FxRackState::new(48_000.0);
    rack.prepare_for_params(&base_params);
    let (l0, r0) = rack.process_buses_sample(
        (0.4, 0.4),
        (0.0, 0.0),
        (0.0, 0.0),
        &base_params,
        &mod_offsets,
        120.0,
        None,
    );
    assert!(l0.is_finite() && r0.is_finite());
    for _ in 0..96_000 {
        let (l, r) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &base_params,
            &mod_offsets,
            120.0,
            None,
        );
        assert!(l.is_finite() && r.is_finite());
    }
    let (l_end, r_end) = rack.process_buses_sample(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        &base_params,
        &mod_offsets,
        120.0,
        None,
    );
    assert!(l_end.abs() < 1e-5 && r_end.abs() < 1e-5);
}

#[test]
fn osc_pitch_ratio_hz_offset_and_modulation() {
    use jishyn_dsp::{ModDestination, ModMatrixSource, ModSlot, OscPitchMode};

    let bank = WavetableBank::new();
    let sample_rate = 48_000.0;

    let count_zero_crossings = |params: &SynthParams, note: u8| -> usize {
        let mut eng = SynthEngine::new(sample_rate);
        eng.note_on(0, note, 0.9, None, params);
        let mut prev = 0.0_f32;
        let mut zc = 0usize;
        for i in 0..4800 {
            let (l, r) = eng.process_sample(params, &bank);
            assert!(l.is_finite() && r.is_finite());
            if i > 200 && prev <= 0.0 && l > 0.0 {
                zc += 1;
            }
            prev = l;
        }
        zc
    };

    let mut base_p = SynthParams::default();
    base_p.amp_attack_s = 0.001;
    base_p.filters[0].enabled = false;
    base_p.oscs[0].pitch_mode = OscPitchMode::Ratio;
    base_p.oscs[0].ratio = 1.0;
    base_p.oscs[0].hz_offset = 0.0;

    let mut ratio2_p = base_p;
    ratio2_p.oscs[0].ratio = 2.0;

    let zc1 = count_zero_crossings(&base_p, 69); // A4 = 440 Hz
    let zc2 = count_zero_crossings(&ratio2_p, 69); // 880 Hz (2x ratio)
    let ratio = zc2 as f32 / (zc1.max(1) as f32);
    assert!(
        (ratio - 2.0).abs() < 0.08,
        "Ratio 2.0 must double oscillator frequency: zc1={zc1}, zc2={zc2}, ratio={ratio}"
    );

    // Ratio = 0.0 with +200 Hz linear offset and keytrack=false produces constant 200 Hz regardless of MIDI note
    let mut fixed_hz_p = base_p;
    fixed_hz_p.oscs[0].keytrack = false;
    fixed_hz_p.oscs[0].ratio = 0.0;
    fixed_hz_p.oscs[0].hz_offset = 200.0;
    let zc_fixed_c3 = count_zero_crossings(&fixed_hz_p, 60);
    let zc_fixed_c5 = count_zero_crossings(&fixed_hz_p, 84);
    assert_eq!(zc_fixed_c3, zc_fixed_c5);
    let est_hz = zc_fixed_c3 as f32 * (sample_rate / 4600.0);
    assert!(
        (est_hz - 200.0).abs() < 15.0,
        "Expected ~200 Hz fixed beating freq, got {est_hz}"
    );

    // Modulation matrix: Macro1 -> Osc1Ratio raises frequency cleanly
    let mut mod_ratio_p = base_p;
    mod_ratio_p.macros[0] = 1.0;
    mod_ratio_p.mod_matrix.slots[0] = ModSlot {
        source: ModMatrixSource::Macro1,
        destination: ModDestination::Osc1Ratio,
        depth: 0.0625, // +0.0625 * 32 = +2.0 => total ratio 3.0x (1320 Hz on A4)
        bipolar: false,
        enabled: true,
        bypassed: false,
        aux_source: ModMatrixSource::None,
        curve: 0.0,
    };
    mod_ratio_p.mod_matrix.rebuild_index();
    let zc_mod = count_zero_crossings(&mod_ratio_p, 69);
    let ratio_mod = zc_mod as f32 / (zc1.max(1) as f32);
    assert!(
        (ratio_mod - 3.0).abs() < 0.15,
        "Osc1Ratio modulation (+2.0 -> 3.0x) failed: zc1={zc1}, zc_mod={zc_mod}"
    );
}

#[test]
fn fx_utility_width_pan_gain_phase_invert_and_modulation() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModDestination, NUM_MOD_DESTS,
        UTILITY_WIDTH_DEFAULT_NORM, format_utility_pan, utility_gain_db_from_norm,
        utility_width_from_norm,
    };

    // 1. Curve math verification: Width (100% @ 0.40, 200% @ 0.68, 500% @ 1.00) & Gain (±20 dB ~65% span)
    assert!((utility_width_from_norm(0.0)).abs() < 1e-6);
    assert!((utility_width_from_norm(UTILITY_WIDTH_DEFAULT_NORM) - 1.0).abs() < 1e-4);
    assert!((utility_width_from_norm(0.68) - 2.0).abs() < 1e-4);
    assert!((utility_width_from_norm(1.0) - 5.0).abs() < 1e-4);

    assert!((utility_gain_db_from_norm(0.5)).abs() < 1e-6);
    assert!((utility_gain_db_from_norm(0.0) + 60.0).abs() < 1e-4);
    assert!((utility_gain_db_from_norm(1.0) - 60.0).abs() < 1e-4);
    assert!((utility_gain_db_from_norm(0.825) - 21.4).abs() < 0.25);

    assert_eq!(format_utility_pan(0.0), "50L");
    assert_eq!(format_utility_pan(0.5), "C");
    assert_eq!(format_utility_pan(1.0), "50R");

    let defs = FxSlotParams::default_params_for_type(FxType::Utility);
    let mod_offsets = [0.0_f32; NUM_MOD_DESTS];

    // 2. Unity passthrough at defaults (100% Width, C Pan, 0 dB Gain, 100% Mix, Inv L/R off)
    let mut params = FxRackParams::default();
    params.buses[0].slots[0] = FxSlotParams {
        enabled: true,
        fx_type: FxType::Utility,
        stack: 1,
        params: defs,
        utility_inv_l: false,
        utility_inv_r: false,
        ..FxSlotParams::default()
    };
    let mut rack = FxRackState::new(48_000.0);
    rack.prepare_for_params(&params);
    let (ul, ur) = rack.process_buses_sample(
        (0.45, -0.25),
        (0.0, 0.0),
        (0.0, 0.0),
        &params,
        &mod_offsets,
        120.0,
        None,
    );
    assert!((ul - 0.45).abs() < 1e-5 && (ur + 0.25).abs() < 1e-5);

    // 3. Phase invert + 0% Width mono sum
    params.buses[0].slots[0].utility_inv_l = true;
    let mut rack_inv = FxRackState::new(48_000.0);
    rack_inv.prepare_for_params(&params);
    let (il, ir) = rack_inv.process_buses_sample(
        (0.4, 0.4),
        (0.0, 0.0),
        (0.0, 0.0),
        &params,
        &mod_offsets,
        120.0,
        None,
    );
    assert!((il + 0.4).abs() < 1e-5 && (ir - 0.4).abs() < 1e-5);

    // 4. 0% Width collapses stereo to mono + 500% boosts Side
    params.buses[0].slots[0].utility_inv_l = false;
    params.buses[0].slots[0].params[0] = 0.0; // 0% Width
    let mut rack_mono = FxRackState::new(48_000.0);
    rack_mono.prepare_for_params(&params);
    let (ml, mr) = rack_mono.process_buses_sample(
        (0.6, -0.2),
        (0.0, 0.0),
        (0.0, 0.0),
        &params,
        &mod_offsets,
        120.0,
        None,
    );
    assert!((ml - 0.2).abs() < 1e-5 && (mr - 0.2).abs() < 1e-5);

    // 5. Gain +6 dB via mod matrix raises output level
    params.buses[0].slots[0].params = defs;
    let mut mod_gain = [0.0_f32; NUM_MOD_DESTS];
    mod_gain[ModDestination::fx_bus_slot_param(0, 0, 2).index()] = 0.25; // +~6.9 dB
    let mut rack_mod = FxRackState::new(48_000.0);
    rack_mod.prepare_for_params(&params);
    let (gl, gr) = rack_mod.process_buses_sample(
        (0.1, 0.1),
        (0.0, 0.0),
        (0.0, 0.0),
        &params,
        &mod_gain,
        120.0,
        None,
    );
    assert!(gl > 0.18 && (gl - gr).abs() < 1e-5 && gl.is_finite());
}

#[test]
fn sub_bus_lp_off_and_sub_master_clipper_scopes() {
    use jishyn_dsp::{
        DirectDest, FX_SCOPE_LEN, FxRackParams, FxRackState, ModUiTelemetry, NUM_MOD_DESTS,
        SynthEngine, SynthParams, WavetableBank,
    };

    let sr = 48_000.0;
    let mod_offsets = [0.0_f32; NUM_MOD_DESTS];

    // 1. Sub LP Cutoff at 100% (2000 Hz) acts as LP Off and passes 6 kHz unattenuated,
    //    whereas 1500 Hz attenuates 6 kHz strongly.
    let run_6k = |cutoff_hz: f32, drive_db: f32, tel: Option<&ModUiTelemetry>| -> f32 {
        let mut rack = FxRackState::new(sr);
        let mut params = FxRackParams::default();
        params.sub.enabled = true;
        params.sub.lp_cutoff_hz = cutoff_hz;
        params.sub.clip_drive_db = drive_db;
        params.sub.level = 1.0;

        let mut sq = 0.0_f32;
        for n in 0..2048 {
            let x = 0.5 * (2.0 * std::f32::consts::PI * 6_000.0 * n as f32 / sr).sin();
            let (l, r) = rack.process_buses_sample(
                (0.0, 0.0),
                (0.0, 0.0),
                (x, x),
                &params,
                &mod_offsets,
                120.0,
                tel,
            );
            assert!(l.is_finite() && r.is_finite());
            if n >= 512 {
                sq += 0.5 * (l * l + r * r);
            }
        }
        (sq / 1536.0).sqrt()
    };

    let tel = ModUiTelemetry::new();
    let rms_lp_off = run_6k(2_000.0, 0.0, None);
    let rms_lp_1500 = run_6k(1_500.0, 0.0, None);
    let _ = run_6k(2_000.0, 18.0, Some(&tel));

    assert!(
        rms_lp_off > 0.34,
        "Sub LP Off (100% / 2000 Hz) must pass 6 kHz unattenuated: {rms_lp_off}"
    );
    assert!(
        rms_lp_1500 < rms_lp_off * 0.15,
        "Sub LP 1500 Hz must strongly attenuate 6 kHz: {rms_lp_1500} vs {rms_lp_off}"
    );

    let mut sub_pre = [0.0_f32; FX_SCOPE_LEN];
    let mut sub_post = [0.0_f32; FX_SCOPE_LEN];
    let sub_act = tel.sub_scope.read_snapshot(&mut sub_pre, &mut sub_post);
    assert!(
        sub_pre.iter().copied().fold(0.0_f32, f32::max) > 1.2 && sub_act > 0.1,
        "Expected sub_scope pre_peak > 1.2 and non-zero clip activity: act={sub_act}"
    );

    // 2. Master Scope populates when hot synth audio hits the master safety limiter and clears on reset
    let bank = WavetableBank::new();
    let mut sp = SynthParams::default();
    sp.amp_attack_s = 0.001;
    sp.oscs[0].level = 1.0;
    sp.routing.osc_direct[0] = DirectDest::Sub;
    sp.sub_bus.enabled = true;
    sp.sub_bus.lp_cutoff_hz = 2_000.0;
    sp.sub_bus.clip_drive_db = 12.0;
    sp.master_gain = 2.0; // +6 dB driving master limiter
    sp.master_limiter = true;

    let mut eng = SynthEngine::new(sr);
    eng.note_on(0, 60, 1.0, None, &sp);
    for _ in 0..2048 {
        let (l, r) = eng.process_sample(&sp, &bank);
        assert!(l.is_finite() && r.is_finite());
    }
    let eng_tel = eng.telemetry();
    let mut m_pre = [0.0_f32; FX_SCOPE_LEN];
    let mut m_post = [0.0_f32; FX_SCOPE_LEN];
    let m_act = eng_tel.master_scope.read_snapshot(&mut m_pre, &mut m_post);
    assert!(
        m_pre.iter().copied().fold(0.0_f32, f32::max) > 1.0 && m_act > 0.05,
        "Expected master_scope pre_peak > 1.0 and limiter activity > 0.05: act={m_act}"
    );

    eng.reset();
    let m_act_after = eng_tel.master_scope.read_snapshot(&mut m_pre, &mut m_post);
    assert_eq!(m_act_after, 0.0);
}

#[test]
fn fx_limiter_lookahead_scurve_transient_clipping_and_modulation() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModDestination, NUM_MOD_DESTS,
        limiter_ceil_db,
    };

    let sr = 48_000.0;
    let mod_offsets = [0.0_f32; NUM_MOD_DESTS];

    // 1. Ceiling invariant at 0.0 ms and 3.0 ms lookahead under +18 dB drive & sharp spikes
    let ceil_norm = 0.75; // -4.5 dB
    let ceil_lin = 10.0_f32.powf(limiter_ceil_db(ceil_norm) * 0.05);
    for la_norm in [0.0_f32, 1.0_f32] {
        let mut rack = FxRackState::new(sr);
        let mut params = FxRackParams::default();
        params.buses[0].slots[0].fx_type = FxType::Limiter;
        params.buses[0].slots[0].enabled = true;
        params.buses[0].slots[0].params = [0.75, ceil_norm, la_norm, 1.0]; // +18 dB gain
        params.buses[0].slots[0].eq_params =
            FxSlotParams::default_eq_params_for_type(FxType::Limiter);
        params.buses[0].slots[0].limiter_true_peak = true;
        rack.prepare_for_params(&params);

        for n in 0..4096 {
            let x = if n % 400 < 20 {
                0.95
            } else {
                0.35 * (2.0 * std::f32::consts::PI * 55.0 * n as f32 / sr).sin()
            };
            let (l, r) = rack.process_buses_sample(
                (x, -x),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_offsets,
                120.0,
                None,
            );
            assert!(l.is_finite() && r.is_finite());
            assert!(
                l.abs() <= ceil_lin + 1e-4 && r.abs() <= ceil_lin + 1e-4,
                "Limiter exceeded ceiling {ceil_lin} at lookahead_norm={la_norm}: l={l}, r={r}"
            );
        }
    }

    // 2. 0 ms lookahead lets micro-transient hit clipper without ducking subsequent audio
    //    as deeply as 2.0 ms lookahead.
    let measure_post_spike_rms = |la_norm: f32| -> f32 {
        let mut rack = FxRackState::new(sr);
        let mut params = FxRackParams::default();
        params.buses[0].slots[0].fx_type = FxType::Limiter;
        params.buses[0].slots[0].enabled = true;
        params.buses[0].slots[0].params = [0.0, 0.5, la_norm, 1.0]; // 0 dB gain, -9 dB ceil (~0.355)
        params.buses[0].slots[0].eq_params = [0.3, 0.1, 1.0, 0.0];
        params.buses[0].slots[0].limiter_true_peak = false;
        rack.prepare_for_params(&params);

        let la_samples = (la_norm * 3.0 * 0.001 * sr).round() as usize;
        let spike_at = 500;
        let mut sq = 0.0_f32;
        let mut count = 0;
        for n in 0..1000 {
            let base = 0.15 * (2.0 * std::f32::consts::PI * 220.0 * n as f32 / sr).sin();
            let spike = if n == spike_at { 1.0 } else { 0.0 };
            let (l, _r) = rack.process_buses_sample(
                (base + spike, base + spike),
                (0.0, 0.0),
                (0.0, 0.0),
                &params,
                &mod_offsets,
                120.0,
                None,
            );
            // Measure 1 ms right before/during spike arrival in delayed stream
            if n >= spike_at + la_samples - 24 && n < spike_at + la_samples {
                sq += l * l;
                count += 1;
            }
        }
        (sq / count.max(1) as f32).sqrt()
    };
    let rms_zero_la = measure_post_spike_rms(0.0);
    let rms_lookahead = measure_post_spike_rms(2.0 / 3.0);
    assert!(
        rms_zero_la > rms_lookahead,
        "0 ms lookahead should preserve pre-spike level rather than ducking ahead: 0ms={rms_zero_la}, 2ms={rms_lookahead}"
    );

    // 3. Delay-compensated Mix=50% at 3.0 ms lookahead has no comb cancellation on unclipped audio
    let mut rack_mix = FxRackState::new(sr);
    let mut p_mix = FxRackParams::default();
    p_mix.buses[0].slots[0].fx_type = FxType::Limiter;
    p_mix.buses[0].slots[0].enabled = true;
    p_mix.buses[0].slots[0].params = [0.0, 1.0, 1.0, 0.5]; // 0 dB gain, 0 dB ceil, 3.0 ms, 50% mix
    p_mix.buses[0].slots[0].eq_params = FxSlotParams::default_eq_params_for_type(FxType::Limiter);
    rack_mix.prepare_for_params(&p_mix);
    let mut sq_in = 0.0_f32;
    let mut sq_out = 0.0_f32;
    for n in 0..2048 {
        let x = 0.25 * (2.0 * std::f32::consts::PI * 3000.0 * n as f32 / sr).sin();
        let (l, _r) = rack_mix.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &p_mix,
            &mod_offsets,
            120.0,
            None,
        );
        if n >= 512 {
            sq_in += x * x;
            sq_out += l * l;
        }
    }
    let ratio = (sq_out / sq_in.max(1e-9)).sqrt();
    assert!(
        (ratio - 1.0).abs() < 0.03,
        "Delay-compensated 50% Mix must preserve amplitude without comb filtering: ratio={ratio}"
    );

    // 4. Mod Matrix modulation on Limiter Gain + idle sleep recovery
    let mut mod_gain = [0.0_f32; NUM_MOD_DESTS];
    mod_gain[ModDestination::fx_bus_slot_param(0, 0, 0).index()] = 0.5;
    let mut rack_mod = FxRackState::new(sr);
    let mut p_mod = FxRackParams::default();
    p_mod.buses[0].slots[0].fx_type = FxType::Limiter;
    p_mod.buses[0].slots[0].enabled = true;
    p_mod.buses[0].slots[0].params = [0.0, 1.0, 0.5, 1.0];
    p_mod.buses[0].slots[0].eq_params = FxSlotParams::default_eq_params_for_type(FxType::Limiter);
    p_mod.buses[0].slots[0].limiter_dc_block = false;
    rack_mod.prepare_for_params(&p_mod);
    for n in 0..1024 {
        let x = 0.1 * (2.0 * std::f32::consts::PI * 440.0 * n as f32 / sr).sin();
        let (l, r) = rack_mod.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &p_mod,
            &mod_gain,
            120.0,
            None,
        );
        assert!(l.is_finite() && r.is_finite());
    }
    for _ in 0..1500 {
        let _ = rack_mod.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &p_mod,
            &mod_gain,
            120.0,
            None,
        );
    }
    let (il, ir) = rack_mod.process_buses_sample(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        &p_mod,
        &mod_gain,
        120.0,
        None,
    );
    assert_eq!((il, ir), (0.0, 0.0));
}

#[test]
fn distortion_all_modes_bounded_bias_asymmetry_linear_fold_and_idle() {
    use jishyn_dsp::waveshaper::shape_sample;
    use jishyn_dsp::{
        DistortionMode, FxRackParams, FxRackState, FxSlotParams, FxType, InsertMode,
        InsertPosition, NUM_MOD_DESTS, SynthEngine, SynthParams, WavetableBank,
    };

    let sr = 48_000.0;
    let mod_zero = [0.0_f32; NUM_MOD_DESTS];

    // 1. Every DistortionMode produces finite, bounded audio and enters idle sleep cleanly
    for mode in DistortionMode::ALL {
        let mut rack = FxRackState::new(sr);
        let mut p = FxRackParams::default();
        p.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Distortion,
            enabled: true,
            stack: 1,
            distortion_mode: mode,
            params: [0.50, 0.75, 0.50, 1.0],
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&p);
        let mut peak = 0.0_f32;
        for n in 0..1024 {
            let x = 0.6 * (2.0 * std::f32::consts::PI * 220.0 * n as f32 / sr).sin();
            let (l, r) = rack.process_buses_sample(
                (x, x),
                (0.0, 0.0),
                (0.0, 0.0),
                &p,
                &mod_zero,
                120.0,
                None,
            );
            assert!(
                l.is_finite() && r.is_finite(),
                "mode {:?} produced NaN/Inf",
                mode
            );
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(
            peak > 0.05 && peak <= 1.5,
            "mode {:?} peak out of range: {}",
            mode,
            peak
        );

        for _ in 0..1500 {
            let _ = rack.process_buses_sample(
                (0.0, 0.0),
                (0.0, 0.0),
                (0.0, 0.0),
                &p,
                &mod_zero,
                120.0,
                None,
            );
        }
        let (il, ir) = rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &p,
            &mod_zero,
            120.0,
            None,
        );
        assert_eq!(
            (il, ir),
            (0.0, 0.0),
            "mode {:?} did not enter idle sleep",
            mode
        );
    }

    // 2. Bias != 0 introduces even-harmonic asymmetry on odd-symmetric shapers (ClassicC, LinearFold, HardClip)
    for mode in [
        DistortionMode::ClassicC,
        DistortionMode::LinearFold,
        DistortionMode::HardClip,
    ] {
        let mut max_sym = 0.0_f32;
        let mut max_asym = 0.0_f32;
        for &x in &[0.15_f32, 0.30, 0.45, 0.65] {
            max_sym = max_sym
                .max((shape_sample(mode, x, 0.8, 0.0) + shape_sample(mode, -x, 0.8, 0.0)).abs());
            max_asym = max_asym
                .max((shape_sample(mode, x, 0.8, 0.6) + shape_sample(mode, -x, 0.8, 0.6)).abs());
        }
        assert!(
            max_sym < 1e-5,
            "{:?} should be odd-symmetric at bias=0: {}",
            mode,
            max_sym
        );
        assert!(
            max_asym > 0.01,
            "{:?} should be asymmetric at bias=0.6: {}",
            mode,
            max_asym
        );
    }

    // 3. LinearFold exhibits multi-crossing wavefolding at high drive
    let mut crossings = 0usize;
    let mut prev = shape_sample(DistortionMode::LinearFold, -1.0, 1.0, 0.0);
    for i in 1..=200 {
        let x = -1.0 + 2.0 * (i as f32 / 200.0);
        let cur = shape_sample(DistortionMode::LinearFold, x, 1.0, 0.0);
        if (prev < 0.0 && cur >= 0.0) || (prev > 0.0 && cur <= 0.0) {
            crossings += 1;
        }
        prev = cur;
    }
    assert!(
        crossings >= 5,
        "LinearFold should cross zero multiple times at full drive, got {}",
        crossings
    );

    // 4. Expanded InsertMode variants produce finite, audible audio
    let bank = WavetableBank::new();
    for ins_mode in [
        InsertMode::ClassicA,
        InsertMode::ClassicB,
        InsertMode::ClassicC,
        InsertMode::DiodeA,
        InsertMode::DiodeB,
        InsertMode::LinearFold,
        InsertMode::SineFold,
        InsertMode::HardClip,
        InsertMode::HalfRectify,
        InsertMode::FullRectify,
    ] {
        let mut eng = SynthEngine::new(sr);
        let mut sp = SynthParams::default();
        sp.oscs[0].enabled = true;
        sp.oscs[0].level = 0.8;
        sp.routing.inserts[0].mode = ins_mode;
        sp.routing.inserts[0].position = InsertPosition::PreFilter;
        sp.routing.inserts[0].drive = 0.7;
        eng.note_on(0, 60, 1.0, None, &sp);
        let mut ins_peak = 0.0_f32;
        for _ in 0..512 {
            let (l, r) = eng.process_sample(&sp, &bank);
            assert!(l.is_finite() && r.is_finite());
            ins_peak = ins_peak.max(l.abs()).max(r.abs());
        }
        assert!(
            ins_peak > 0.01,
            "InsertMode {:?} produced silence",
            ins_mode
        );
    }
}

#[test]
fn fx_multiband_dist_flat_xover_per_band_harmonics_solo_and_idle() {
    use jishyn_dsp::{
        DistortionMode, FxRackParams, FxRackState, FxSlotParams, FxType,
        MB_BAND_LEVEL_DEFAULT_NORM, MB_XOVER_HIGH_DEFAULT_NORM, MB_XOVER_LOW_DEFAULT_NORM,
        MbDistBandParams, ModDestination, NUM_MOD_DESTS,
    };

    let sr = 96_000.0;
    let mod_zero = [0.0_f32; NUM_MOD_DESTS];

    // 1. Flat unity magnitude sum (+-0.1 dB across 20 Hz .. 20 kHz) when bands are neutral (mix=0 or bypassed)
    for bypass_mode in [false, true] {
        let mut p = FxRackParams::default();
        p.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::MultibandDist,
            enabled: true,
            stack: 1,
            params: [
                MB_XOVER_LOW_DEFAULT_NORM,
                MB_XOVER_HIGH_DEFAULT_NORM,
                0.50,
                1.0,
            ],
            mb_bands: [MbDistBandParams {
                mode: DistortionMode::Tube,
                enabled: !bypass_mode,
                solo: false,
                drive: 0.0,
                bias: 0.5,
                level: MB_BAND_LEVEL_DEFAULT_NORM,
                mix: 0.0,
            }; 3],
            ..FxSlotParams::default()
        };

        for freq_hz in [
            25.0_f32, 60.0, 150.0, 200.0, 650.0, 1500.0, 2500.0, 6000.0, 12000.0, 18000.0,
        ] {
            let mut rack = FxRackState::new(sr);
            rack.prepare_for_params(&p);
            let mut rms_in_sq = 0.0_f64;
            let mut rms_out_sq = 0.0_f64;
            // Measure over an exact integer number of cycles after settling the 200 Hz LR4 phase response
            let period_samples = (sr / freq_hz).round().max(1.0) as usize;
            let cycles = ((9_600.0 / period_samples as f32).ceil() as usize).max(4);
            let measure = cycles * period_samples;
            let settle = 24_000;
            for n in 0..(settle + measure) {
                let x = 0.25 * (2.0 * std::f32::consts::PI * freq_hz * n as f32 / sr).sin();
                let (l, r) = rack.process_buses_sample(
                    (x, x),
                    (0.0, 0.0),
                    (0.0, 0.0),
                    &p,
                    &mod_zero,
                    120.0,
                    None,
                );
                assert!(l.is_finite() && r.is_finite());
                if n >= settle {
                    rms_in_sq += (x as f64) * (x as f64);
                    rms_out_sq += (l as f64) * (l as f64);
                }
            }
            let gain_db = 10.0 * (rms_out_sq / rms_in_sq).log10();
            assert!(
                gain_db.abs() <= 0.1,
                "LR4 sum not flat at {freq_hz} Hz (bypass={bypass_mode}): {gain_db:+.4} dB"
            );
        }
    }

    // 2. Independent harmonic generation per band: Low driven with SineFold, High bypassed
    let measure_thd_energy = |freq_hz: f32, bands: [MbDistBandParams; 3]| -> f64 {
        let mut rack = FxRackState::new(sr);
        let mut p = FxRackParams::default();
        p.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::MultibandDist,
            enabled: true,
            stack: 1,
            params: [
                MB_XOVER_LOW_DEFAULT_NORM,
                MB_XOVER_HIGH_DEFAULT_NORM,
                0.50,
                1.0,
            ],
            mb_bands: bands,
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&p);
        let n_fft = 8192;
        let settle = 4096;
        let mut out_buf = Vec::with_capacity(n_fft);
        for n in 0..(settle + n_fft) {
            let x = 0.5 * (2.0 * std::f32::consts::PI * freq_hz * n as f32 / sr).sin();
            let (l, _) = rack.process_buses_sample(
                (x, x),
                (0.0, 0.0),
                (0.0, 0.0),
                &p,
                &mod_zero,
                120.0,
                None,
            );
            if n >= settle {
                out_buf.push(l as f64);
            }
        }
        // Goertzel at fundamental vs 3rd harmonic
        let goertzel = |target_hz: f32| -> f64 {
            let omega = 2.0 * std::f64::consts::PI * target_hz as f64 / sr as f64;
            let coeff = 2.0 * omega.cos();
            let (mut s1, mut s2) = (0.0, 0.0);
            for &s in &out_buf {
                let s0 = s + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0).sqrt()
        };
        let h1 = goertzel(freq_hz).max(1e-9);
        let h3 = goertzel(freq_hz * 3.0);
        h3 / h1
    };

    let low_only_bands = [
        MbDistBandParams {
            mode: DistortionMode::LinearFold,
            enabled: true,
            solo: false,
            drive: 0.85,
            bias: 0.5,
            level: MB_BAND_LEVEL_DEFAULT_NORM,
            mix: 1.0,
        },
        MbDistBandParams {
            enabled: false,
            ..MbDistBandParams::default()
        },
        MbDistBandParams {
            enabled: false,
            ..MbDistBandParams::default()
        },
    ];
    let low_h3 = measure_thd_energy(60.0, low_only_bands);
    let high_h3 = measure_thd_energy(8_000.0, low_only_bands);
    assert!(
        low_h3 > 0.05,
        "Low band should generate strong harmonics on 60 Hz: {low_h3}"
    );
    assert!(
        high_h3 < 0.002,
        "Bypassed High band should leave 8 kHz clean: {high_h3}"
    );

    // 3. Band solo isolates the soloed band + idle recovery + modulated xover
    let mut solo_rack = FxRackState::new(sr);
    let mut sp = FxRackParams::default();
    sp.buses[0].slots[0] = FxSlotParams {
        fx_type: FxType::MultibandDist,
        enabled: true,
        stack: 1,
        params: [
            MB_XOVER_LOW_DEFAULT_NORM,
            MB_XOVER_HIGH_DEFAULT_NORM,
            0.50,
            1.0,
        ],
        mb_bands: [
            MbDistBandParams {
                solo: true,
                drive: 0.0,
                mix: 0.0,
                ..MbDistBandParams::default()
            },
            MbDistBandParams {
                solo: false,
                drive: 0.0,
                mix: 0.0,
                ..MbDistBandParams::default()
            },
            MbDistBandParams {
                solo: false,
                drive: 0.0,
                mix: 0.0,
                ..MbDistBandParams::default()
            },
        ],
        ..FxSlotParams::default()
    };
    solo_rack.prepare_for_params(&sp);
    let mut high_rms = 0.0_f64;
    for n in 0..8000 {
        let x = 0.4 * (2.0 * std::f32::consts::PI * 8000.0 * n as f32 / sr).sin();
        let (l, _) = solo_rack.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &sp,
            &mod_zero,
            120.0,
            None,
        );
        if n >= 4000 {
            high_rms += (l as f64) * (l as f64);
        }
    }
    assert!(
        high_rms < 1e-3,
        "Soloing Low band should attenuate 8 kHz high content: {high_rms}"
    );

    // Modulate P1 (LOW XOV) cleanly and verify idle sleep recovery
    let mut mod_xov = [0.0_f32; NUM_MOD_DESTS];
    mod_xov[ModDestination::fx_bus_slot_param(0, 0, 0).index()] = 0.4;
    let (ml, mr) = solo_rack.process_buses_sample(
        (0.1, -0.1),
        (0.0, 0.0),
        (0.0, 0.0),
        &sp,
        &mod_xov,
        120.0,
        None,
    );
    assert!(ml.is_finite() && mr.is_finite());

    // Verify 16-param ModDestination round-trip + per-band drive/level modulation
    for bus in 0..3 {
        for slot in 0..8 {
            for param in 0..16 {
                let d = ModDestination::fx_bus_slot_param(bus, slot, param);
                assert_eq!(d.fx_slot_param_coords(), Some((bus, slot, param)));
            }
        }
    }
    let mut mod_band = [0.0_f32; NUM_MOD_DESTS];
    mod_band[ModDestination::fx_bus_slot_param(0, 0, 6).index()] = -0.5; // Low band level down
    let mut mod_rms = 0.0_f64;
    let mut base_rms = 0.0_f64;
    let mut base_rack = FxRackState::new(sr);
    base_rack.prepare_for_params(&sp);
    let mut mod_rack = FxRackState::new(sr);
    mod_rack.prepare_for_params(&sp);
    for n in 0..4000 {
        let x = 0.4 * (2.0 * std::f32::consts::PI * 60.0 * n as f32 / sr).sin();
        let (bl, _) = base_rack.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &sp,
            &mod_zero,
            120.0,
            None,
        );
        let (ml2, _) = mod_rack.process_buses_sample(
            (x, x),
            (0.0, 0.0),
            (0.0, 0.0),
            &sp,
            &mod_band,
            120.0,
            None,
        );
        if n >= 2000 {
            base_rms += (bl as f64) * (bl as f64);
            mod_rms += (ml2 as f64) * (ml2 as f64);
        }
    }
    assert!(
        mod_rms < base_rms * 0.25,
        "Negative Low Level mod should attenuate output: mod={mod_rms} base={base_rms}"
    );

    for _ in 0..1500 {
        let _ = solo_rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &sp,
            &mod_zero,
            120.0,
            None,
        );
    }
    let (il, ir) = solo_rack.process_buses_sample(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        &sp,
        &mod_zero,
        120.0,
        None,
    );
    assert_eq!((il, ir), (0.0, 0.0));
}

#[test]
fn fx_flanger_high_feedback_polarity_stack_mod_and_idle() {
    use jishyn_dsp::{
        FxRackParams, FxRackState, FxSlotParams, FxType, ModDestination, NUM_MOD_DESTS,
    };

    let sr = 48_000.0;
    let mod_zero = [0.0_f32; NUM_MOD_DESTS];

    // 1. Positive (+95%) vs negative (-95%) feedback sweeps stay bounded & produce distinct comb spectra
    let run_sweep = |fb_norm: f32, stack: u8, mods: &[f32; NUM_MOD_DESTS]| -> (f32, f64) {
        let mut rack = FxRackState::new(sr);
        let mut p = FxRackParams::default();
        p.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Flanger,
            enabled: true,
            stack,
            // Rate ~1.5 Hz, Depth 100%, Manual ~1.0 ms (matched harmonic), Mix 100%
            params: [0.64, 1.0, 0.46, 1.0],
            // Feedbk, Phase 90°, LowCut off (20Hz), Tone open (~12kHz)
            eq_params: [fb_norm, 0.50, 0.0, 0.85],
            ..FxSlotParams::default()
        };
        rack.prepare_for_params(&p);
        let mut peak = 0.0_f32;
        let mut rms_sq = 0.0_f64;
        for n in 0..8192 {
            // Broadband saw-like impulse pulse train at 250 Hz -> rich harmonic combs
            let phase = (n as f32 * 250.0 / sr).fract();
            let x = (phase * 2.0 - 1.0) * 0.35;
            let (l, r) =
                rack.process_buses_sample((x, x), (0.0, 0.0), (0.0, 0.0), &p, mods, 120.0, None);
            assert!(
                l.is_finite() && r.is_finite(),
                "Flanger NaN/Inf at fb_norm={fb_norm}"
            );
            peak = peak.max(l.abs()).max(r.abs());
            if n >= 2048 {
                rms_sq += (l as f64) * (l as f64);
            }
        }
        (peak, rms_sq / 6144.0)
    };

    let fb_pos = 0.5 + 0.95 / 1.98;
    let fb_neg = 0.5 - 0.95 / 1.98;
    let (pk_pos, energy_pos) = run_sweep(fb_pos, 1, &mod_zero);
    let (pk_neg, energy_neg) = run_sweep(fb_neg, 1, &mod_zero);
    assert!(
        pk_pos < 2.5 && pk_neg < 2.5,
        "Flanger feedback ran away: +{pk_pos} / -{pk_neg}"
    );
    assert!(
        (energy_pos - energy_neg).abs() > 1e-3,
        "Positive (+95%) vs negative (-95%) feedback must differ in hollow vs resonant energy: pos={energy_pos}, neg={energy_neg}"
    );

    // 2. STACK=3 & ModDestination modulation + idle recovery
    let mut mods = [0.0_f32; NUM_MOD_DESTS];
    mods[ModDestination::fx_bus_slot_param(0, 0, 0).index()] = 0.25; // Rate mod
    mods[ModDestination::fx_bus_slot_param(0, 0, 4).index()] = -0.3; // Feedback mod
    let (pk_stack, _) = run_sweep(0.85, 3, &mods);
    assert!(pk_stack > 0.02 && pk_stack < 3.0);

    let mut idle_rack = FxRackState::new(sr);
    let mut ip = FxRackParams::default();
    ip.buses[0].slots[0] = FxSlotParams {
        fx_type: FxType::Flanger,
        enabled: true,
        stack: 1,
        params: [0.4, 0.7, 0.45, 1.0],
        eq_params: [0.8, 0.5, 0.0, 0.85],
        ..FxSlotParams::default()
    };
    idle_rack.prepare_for_params(&ip);
    let (wl, wr) = idle_rack.process_buses_sample(
        (0.4, -0.4),
        (0.0, 0.0),
        (0.0, 0.0),
        &ip,
        &mod_zero,
        120.0,
        None,
    );
    assert!(wl.is_finite() && wr.is_finite());
    for _ in 0..4500 {
        let _ = idle_rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            &ip,
            &mod_zero,
            120.0,
            None,
        );
    }
    let (il, ir) = idle_rack.process_buses_sample(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        &ip,
        &mod_zero,
        120.0,
        None,
    );
    assert_eq!((il, ir), (0.0, 0.0));
}

#[test]
fn fx_bus_c_8_slots_lane_routing_topologies_and_filter_bus_guards() {
    use jishyn_dsp::{
        DirectDest, FX_SCOPE_LEN, FilterBusDest, FxBusParams, FxBusTopology, FxRackParams,
        FxRackState, FxSlotParams, FxType, ModDestination, ModMatrixSource, ModSlot,
        ModUiTelemetry, NUM_MOD_DESTS,
    };

    let sr = 48_000.0;
    let mod_zero = [0.0_f32; NUM_MOD_DESTS];

    // 1. All 6 FxBusTopology variants round-trip through lane targets
    for topo in [
        FxBusTopology::Parallel,
        FxBusTopology::Serial,
        FxBusTopology::SerialAll,
        FxBusTopology::ABToC,
        FxBusTopology::AToC,
        FxBusTopology::BToC,
    ] {
        assert_eq!(
            FxBusTopology::from_lane_targets(topo.bus_a_target(), topo.bus_b_target()),
            topo
        );
    }

    // 2. Verify ModDestination coordinates and modulation on Bus C slot 8 + BusCLevel/BusCPan + telemetry
    assert_eq!(
        ModDestination::fx_bus_slot_param(2, 0, 0),
        ModDestination::FxSlotParam {
            bus: 2,
            slot: 0,
            param: 0
        }
    );
    assert_eq!(
        ModDestination::fx_bus_slot_param(2, 7, 7),
        ModDestination::FxSlotParam {
            bus: 2,
            slot: 7,
            param: 7
        }
    );
    assert_eq!(
        ModDestination::fx_bus_slot_param(2, 7, 7).fx_slot_param_coords(),
        Some((2, 7, 7))
    );
    assert_eq!(ModDestination::BusCLevel.name(), "BUS C LVL");
    assert_eq!(ModDestination::BusCPan.name(), "BUS C PAN");

    let mut bus_c_rack = FxRackState::new(sr);
    let telemetry = ModUiTelemetry::new();
    let mut bus_c_params = FxRackParams::default();
    bus_c_params.buses[2].slots[7] = FxSlotParams {
        fx_type: FxType::Utility,
        enabled: true,
        stack: 1,
        params: [0.5, 0.5, 0.5, 1.0],
        ..FxSlotParams::default()
    };
    bus_c_rack.prepare_for_params(&bus_c_params);
    let (base_l, base_r) = bus_c_rack.process_buses_sample(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.3, 0.3),
        &bus_c_params,
        &mod_zero,
        120.0,
        Some(&telemetry),
    );
    assert!((base_l - 0.3).abs() < 1e-4 && (base_r - 0.3).abs() < 1e-4);

    let mut mod_bus_c = [0.0_f32; NUM_MOD_DESTS];
    mod_bus_c[ModDestination::fx_bus_slot_param(2, 7, 0).index()] = -0.3; // Utility gain reduction
    mod_bus_c[ModDestination::BusCPan.index()] = 0.8; // Pan hard right
    let mut attenuated_l = 0.0_f32;
    let mut panned_r = 0.0_f32;
    for _ in 0..1_024 {
        let (l, r) = bus_c_rack.process_buses_sample(
            (0.0, 0.0),
            (0.0, 0.0),
            (0.3, 0.3),
            &bus_c_params,
            &mod_bus_c,
            120.0,
            Some(&telemetry),
        );
        attenuated_l = l;
        panned_r = r;
    }
    assert!(attenuated_l.abs() < 0.05 && panned_r > attenuated_l);

    let mut pre = [0.0_f32; FX_SCOPE_LEN];
    let mut post = [0.0_f32; FX_SCOPE_LEN];
    let _ = telemetry.fx_scope(2, 7).read_snapshot(&mut pre, &mut post);
    assert!(pre.iter().any(|&v| v > 0.0));

    // 3. Verify all 6 FxBusTopology routing paths using Bus levels as signal gates
    let route_probe = |topo: FxBusTopology, lvl: [f32; 3], inp: [f32; 3]| -> f32 {
        let mut r = FxRackState::new(sr);
        let mut p = FxRackParams::default();
        p.topology = topo;
        for b in 0..3 {
            p.buses[b] = FxBusParams::default();
            p.buses[b].level = lvl[b];
        }
        let (l, _) = r.process_buses_sample(
            (inp[0], inp[0]),
            (inp[1], inp[1]),
            (inp[2], inp[2]),
            &p,
            &mod_zero,
            120.0,
            None,
        );
        l
    };

    // Parallel (A | B | C): muting B & C preserves A
    assert!(
        (route_probe(FxBusTopology::Parallel, [1.0, 0.0, 0.0], [0.4, 0.2, 0.1]) - 0.4).abs() < 1e-5
    );
    // Serial (A -> B | C): muting B drops A, while C stays audible
    assert!(
        (route_probe(FxBusTopology::Serial, [1.0, 0.0, 1.0], [0.4, 0.0, 0.15]) - 0.15).abs() < 1e-5
    );
    // SerialAll (A -> B -> C): muting C drops A+B; all unmuted sums A+B through C
    assert!(route_probe(FxBusTopology::SerialAll, [1.0, 1.0, 0.0], [0.4, 0.2, 0.1]).abs() < 1e-5);
    assert!(
        (route_probe(FxBusTopology::SerialAll, [1.0, 1.0, 1.0], [0.4, 0.2, 0.1]) - 0.7).abs()
            < 1e-5
    );
    // ABToC ((A | B) -> C): muting C drops both A & B; unmuted sums A+B->C
    assert!(route_probe(FxBusTopology::ABToC, [1.0, 1.0, 0.0], [0.4, 0.2, 0.0]).abs() < 1e-5);
    assert!(
        (route_probe(FxBusTopology::ABToC, [1.0, 1.0, 1.0], [0.4, 0.2, 0.0]) - 0.6).abs() < 1e-5
    );
    // AToC (A -> C | B): muting B still passes A->C
    assert!(
        (route_probe(FxBusTopology::AToC, [1.0, 0.0, 1.0], [0.4, 0.2, 0.0]) - 0.4).abs() < 1e-5
    );
    assert!(
        (route_probe(FxBusTopology::AToC, [1.0, 1.0, 0.0], [0.4, 0.2, 0.0]) - 0.2).abs() < 1e-5
    );
    // BToC (A | B -> C): muting C passes A and drops B
    assert!(
        (route_probe(FxBusTopology::BToC, [1.0, 1.0, 0.0], [0.4, 0.2, 0.0]) - 0.4).abs() < 1e-5
    );
    assert!(
        (route_probe(FxBusTopology::BToC, [1.0, 1.0, 1.0], [0.4, 0.2, 0.0]) - 0.6).abs() < 1e-5
    );

    // 4. FilterBusDest::{AC, BC, All} + no double-feed under downstream topologies in SynthEngine
    let bank = WavetableBank::new();
    let render_peak = |f1_bus: FilterBusDest, topo: FxBusTopology, mod_c_lvl: f32| -> f32 {
        let mut p = SynthParams::default();
        p.dc_blocker = false;
        p.master_limiter = false;
        p.master_gain = 1.0;
        p.amp_attack_s = 0.001;
        p.oscs[0].level = 1.0;
        p.routing.osc_direct[0] = DirectDest::Off;
        p.routing.osc_filter_balance[0] = -1.0; // 100% Filter 1
        p.routing.filter_out_bus[0] = f1_bus;
        p.fx_bus_topology = topo;
        p.mod_matrix.slots[0] = ModSlot {
            source: ModMatrixSource::Macro1,
            destination: ModDestination::BusCLevel,
            depth: mod_c_lvl,
            bipolar: false,
            enabled: true,
            ..ModSlot::default()
        };
        p.mod_matrix.rebuild_index();
        p.macros[0] = 1.0;

        let mut e = SynthEngine::new(sr);
        e.note_on(0, 60, 1.0, None, &p);
        let mut pk = 0.0_f32;
        for _ in 0..1024 {
            let (l, r) = e.process_sample(&p, &bank);
            pk = pk.max(l.abs()).max(r.abs());
        }
        pk
    };

    // Guard against double-feeding: A->C cascade under AC matches single BusA->AToC, not 2x
    let pk_a_atoc = render_peak(FilterBusDest::BusA, FxBusTopology::AToC, 0.0);
    let pk_ac_atoc = render_peak(FilterBusDest::AC, FxBusTopology::AToC, 0.0);
    let pk_ac_parallel = render_peak(FilterBusDest::AC, FxBusTopology::Parallel, 0.0);
    assert!(pk_a_atoc > 0.05 && (pk_a_atoc - pk_ac_atoc).abs() < 1e-5);
    assert!(pk_ac_parallel > pk_ac_atoc * 1.5);

    let pk_b_btoc = render_peak(FilterBusDest::BusB, FxBusTopology::BToC, 0.0);
    let pk_bc_btoc = render_peak(FilterBusDest::BC, FxBusTopology::BToC, 0.0);
    assert!(pk_b_btoc > 0.05 && (pk_b_btoc - pk_bc_btoc).abs() < 1e-5);

    let pk_a_sall = render_peak(FilterBusDest::BusA, FxBusTopology::SerialAll, 0.0);
    let pk_all_sall = render_peak(FilterBusDest::All, FxBusTopology::SerialAll, 0.0);
    assert!(pk_a_sall > 0.05 && (pk_a_sall - pk_all_sall).abs() < 1e-5);

    // Sub/Bus C modulation changes final amplitude cleanly
    let pk_c_full = render_peak(FilterBusDest::Sub, FxBusTopology::Parallel, 0.0);
    let pk_c_mod_down = render_peak(FilterBusDest::Sub, FxBusTopology::Parallel, -1.0);
    assert!(pk_c_full > 0.05 && pk_c_mod_down < 1e-5);
}

#[test]
fn insert_enabled_bypass_and_transfer_curve_evaluation() {
    use jishyn_dsp::{
        EngineMode, InsertMode, InsertParams, InsertShaperState, evaluate_insert_curve,
    };

    let mut shaper = InsertShaperState::new();
    let mut p = InsertParams::default();
    assert!(!p.enabled);
    assert_eq!(p.mode, InsertMode::ClassicA);
    p.enabled = true;
    p.mode = InsertMode::Tube;
    p.drive = 0.85;
    p.mix = 1.0;

    let (wet_l, wet_r) = shaper.process_stereo(0.4, -0.4, &p, EngineMode::Hq, 48_000.0);
    assert!((wet_l - 0.4).abs() > 0.1 && wet_l.is_finite() && wet_r.is_finite());

    p.enabled = false;
    let (byp_l, byp_r) = shaper.process_stereo(0.4, -0.4, &p, EngineMode::Hq, 48_000.0);
    assert!((byp_l - 0.4).abs() < 1e-6 && (byp_r + 0.4).abs() < 1e-6);

    for idx in 0..=18 {
        let mode = InsertMode::from_index(idx);
        let y = evaluate_insert_curve(mode, 0.5, 0.7);
        assert!(y.is_finite());
    }
}

#[test]
fn fx_clipper_pcm_stage_catches_oversampled_overshoots() {
    use jishyn_dsp::fx::dynamics::JSatClipperStereo;

    let ceil_norm = 0.5; // -9 dB
    let ceil_db = -18.0 + ceil_norm * 18.0;
    let ceil_lin = 10.0_f32.powf(ceil_db * 0.05);

    for knee in [0.0_f32, 0.5_f32] {
        let mut clipper = JSatClipperStereo::new(48_000.0);
        let p = [0.75, ceil_norm, knee, 1.0];
        let mut max_pcm_peak = 0.0_f32;
        for i in 0..512 {
            // Sharp alternating square/impulse steps that cause Gibbs overshoot in 4x downsampling
            let s = if (i % 16) < 8 { 0.95 } else { -0.95 };
            let (out_l, out_r, _) = clipper.process(s, -s, p, true, false);
            max_pcm_peak = max_pcm_peak.max(out_l.abs()).max(out_r.abs());
        }
        assert!(
            max_pcm_peak <= ceil_lin + 1e-6,
            "PCM stage (knee={knee}) exceeded ceiling {ceil_lin}: {max_pcm_peak}"
        );
    }
}

#[test]
fn fx_clipper_and_limiter_zero_db_ceiling_stays_strictly_below_unity() {
    use jishyn_dsp::fx::dynamics::JSatClipperStereo;
    use jishyn_dsp::fx::limiter::LimiterStereo;

    // Hot inputs (> 1.0) that also exercise f32 `in + (ceil - in)` rounding if not short-circuited
    let hot_inputs = [1.3_f32, -1.7, 2.35, -3.25, 4.0, -0.9999999, 1.000001];

    // 1. JSatClipperStereo at 0.0 dB ceiling (p[1] = 1.0), 100% wet (p[3] = 1.0), PCM clip enabled
    for knee in [0.0_f32, 0.25, 0.5, 1.0] {
        let mut clipper = JSatClipperStereo::new(48_000.0);
        let p = [0.75, 1.0, knee, 1.0]; // +18 dB drive, 0.0 dB ceil, 100% mix
        let mut max_peak = 0.0_f32;
        for i in 0..1024 {
            let s = hot_inputs[i % hot_inputs.len()];
            let (out_l, out_r, _) = clipper.process(s, -s, p, true, false);
            assert!(
                out_l.abs() < 1.0 && out_r.abs() < 1.0,
                "JSatClipperStereo reached/exceeded 1.0 at 0.0 dB ceil (knee={knee}, i={i}): l={out_l}, r={out_r}"
            );
            max_peak = max_peak.max(out_l.abs()).max(out_r.abs());
        }
        if knee == 0.0 {
            assert!(
                max_peak > 0.999,
                "JSatClipperStereo 0.0 dB hard ceiling dropped unexpectedly low: {max_peak}"
            );
        }
    }

    // 2. LimiterStereo at 0.0 dB ceiling (p[1] = 1.0), 100% wet (p[3] = 1.0)
    for (la_norm, true_peak, knee) in [
        (0.0_f32, false, 0.0_f32),
        (0.10, false, 0.5),
        (1.0, true, 0.0),
        (1.0, true, 1.0),
    ] {
        let mut limiter = LimiterStereo::new(48_000.0);
        let p = [0.75, 1.0, la_norm, 1.0]; // +18 dB gain, 0.0 dB ceil, 100% mix
        let eq = [0.53, knee, 1.0, 1.0];
        let mut max_peak = 0.0_f32;
        for i in 0..1024 {
            let s = hot_inputs[i % hot_inputs.len()];
            let (out_l, out_r, _) = limiter.process(s, -s, p, eq, true_peak, false);
            assert!(
                out_l.abs() < 1.0 && out_r.abs() < 1.0,
                "LimiterStereo reached/exceeded 1.0 at 0.0 dB ceil (la={la_norm}, tp={true_peak}, knee={knee}, i={i}): l={out_l}, r={out_r}"
            );
            max_peak = max_peak.max(out_l.abs()).max(out_r.abs());
        }
        if knee == 0.0 && !true_peak {
            assert!(
                max_peak > 0.999,
                "LimiterStereo 0.0 dB hard ceiling dropped unexpectedly low: {max_peak}"
            );
        }
    }
}

#[test]
fn phase_b_90_fx_units_order_bypass_mute_and_mod_serde() {
    use jishyn_dsp::{
        FxRackOrder, FxRackParams, FxRackState, FxSlotParams, FxType, ModDestination, NUM_FX_SLOTS,
        NUM_MOD_DESTS,
    };

    assert_eq!(NUM_FX_SLOTS, 30);

    // 1. Extended 30-slot ModDestination coordinate & index round-trip
    for bus in 0..3 {
        for slot in [0usize, 7, 8, 29] {
            for param in [0usize, 3, 4, 15] {
                let d = ModDestination::fx_bus_slot_param(bus, slot, param);
                assert_eq!(d.fx_slot_param_coords(), Some((bus, slot, param)));
                assert_eq!(ModDestination::from_index(d.index()), Some(d));
            }
        }
    }
    assert_eq!(
        ModDestination::from_index(ModDestination::Filter1Cutoff.index()),
        Some(ModDestination::Filter1Cutoff)
    );
    assert_eq!(
        ModDestination::from_index(ModDestination::BusCLevel.index()),
        Some(ModDestination::BusCLevel)
    );

    // 2. FxRackOrder operations (insert, move_within_lane, remove, reconcile)
    let mut order = FxRackOrder::empty_explicit();
    assert_eq!(order.first_free_slot(0), Some(0));
    assert!(order.insert_at(0, 0, 0));
    assert!(order.insert_at(0, 1, 1));
    assert!(order.insert_at(0, 2, 2));
    assert_eq!(order.active_slots(0), &[0, 1, 2]);
    // Move pos 2 -> pos 0 => [2, 0, 1]
    assert!(order.move_within_lane(0, 2, 0));
    assert_eq!(order.active_slots(0), &[2, 0, 1]);
    // Move pos 0 -> end (3) => [0, 1, 2]
    assert!(order.move_within_lane(0, 0, 3));
    assert_eq!(order.active_slots(0), &[0, 1, 2]);
    // Remove slot 1 => [0, 2], first_free_slot == Some(1)
    assert!(order.remove_slot(0, 1));
    assert_eq!(order.active_slots(0), &[0, 2]);
    assert_eq!(order.first_free_slot(0), Some(1));

    // Reconcile drops inactive slot 2 and appends newly active slot 29
    let mut rec = order;
    rec.reconcile_with_active_mask([(1u32 << 0) | (1u32 << 29), 0, 0]);
    assert_eq!(rec.active_slots(0), &[0, 29]);

    // 3. Explicit order controls DSP execution order (Filter -> Distortion != Distortion -> Filter)
    let sr = 48_000.0;
    let zeros = [0.0_f32; NUM_MOD_DESTS];
    let run_ordered = |order_slots: [u8; 2], lane_enabled: bool, lane_muted: bool| -> f32 {
        let mut rack = FxRackState::new(sr);
        let mut rp = FxRackParams::default();
        rp.buses[0].enabled = lane_enabled;
        rp.buses[0].muted = lane_muted;
        // Slot 0: hard Distortion
        rp.buses[0].slots[0] = FxSlotParams {
            fx_type: FxType::Distortion,
            enabled: true,
            stack: 1,
            params: [0.5, 0.95, 0.5, 1.0],
            ..FxSlotParams::default()
        };
        // Slot 29 (30th slot!): Steep LP Filter at ~200 Hz
        rp.buses[0].slots[29] = FxSlotParams {
            fx_type: FxType::Filter,
            enabled: true,
            stack: 1,
            params: [0.22, 0.2, 0.0, 1.0],
            ..FxSlotParams::default()
        };
        rp.order = FxRackOrder::empty_explicit();
        rp.order.insert_at(0, 0, order_slots[0] as usize);
        rp.order.insert_at(0, 1, order_slots[1] as usize);
        rack.prepare_for_params(&rp);

        let mut high_diff = 0.0_f32;
        let mut prev = 0.0_f32;
        for i in 0..1024 {
            let x = 0.5 * (std::f32::consts::TAU * 150.0 * i as f32 / sr).sin();
            let (l, _) =
                rack.process_buses_sample((x, x), (0.0, 0.0), (0.0, 0.0), &rp, &zeros, 120.0, None);
            if i > 256 {
                high_diff += (l - prev).abs();
            }
            prev = l;
        }
        high_diff
    };

    // Distortion THEN LP Filter is smoother (lower derivative sum) than LP Filter THEN Distortion
    let dist_then_lp = run_ordered([0, 29], true, false);
    let lp_then_dist = run_ordered([29, 0], true, false);
    assert!(
        lp_then_dist > dist_then_lp * 1.15,
        "Explicit FxRackOrder must govern DSP order: dist->lp={dist_then_lp}, lp->dist={lp_then_dist}"
    );

    // 4. Per-lane Bypass (`enabled = false`) passes dry signal; Mute (`muted = true`) silences lane
    let bypassed = run_ordered([0, 29], false, false);
    let muted = run_ordered([0, 29], true, true);
    assert!(
        bypassed > 1.0,
        "Bypassed lane must still pass dry signal: {bypassed}"
    );
    assert_eq!(muted, 0.0, "Muted lane must output exact silence");
}

#[test]
fn env_5_through_8_and_modseq_5_through_8_modulate_destinations() {
    use jishyn_dsp::{ModDestination, ModMatrixSource};

    let mut p = SynthParams::default();
    p.amp_attack_s = 0.001;
    p.amp_sustain = 1.0;
    for env in &mut p.mod_envs {
        env.attack_s = 0.001;
        env.sustain = 1.0;
    }

    // Route ENV 5..8 -> Osc 1..4 Level, and MODSEQ 5..8 -> Osc 1..4 WtPos
    // Plus Macro1 -> ModSeq5Rate..ModSeq8Rate
    for i in 0..4 {
        p.mod_matrix.assign_or_update(
            ModMatrixSource::ENVS[4 + i],
            ModDestination::osc_level(i),
            0.5,
        );
        p.mod_matrix.assign_or_update(
            ModMatrixSource::MODSEQS[4 + i],
            ModDestination::osc_wt_pos(i),
            0.4,
        );
        p.mod_matrix.assign_or_update(
            ModMatrixSource::Macro1,
            ModDestination::modseq_rate(4 + i),
            0.25,
        );
    }
    p.macros[0] = 0.8;
    for i in 0..4 {
        assert!(p.mod_matrix.is_source_routed(ModMatrixSource::ENVS[4 + i]));
        assert!(
            p.mod_matrix
                .is_source_routed(ModMatrixSource::MODSEQS[4 + i])
        );
    }

    let bank = WavetableBank::new();
    let mut engine = SynthEngine::new(48_000.0);
    engine.note_on(0, 60, 1.0, None, &p);
    let mut max_abs = 0.0_f32;
    for _ in 0..1024 {
        let (l, r) = engine.process_sample(&p, &bank);
        assert!(l.is_finite() && r.is_finite());
        max_abs = max_abs.max(l.abs()).max(r.abs());
    }
    assert!(max_abs > 0.05);

    let t = engine.telemetry();
    for i in 0..4 {
        let lvl = t.source_level(ModMatrixSource::ENVS[4 + i]);
        assert!(
            lvl > 0.5,
            "ENV {} should be active (> 0.5), got {lvl}",
            5 + i
        );
        assert!(
            t.dest_offset(ModDestination::osc_level(i)) > 0.2,
            "ENV {} should modulate Osc {} level",
            5 + i,
            i + 1
        );
        assert!(
            t.dest_offset(ModDestination::modseq_rate(4 + i)) > 0.15,
            "ModSeq{}Rate should be modulated",
            5 + i
        );
    }
}

#[test]
fn mod_matrix_256_slots_compaction_and_evaluation() {
    use jishyn_dsp::{
        ModDestination, ModMatrixSource, ModMatrixState, ModSlot, NUM_ACTIVE_SOURCES,
        NUM_MOD_DESTS, NUM_MOD_SLOTS,
    };

    let mut mat = ModMatrixState::default();
    assert_eq!(mat.slots.len(), NUM_MOD_SLOTS);
    assert_eq!(NUM_MOD_SLOTS, 256);

    // Populate > 32 routes across various destinations and high slot index 210
    for i in 0..40 {
        let src = ModMatrixSource::ALL_ACTIVE[i % NUM_ACTIVE_SOURCES];
        let dest = ModDestination::fx_bus_slot_param(i % 3, i / 3, i % 4);
        assert!(mat.assign_or_update(src, dest, 0.25).is_some());
    }
    mat.slots[210] = ModSlot {
        source: ModMatrixSource::Env8,
        destination: ModDestination::ModSeq8Rate,
        depth: 0.75,
        bipolar: true,
        enabled: true,
        bypassed: false,
        aux_source: ModMatrixSource::ModSeq7,
        curve: 0.0,
    };
    mat.rebuild_index();

    let mut src_vals = [0.0_f32; NUM_ACTIVE_SOURCES];
    src_vals[ModMatrixSource::Env8.active_index().unwrap()] = 0.8;
    src_vals[ModMatrixSource::ModSeq7.active_index().unwrap()] = 0.5;
    let mut deltas = [0.0_f32; NUM_MOD_DESTS];
    mat.evaluate_destinations(&src_vals, &mut deltas);
    let expected = (0.8 * 2.0 - 1.0) * 0.5 * 0.75;
    assert!(
        (deltas[ModDestination::ModSeq8Rate.index()] - expected).abs() < 1e-5,
        "High slot 210 must be evaluated via compacted index"
    );
}

#[test]
fn modseq_step_ratio_and_step_ms_timing() {
    use jishyn_dsp::{
        MAX_MODSEQ_STEPS, ModSeqMode, ModSeqParams, ModSeqPlayMode, ModSeqRowMode, ModSeqState,
        ModSeqStep, ModSeqSyncMode, MsegCurve,
    };

    let mut steps = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
    for (i, step) in steps.iter_mut().enumerate() {
        let lvl = i as f32 / (MAX_MODSEQ_STEPS - 1) as f32;
        step.start_level = lvl;
        step.end_level = lvl;
    }
    let mseg = MsegCurve::default();

    for (num_steps, row_mode) in [
        (16, ModSeqRowMode::Continue),
        (32, ModSeqRowMode::Continue),
        (32, ModSeqRowMode::LoopRow),
    ] {
        let mut st = ModSeqState::new();
        let params = ModSeqParams {
            mode: ModSeqMode::Performer,
            sync_mode: ModSeqSyncMode::StepRatio,
            play_mode: ModSeqPlayMode::Loop,
            num_steps,
            row_mode,
            smooth: 0.0,
            step_ratio_num: 1,
            step_ratio_den: 16,
            ..Default::default()
        };
        for _ in 0..1000 {
            st.advance_with_mseg(0.001, 120.0, &params, &steps, &mseg);
        }
        let active_len = if row_mode == ModSeqRowMode::LoopRow {
            num_steps.min(16)
        } else {
            num_steps
        };
        let step_pos = ((st.phase + 1e-5) * active_len as f32).floor() as usize;
        assert_eq!(
            step_pos, 8,
            "1/16 at 120 BPM should advance 8 steps in 1.0 s for ({num_steps}, {row_mode:?})"
        );
    }

    // 7/32 of a bar at 120 BPM = 0.4375 s per step
    let mut st_7_32 = ModSeqState::new();
    let params_7_32 = ModSeqParams {
        mode: ModSeqMode::Performer,
        sync_mode: ModSeqSyncMode::StepRatio,
        play_mode: ModSeqPlayMode::Loop,
        num_steps: 16,
        smooth: 0.0,
        step_ratio_num: 7,
        step_ratio_den: 32,
        ..Default::default()
    };
    st_7_32.advance_with_mseg(0.4376, 120.0, &params_7_32, &steps, &mseg);
    let step_7_32 = (st_7_32.phase * 16.0).floor() as usize;
    assert_eq!(
        step_7_32, 1,
        "7/32 at 120 BPM should advance 1 step in 0.4375 s"
    );

    // Step ms: 100 ms per step -> 10 steps in 1.0 s
    let norm_100ms = 100.0_f32.ln() / 2000.0_f32.ln();
    let mut st_ms = ModSeqState::new();
    let params_ms = ModSeqParams {
        mode: ModSeqMode::Performer,
        sync_mode: ModSeqSyncMode::StepMs,
        rate_norm: norm_100ms,
        play_mode: ModSeqPlayMode::Loop,
        num_steps: 16,
        smooth: 0.0,
        ..Default::default()
    };
    for _ in 0..1000 {
        st_ms.advance_with_mseg(0.001, 120.0, &params_ms, &steps, &mseg);
    }
    let step_ms_pos = ((st_ms.phase + 1e-5) * 16.0).floor() as usize;
    assert_eq!(
        step_ms_pos, 10,
        "100 ms/step should advance 10 steps in 1.0 s"
    );

    // Positive rate_mod lengthens step_ms -> fewer steps in 1.0 s
    let mut st_ms_mod = ModSeqState::new();
    let params_ms_mod = ModSeqParams {
        rate_mod: 0.25,
        ..params_ms
    };
    for _ in 0..1000 {
        st_ms_mod.advance_with_mseg(0.001, 120.0, &params_ms_mod, &steps, &mseg);
    }
    let step_ms_mod_pos = ((st_ms_mod.phase + 1e-5) * 16.0).floor() as usize;
    assert!(
        step_ms_mod_pos < 10,
        "Positive rate_mod in StepMs should slow step rate (< 10 steps), got {step_ms_mod_pos}"
    );

    // Fast StepMs boundary (1.0 ms/step) across num_steps = 8 (125 Hz) and 2 (500 Hz)
    for num_steps in [8_usize, 2] {
        let mut st_fast = ModSeqState::new();
        let params_fast = ModSeqParams {
            mode: ModSeqMode::Performer,
            sync_mode: ModSeqSyncMode::StepMs,
            rate_norm: 0.0,
            play_mode: ModSeqPlayMode::Loop,
            num_steps,
            smooth: 0.0,
            ..Default::default()
        };
        st_fast.advance_with_mseg(0.001, 120.0, &params_fast, &steps, &mseg);
        let expected_phase = 1.0 / num_steps as f32;
        assert!(
            (st_fast.phase - expected_phase).abs() < 1e-4,
            "1.0 ms/step for num_steps={num_steps} should advance phase by {expected_phase}, got {}",
            st_fast.phase
        );
    }

    // Mseg (LFO) mode parity: StepRatio and StepMs behave identically to Free
    let mut mseg_phases = [0.0_f32; 3];
    for (idx, sync_mode) in [
        ModSeqSyncMode::Free,
        ModSeqSyncMode::StepRatio,
        ModSeqSyncMode::StepMs,
    ]
    .into_iter()
    .enumerate()
    {
        let mut st_lfo = ModSeqState::new();
        let params_lfo = ModSeqParams {
            mode: ModSeqMode::Mseg,
            sync_mode,
            rate_norm: 0.5,
            play_mode: ModSeqPlayMode::Loop,
            smooth: 0.0,
            step_ratio_num: 3,
            step_ratio_den: 8,
            ..Default::default()
        };
        st_lfo.advance_with_mseg(0.1, 120.0, &params_lfo, &steps, &mseg);
        mseg_phases[idx] = st_lfo.phase;
    }
    assert!(
        (mseg_phases[0] - mseg_phases[1]).abs() < 1e-6
            && (mseg_phases[0] - mseg_phases[2]).abs() < 1e-6,
        "Mseg Free/StepRatio/StepMs phases should match: {mseg_phases:?}"
    );
}

#[test]
fn mseg_exponential_symmetry_inverse_vertical_walls_and_32_nodes() {
    use jishyn_dsp::{
        LfoPreset, MAX_MSEG_NODES, MsegCurve, MsegNode, evaluate_mseg_curve,
        evaluate_mseg_segment_t, mseg_tension_for_midpoint,
    };

    assert_eq!(MAX_MSEG_NODES, 32);

    // 1. Exact endpoints & mirror symmetry: f(u; -t) == 1 - f(1 - u; t)
    for tension in [-1.0_f32, -0.5, 0.0, 0.5, 1.0] {
        assert!((evaluate_mseg_segment_t(0.0, tension) - 0.0).abs() < 1e-6);
        assert!((evaluate_mseg_segment_t(1.0, tension) - 1.0).abs() < 1e-6);
        for k in 0..=20 {
            let u = k as f32 / 20.0;
            let f_neg = evaluate_mseg_segment_t(u, -tension);
            let f_pos_mirror = 1.0 - evaluate_mseg_segment_t(1.0 - u, tension);
            assert!(
                (f_neg - f_pos_mirror).abs() < 1e-5,
                "Symmetry mismatch at u={u}, tension={tension}: {f_neg} vs {f_pos_mirror}"
            );
        }
    }

    // 2. Analytical midpoint inverse roundtrip & extreme clamps
    for m in [0.01_f32, 0.15, 0.5, 0.85, 0.99] {
        let t = mseg_tension_for_midpoint(m);
        let actual = evaluate_mseg_segment_t(0.5, t);
        assert!(
            (actual - m).abs() < 1e-4,
            "Midpoint inverse roundtrip failed for m={m}: t={t}, actual={actual}"
        );
    }
    assert_eq!(mseg_tension_for_midpoint(0.0), 1.0);
    assert_eq!(mseg_tension_for_midpoint(1.0), -1.0);

    // 3. Sine preset quarter-wave accuracy (0.5 ± 0.5 * sin(pi/4))
    let sine = LfoPreset::Sine.to_mseg();
    assert!((evaluate_mseg_curve(&sine, 0.125) - 0.853_55).abs() < 2e-3);
    assert!((evaluate_mseg_curve(&sine, 0.625) - 0.146_45).abs() < 2e-3);

    // 4. Zero-width vertical walls (interior, leading x=0, trailing x=1)
    let mut wall_mid = MsegCurve {
        nodes: [MsegNode::default(); MAX_MSEG_NODES],
        num_nodes: 4,
    };
    wall_mid.nodes[0] = MsegNode {
        time_x: 0.0,
        level_y: 0.0,
        tension: 0.0,
    };
    wall_mid.nodes[1] = MsegNode {
        time_x: 0.5,
        level_y: 1.0,
        tension: 0.0,
    };
    wall_mid.nodes[2] = MsegNode {
        time_x: 0.5,
        level_y: 0.0,
        tension: 0.0,
    };
    wall_mid.nodes[3] = MsegNode {
        time_x: 1.0,
        level_y: 0.0,
        tension: 0.0,
    };
    assert!(evaluate_mseg_curve(&wall_mid, 0.499) > 0.99);
    assert!((evaluate_mseg_curve(&wall_mid, 0.5) - 0.0).abs() < 1e-6);

    let mut wall_start = MsegCurve {
        nodes: [MsegNode::default(); MAX_MSEG_NODES],
        num_nodes: 3,
    };
    wall_start.nodes[0] = MsegNode {
        time_x: 0.0,
        level_y: 0.0,
        tension: 0.0,
    };
    wall_start.nodes[1] = MsegNode {
        time_x: 0.0,
        level_y: 1.0,
        tension: 0.0,
    };
    wall_start.nodes[2] = MsegNode {
        time_x: 1.0,
        level_y: 0.0,
        tension: 0.0,
    };
    assert!((evaluate_mseg_curve(&wall_start, 0.0) - 1.0).abs() < 1e-6);

    let mut wall_end = MsegCurve {
        nodes: [MsegNode::default(); MAX_MSEG_NODES],
        num_nodes: 3,
    };
    wall_end.nodes[0] = MsegNode {
        time_x: 0.0,
        level_y: 0.0,
        tension: 0.0,
    };
    wall_end.nodes[1] = MsegNode {
        time_x: 1.0,
        level_y: 1.0,
        tension: 0.0,
    };
    wall_end.nodes[2] = MsegNode {
        time_x: 1.0,
        level_y: 0.0,
        tension: 0.0,
    };
    assert!(evaluate_mseg_curve(&wall_end, 0.999) > 0.99);
    assert!((evaluate_mseg_curve(&wall_end, 1.0) - 0.0).abs() < 1e-6);

    // 5. 32-node curve evaluation & legacy 16-node JSON deserialization
    let mut curve_32 = MsegCurve {
        nodes: [MsegNode::default(); MAX_MSEG_NODES],
        num_nodes: 32,
    };
    for (i, node) in curve_32.nodes.iter_mut().enumerate() {
        *node = MsegNode {
            time_x: i as f32 / 31.0,
            level_y: if i % 2 == 0 { 0.2 } else { 0.8 },
            tension: 0.0,
        };
    }
    assert!((evaluate_mseg_curve(&curve_32, 0.0) - 0.2).abs() < 1e-6);
    assert!((evaluate_mseg_curve(&curve_32, 1.0) - 0.8).abs() < 1e-6);

    // 6. OneShot MSEG with trailing vertical wall at x=1.0 settles at nodes[n-1].level_y
    let mut st_oneshot = jishyn_dsp::ModSeqState::new();
    let p_oneshot = jishyn_dsp::ModSeqParams {
        mode: jishyn_dsp::ModSeqMode::Mseg,
        sync_mode: jishyn_dsp::ModSeqSyncMode::Free,
        rate_norm: 0.5,
        play_mode: jishyn_dsp::ModSeqPlayMode::OneShot,
        smooth: 0.0,
        ..Default::default()
    };
    let dummy_steps = [jishyn_dsp::ModSeqStep::default(); jishyn_dsp::MAX_MODSEQ_STEPS];
    let settled = st_oneshot.advance_with_mseg(2.0, 120.0, &p_oneshot, &dummy_steps, &wall_end);
    assert!(st_oneshot.completed);
    assert_eq!(st_oneshot.display_phase, 1.0);
    assert!(
        settled.abs() < 1e-5,
        "Completed OneShot trailing wall should settle at 0.0, got {settled}"
    );
}

#[test]
fn osc_waveshaper_modes_bypass_continuity_and_pre_mod_fm_rm() {
    use jishyn_dsp::{
        EngineMode, FactoryWavetable, OscParams, OscillatorState, SynthEngine, SynthParams,
        WarpMode, WavetableBank,
    };

    let bank = WavetableBank::new();
    let wt_shapes = bank.factory_table(FactoryWavetable::BasicShapes);
    let sr = 48_000.0_f32;
    let shape_modes = [
        WarpMode::SoftClip,
        WarpMode::HardClip,
        WarpMode::Tube,
        WarpMode::Diode,
        WarpMode::LinearFold,
        WarpMode::SineFold,
        WarpMode::Bitcrush,
    ];

    // 1. All 7 Shape modes produce finite, bounded output in Hq & Vintage2007 and bypass cleanly at 0%.
    for engine_mode in [EngineMode::Hq, EngineMode::Vintage2007] {
        for &mode in &shape_modes {
            let mut osc_dry = OscillatorState::new();
            let mut osc_zero = OscillatorState::new();
            let mut osc_wet = OscillatorState::new();

            let p_dry = OscParams {
                enabled: true,
                wt_pos: 0.25, // sine
                level: 1.0,
                ..Default::default()
            };
            let p_zero = OscParams {
                warp1_mode: mode,
                warp1_amount: 0.0,
                ..p_dry
            };
            let p_wet = OscParams {
                warp1_mode: mode,
                warp1_amount: 0.75,
                ..p_dry
            };

            let mut diff_wet = 0.0_f32;
            for _ in 0..256 {
                let (r_dry, l_dry, _) = osc_dry.process_sample(
                    0,
                    &p_dry,
                    wt_shapes,
                    220.0,
                    sr,
                    engine_mode,
                    [0.0; 2],
                    [false; 2],
                );
                let (r_zero, l_zero, _) = osc_zero.process_sample(
                    0,
                    &p_zero,
                    wt_shapes,
                    220.0,
                    sr,
                    engine_mode,
                    [0.0; 2],
                    [false; 2],
                );
                let (r_wet, l_wet, _) = osc_wet.process_sample(
                    0,
                    &p_wet,
                    wt_shapes,
                    220.0,
                    sr,
                    engine_mode,
                    [0.0; 2],
                    [false; 2],
                );
                assert!(r_wet.is_finite() && l_wet.is_finite());
                assert!(r_wet.abs() <= 1.6 && l_wet.abs() <= 1.6);
                assert!((r_dry - r_zero).abs() < 1e-6 && (l_dry - l_zero).abs() < 1e-6);
                diff_wet += (r_wet - r_dry).abs();
            }
            assert!(
                diff_wet > 1.0,
                "Expected {mode:?} ({engine_mode:?}) to alter waveform"
            );
        }
    }

    // 2. Pre-output / pre-mod: folding OSC 1 with level = 0.0 alters OSC 2 when OSC 2 uses Fm1 / Rm1.
    for mod_mode in [WarpMode::Fm1, WarpMode::Rm1] {
        let run_osc2 = |fold_amt: f32| -> Vec<f32> {
            let mut eng = SynthEngine::new(sr);
            let mut p = SynthParams::default();
            p.engine_mode = EngineMode::Hq;
            p.amp_attack_s = 0.001;
            p.oscs[0].enabled = true;
            p.oscs[0].wt_pos = 0.25; // sine
            p.oscs[0].level = 0.0;
            p.oscs[0].warp1_mode = WarpMode::LinearFold;
            p.oscs[0].warp1_amount = fold_amt;
            p.oscs[1].enabled = true;
            p.oscs[1].wt_pos = 0.25; // sine
            p.oscs[1].level = 0.8;
            p.oscs[1].warp1_mode = mod_mode;
            p.oscs[1].warp1_amount = 0.65;
            eng.note_on(0, 60, 1.0, None, &p);
            (0..256).map(|_| eng.process_sample(&p, &bank).0).collect()
        };

        let unshaped = run_osc2(0.0);
        let folded = run_osc2(0.85);
        let delta: f32 = unshaped
            .iter()
            .zip(&folded)
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(
            delta > 1.0,
            "Expected pre-mod LinearFold on muted OSC 1 to alter OSC 2 via {mod_mode:?}, delta={delta}"
        );
    }

    // 3. Serial WARP1 -> WARP2 ordering: (LinearFold -> Rm1) != (Rm1 -> LinearFold), and Tube -> LinearFold stacks.
    let eval_serial = |w1: WarpMode, a1: f32, w2: WarpMode, a2: f32| -> f32 {
        let mut osc = OscillatorState::new();
        let p = OscParams {
            enabled: true,
            wt_pos: 0.25,
            warp1_mode: w1,
            warp1_amount: a1,
            warp2_mode: w2,
            warp2_amount: a2,
            level: 1.0,
            ..Default::default()
        };
        let mut acc = 0.0_f32;
        for i in 0..128 {
            let mod_sig = (i as f32 * 0.13).sin();
            let (raw, _, _) = osc.process_sample(
                0,
                &p,
                wt_shapes,
                220.0,
                sr,
                EngineMode::Hq,
                [mod_sig, mod_sig],
                [false, false],
            );
            acc += raw.abs();
        }
        acc
    };
    let fold_then_rm = eval_serial(WarpMode::LinearFold, 0.8, WarpMode::Rm1, 0.7);
    let rm_then_fold = eval_serial(WarpMode::Rm1, 0.7, WarpMode::LinearFold, 0.8);
    assert!(
        (fold_then_rm - rm_then_fold).abs() > 0.5,
        "Expected WARP1->WARP2 serial order to differ: {fold_then_rm} vs {rm_then_fold}"
    );
    let single_tube = eval_serial(WarpMode::Tube, 0.6, WarpMode::None, 0.0);
    let tube_then_fold = eval_serial(WarpMode::Tube, 0.6, WarpMode::LinearFold, 0.7);
    assert!((single_tube - tube_then_fold).abs() > 0.5);

    // 4. First-sample continuity at non-zero phase_offset + mid-note mode switch produces no spike or NaN.
    let mut osc_cont = OscillatorState::new();
    let mut p_cont = OscParams {
        enabled: true,
        wt_pos: 0.25,
        phase_offset: 0.25,
        warp1_mode: WarpMode::LinearFold,
        warp1_amount: 0.8,
        level: 1.0,
        ..Default::default()
    };
    let (first_raw, _, _) = osc_cont.process_sample(
        0,
        &p_cont,
        wt_shapes,
        440.0,
        sr,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    assert!(first_raw.is_finite() && first_raw.abs() <= 1.05);
    p_cont.warp1_mode = WarpMode::Diode;
    let (switched_raw, _, _) = osc_cont.process_sample(
        0,
        &p_cont,
        wt_shapes,
        440.0,
        sr,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    assert!(switched_raw.is_finite() && switched_raw.abs() <= 1.05);

    // 5. Per-unison independence: Unison = 2 with detune shapes each voice independently.
    let mut osc_uni = OscillatorState::new();
    let p_uni = OscParams {
        enabled: true,
        wt_pos: 0.25,
        unison: 2,
        detune: 0.6,
        spread: 1.0,
        warp1_mode: WarpMode::LinearFold,
        warp1_amount: 0.7,
        level: 1.0,
        ..Default::default()
    };
    let mut uni_energy = 0.0_f32;
    for _ in 0..128 {
        let (_, l, r) = osc_uni.process_sample(
            0,
            &p_uni,
            wt_shapes,
            220.0,
            sr,
            EngineMode::Hq,
            [0.0; 2],
            [false; 2],
        );
        assert!(l.is_finite() && r.is_finite());
        uni_energy += (l - r).abs();
    }
    assert!(
        uni_energy > 0.1,
        "Expected detuned stereo unison spread after per-voice shaping"
    );
}

#[test]
fn osc_waveshaper_hq_adaa_reduces_high_freq_aliasing() {
    use jishyn_dsp::{
        EngineMode, FactoryWavetable, OscParams, OscillatorState, WarpMode, WavetableBank,
    };

    let bank = WavetableBank::new();
    let wt = bank.factory_table(FactoryWavetable::BasicShapes);
    let sr = 48_000.0_f32;
    let f0 = 3_977.0_f32; // high-frequency sine so harmonics fold above Nyquist

    let measure_step_rms = |mode: WarpMode, engine_mode: EngineMode| -> f32 {
        let mut osc = OscillatorState::new();
        let p = OscParams {
            enabled: true,
            wt_pos: 0.25, // sine
            warp1_mode: mode,
            warp1_amount: 0.85,
            level: 1.0,
            ..Default::default()
        };
        // High-frequency derivative proxy (2nd difference energy) highlights aliased HF jitter.
        let mut prev2 = 0.0_f32;
        let mut prev1 = 0.0_f32;
        let mut acc = 0.0_f64;
        let n = 1024;
        for i in 0..n {
            let (x, _, _) =
                osc.process_sample(0, &p, wt, f0, sr, engine_mode, [0.0; 2], [false; 2]);
            if i >= 16 {
                let d2 = x - 2.0 * prev1 + prev2;
                acc += (d2 * d2) as f64;
            }
            prev2 = prev1;
            prev1 = x;
        }
        (acc / (n - 16) as f64).sqrt() as f32
    };

    for mode in [
        WarpMode::SoftClip,
        WarpMode::HardClip,
        WarpMode::LinearFold,
        WarpMode::SineFold,
    ] {
        let hf_hq = measure_step_rms(mode, EngineMode::Hq);
        let hf_v2007 = measure_step_rms(mode, EngineMode::Vintage2007);
        assert!(
            hf_hq < hf_v2007,
            "Expected Hq ADAA to reduce high-frequency aliasing vs Vintage2007 for {mode:?}: hq={hf_hq} vs v2007={hf_v2007}"
        );
    }
}

#[test]
fn osc_bitcrush_sample_rate_invariant_and_shaper_state_resets() {
    use jishyn_dsp::{
        EngineMode, FactoryWavetable, OscParams, OscillatorState, WarpMode, WavetableBank,
    };

    let bank = WavetableBank::new();
    let wt = bank.factory_table(FactoryWavetable::BasicShapes);

    // 1. Bitcrush sample-rate invariance: 100 ms at 48 kHz vs 96 kHz yields matching S&H transitions.
    let count_transitions = |sr: f32| -> usize {
        let mut osc = OscillatorState::new();
        let p = OscParams {
            enabled: true,
            wt_pos: 0.25, // sine
            warp1_mode: WarpMode::Bitcrush,
            warp1_amount: 1.0,
            level: 1.0,
            ..Default::default()
        };
        let n = (sr * 0.1).round() as usize;
        let mut prev = 0.0_f32;
        let mut transitions = 0usize;
        for i in 0..n {
            let (x, _, _) =
                osc.process_sample(0, &p, wt, 220.0, sr, EngineMode::Hq, [0.0; 2], [false; 2]);
            if i > 0 && (x - prev).abs() > 1e-6 {
                transitions += 1;
            }
            prev = x;
        }
        transitions
    };
    let t48 = count_transitions(48_000.0);
    let t96 = count_transitions(96_000.0);
    assert!(
        t48.abs_diff(t96) <= 2,
        "Expected Bitcrush S&H transition count to be sample-rate invariant: 48k={t48} vs 96k={t96}"
    );

    // 2. 0% bypass and Hq -> Vintage2007 -> Hq reset stale Bitcrush/ADAA state cleanly.
    let mut osc = OscillatorState::new();
    let mut p = OscParams {
        enabled: true,
        wt_pos: 0.25,
        phase_offset: 0.25,
        warp1_mode: WarpMode::Bitcrush,
        warp1_amount: 1.0,
        level: 1.0,
        ..Default::default()
    };
    let _ = osc.process_sample(
        0,
        &p,
        wt,
        220.0,
        48_000.0,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    // Drop to 0% bypass -> must reset crush_phase[0] = 1.0 and crush_hold[0] = 0.0
    p.warp1_amount = 0.0;
    let _ = osc.process_sample(
        0,
        &p,
        wt,
        220.0,
        48_000.0,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    // Jump back to 100%: sample 0 must immediately capture fresh input, not stale hold
    p.warp1_amount = 1.0;
    let (fresh, _, _) = osc.process_sample(
        0,
        &p,
        wt,
        220.0,
        48_000.0,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    assert!(fresh.is_finite() && fresh.abs() > 0.1);

    // 3. on_note_on(retrig = false) clears shaper state so a reused voice doesn't leak prior note.
    let mut rng = 0x1234_5678_u32;
    let mut osc_a = OscillatorState::new();
    let p_fold = OscParams {
        enabled: true,
        wt_pos: 0.25,
        warp1_mode: WarpMode::LinearFold,
        warp1_amount: 0.85,
        level: 1.0,
        ..Default::default()
    };
    for _ in 0..32 {
        let _ = osc_a.process_sample(
            0,
            &p_fold,
            wt,
            220.0,
            48_000.0,
            EngineMode::Hq,
            [0.0; 2],
            [false; 2],
        );
    }
    osc_a.on_note_on(false, false, &mut rng);
    let mut osc_b = OscillatorState::new();
    osc_b.phases = osc_a.phases;
    let (ra, _, _) = osc_a.process_sample(
        0,
        &p_fold,
        wt,
        220.0,
        48_000.0,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    let (rb, _, _) = osc_b.process_sample(
        0,
        &p_fold,
        wt,
        220.0,
        48_000.0,
        EngineMode::Hq,
        [0.0; 2],
        [false; 2],
    );
    assert!(
        (ra - rb).abs() < 1e-6,
        "Expected on_note_on(retrig = false) to start with clean shaper state: {ra} vs {rb}"
    );
}

#[test]
fn issue_68_global_defaults_and_limiter_clipper_dc_block_and_calibration() {
    use jishyn_dsp::fx::dynamics::JSatClipperStereo;
    use jishyn_dsp::fx::limiter::{LimiterStereo, limiter_ceil_db, limiter_lookahead_ms};
    use jishyn_dsp::{FxSlotParams, FxType};

    // 1. Global DC blocker & safety limiter off by default
    let sp = SynthParams::default();
    assert!(
        !sp.dc_blocker,
        "SynthParams::default().dc_blocker must be false"
    );
    assert!(
        !sp.master_limiter,
        "SynthParams::default().master_limiter must be false"
    );

    // 2. Limiter & Clipper default calibrations
    let lim_defs = FxSlotParams::default_params_for_type(FxType::Limiter);
    assert!((limiter_ceil_db(lim_defs[1]) - 0.0).abs() < 1e-5);
    assert!((limiter_lookahead_ms(lim_defs[2]) - 0.3).abs() < 1e-4);

    let clip_defs = FxSlotParams::default_params_for_type(FxType::JSatClipper);
    let clip_ceil_db = -18.0 + clip_defs[1] * 18.0;
    assert!((clip_ceil_db - 0.0).abs() < 1e-5);

    let slot_def = FxSlotParams::default();
    assert!(slot_def.limiter_dc_block);
    assert!(slot_def.clipper_dc_block);

    // 3. LimiterStereo pre-processing DC blocker removes DC while preserving ceiling
    let sr = 48_000.0;
    let p_lim = [0.5, 0.75, 0.10, 1.0]; // +12 dB gain, -4.5 dB ceil
    let eq_lim = FxSlotParams::default_eq_params_for_type(FxType::Limiter);
    let ceil_lin = 10.0_f32.powf(limiter_ceil_db(p_lim[1]) * 0.05);

    let mut lim_dc_on = LimiterStereo::new(sr);
    let mut lim_dc_off = LimiterStereo::new(sr);
    let mut sum_on = 0.0_f32;
    let mut sum_off = 0.0_f32;
    let settle = 24_000;
    let measure = 4_000;
    for n in 0..(settle + measure) {
        let x = 0.5 + 0.15 * (2.0 * std::f32::consts::PI * 220.0 * n as f32 / sr).sin();
        let (on_l, on_r, _) = lim_dc_on.process(x, x, p_lim, eq_lim, false, true);
        let (off_l, _off_r, _) = lim_dc_off.process(x, x, p_lim, eq_lim, false, false);
        assert!(on_l.abs() <= ceil_lin + 1e-4 && on_r.abs() <= ceil_lin + 1e-4);
        if n >= settle {
            sum_on += on_l;
            sum_off += off_l;
        }
    }
    let mean_on = (sum_on / measure as f32).abs();
    let mean_off = (sum_off / measure as f32).abs();
    assert!(
        mean_on < 0.01,
        "Expected Limiter DC blocker to remove DC offset, got mean={mean_on}"
    );
    assert!(
        mean_off > 0.1,
        "Expected Limiter with dc_block=false to pass DC offset, got mean={mean_off}"
    );

    // 4. JSatClipperStereo pre-processing DC blocker removes DC while preserving PCM ceiling
    let p_clip = [0.5, 0.75, 0.0, 1.0]; // +12 dB drive, -4.5 dB ceil
    let clip_ceil_lin = 10.0_f32.powf((-18.0 + p_clip[1] * 18.0) * 0.05);
    let mut clip_dc_on = JSatClipperStereo::new(sr);
    let mut clip_dc_off = JSatClipperStereo::new(sr);
    let mut c_sum_on = 0.0_f32;
    let mut c_sum_off = 0.0_f32;
    for n in 0..(settle + measure) {
        let x = 0.5 + 0.15 * (2.0 * std::f32::consts::PI * 220.0 * n as f32 / sr).sin();
        let (on_l, on_r, _) = clip_dc_on.process(x, x, p_clip, true, true);
        let (off_l, _off_r, _) = clip_dc_off.process(x, x, p_clip, true, false);
        assert!(on_l.abs() <= clip_ceil_lin + 1e-5 && on_r.abs() <= clip_ceil_lin + 1e-5);
        if n >= settle {
            c_sum_on += on_l;
            c_sum_off += off_l;
        }
    }
    let c_mean_on = (c_sum_on / measure as f32).abs();
    let c_mean_off = (c_sum_off / measure as f32).abs();
    assert!(
        c_mean_on < 0.01,
        "Expected Clipper DC blocker to remove DC offset, got mean={c_mean_on}"
    );
    assert!(
        c_mean_off > 0.1,
        "Expected Clipper with dc_block=false to pass DC offset, got mean={c_mean_off}"
    );

    // 5. Idle sleep must not freeze DcBlocker state: after DC-biased signal stops and runs
    //    through silence, waking up with a small 0.01 input must not emit a stale DC thump.
    let mut lim_wake = LimiterStereo::new(sr);
    let mut clip_wake = JSatClipperStereo::new(sr);
    let p_unity = [0.0, 1.0, 0.0, 1.0]; // 0 dB gain/drive, 0 dB ceil, 0 ms lookahead, 100% mix
    for _ in 0..24_000 {
        let _ = lim_wake.process(0.5, 0.5, p_unity, eq_lim, false, true);
        let _ = clip_wake.process(0.5, 0.5, p_unity, true, true);
    }
    // Run enough silence for the ~2.5 Hz DC blocker tail to settle (2 s = 96,000 samples)
    // plus past idle thresholds (128 / 768).
    for _ in 0..96_000 {
        let _ = lim_wake.process(0.0, 0.0, p_unity, eq_lim, false, true);
        let _ = clip_wake.process(0.0, 0.0, p_unity, true, true);
    }
    let (lim_w_l, lim_w_r, _) = lim_wake.process(0.01, 0.01, p_unity, eq_lim, false, true);
    let (clip_w_l, clip_w_r, _) = clip_wake.process(0.01, 0.01, p_unity, true, true);
    assert!(
        lim_w_l.abs() < 0.02 && lim_w_r.abs() < 0.02,
        "Limiter emitted stale DC thump on wakeup: l={lim_w_l}, r={lim_w_r}"
    );
    assert!(
        clip_w_l.abs() < 0.02 && clip_w_r.abs() < 0.02,
        "Clipper emitted stale DC thump on wakeup: l={clip_w_l}, r={clip_w_r}"
    );
}

#[test]
fn fx_reverb_rt60_size_invariance_tank_and_freeze_infinite_hold() {
    use jishyn_dsp::fx::modulation::ReverbStereo;
    use jishyn_dsp::{reverb_decay_secs, reverb_decay_secs_to_norm};

    let sr = 48_000.0_f32;
    // 1. RT60 mapping roundtrip
    for s in [0.1_f32, 0.25, 1.0, 2.45, 10.0, 60.0] {
        let n = reverb_decay_secs_to_norm(s);
        let rt = reverb_decay_secs(n);
        assert!(
            (rt - s).abs() < 1e-3,
            "RT60 roundtrip mismatch for {s}: {rt}"
        );
    }

    // 2. Short RT60 (200 ms) decays much faster than long RT60 (5.0 s), and SIZE=0.2 vs SIZE=0.9
    //    preserves similar RT60 decay envelope.
    let measure_tail_rms = |rt60_s: f32, size_norm: f32| -> f32 {
        let mut rev = ReverbStereo::new(sr);
        let p = [reverb_decay_secs_to_norm(rt60_s), size_norm, 0.0, 1.0];
        let eq = [0.0, 1.0, 0.0, 0.5];
        let tank = [0.65, 0.0, 0.0, 1.0];
        for n in 0..2400 {
            let x = if n < 48 { 0.8 } else { 0.0 };
            let _ = rev.process(x, x, p, eq, tank, false);
        }
        let mut sum_sq = 0.0_f64;
        // Measure energy around t = 0.5 s .. 0.6 s
        for _ in 0..21_600 {
            let _ = rev.process(0.0, 0.0, p, eq, tank, false);
        }
        for _ in 0..4800 {
            let (l, r, _) = rev.process(0.0, 0.0, p, eq, tank, false);
            assert!(l.is_finite() && r.is_finite());
            sum_sq += (l as f64) * (l as f64) + (r as f64) * (r as f64);
        }
        (sum_sq / 9600.0).sqrt() as f32
    };

    let rms_short = measure_tail_rms(0.2, 0.55);
    let rms_long_small = measure_tail_rms(5.0, 0.20);
    let rms_long_large = measure_tail_rms(5.0, 0.90);
    assert!(
        rms_long_small > rms_short * 20.0 && rms_long_large > rms_short * 20.0,
        "Expected 5.0s RT60 tail to vastly exceed 200ms tail: short={rms_short}, long_s={rms_long_small}, long_l={rms_long_large}"
    );
    let size_ratio =
        (rms_long_small / rms_long_large.max(1e-9)).max(rms_long_large / rms_long_small.max(1e-9));
    assert!(
        size_ratio < 3.0,
        "Expected SIZE change to preserve RT60 decay within 3x: small={rms_long_small}, large={rms_long_large}"
    );

    // 3. FREEZE holds tail indefinitely without decaying or sleeping, even with 0 input.
    let mut rev = ReverbStereo::new(sr);
    let p = [reverb_decay_secs_to_norm(0.3), 0.55, 0.5, 1.0];
    let eq = [0.24, 1.0, 0.0, 0.5];
    let tank = [0.65, 0.0, 0.25, 0.72];
    for n in 0..2400 {
        let x = if n < 1200 {
            0.5 * (2.0 * std::f32::consts::PI * 440.0 * n as f32 / sr).sin()
        } else {
            0.0
        };
        let _ = rev.process(x, x, p, eq, tank, false);
    }
    let mut rms_early = 0.0_f64;
    for _ in 0..4800 {
        let (l, r, _) = rev.process(0.0, 0.0, p, eq, tank, true);
        rms_early += (l as f64) * (l as f64) + (r as f64) * (r as f64);
    }
    // Run 2.5 seconds of silence (past normal idle-sleep thresholds) with freeze = true
    for _ in 0..120_000 {
        let (l, r, _) = rev.process(0.0, 0.0, p, eq, tank, true);
        assert!(l.is_finite() && r.is_finite());
    }
    let mut rms_late = 0.0_f64;
    for _ in 0..4800 {
        let (l, r, _) = rev.process(0.0, 0.0, p, eq, tank, true);
        rms_late += (l as f64) * (l as f64) + (r as f64) * (r as f64);
    }
    rms_early = (rms_early / 9600.0).sqrt();
    rms_late = (rms_late / 9600.0).sqrt();
    assert!(
        rms_early > 0.01 && (rms_late / rms_early) > 0.85,
        "Expected FREEZE to sustain tail indefinitely: early={rms_early}, late={rms_late}"
    );

    // 4. Sample-rate invariance: 44.1 kHz vs 96 kHz at max SIZE (1.0) + MOD (1.0)
    let measure_tail_at_sr =
        |test_sr: f32, tank: [f32; 4], damp_master: f32, freq_hz: f32| -> f32 {
            let mut r = ReverbStereo::new(test_sr);
            let p_sr = [reverb_decay_secs_to_norm(3.0), 1.0, damp_master, 1.0];
            let eq_sr = [0.0, 1.0, 0.0, 0.5];
            let burst = (test_sr * 0.05) as usize;
            for n in 0..burst {
                let x = 0.5 * (2.0 * std::f32::consts::PI * freq_hz * n as f32 / test_sr).sin();
                let (l, r_out, _) = r.process(x, x, p_sr, eq_sr, tank, false);
                assert!(l.is_finite() && r_out.is_finite());
            }
            let skip = (test_sr * 0.45) as usize;
            for _ in 0..skip {
                let _ = r.process(0.0, 0.0, p_sr, eq_sr, tank, false);
            }
            let win = (test_sr * 0.10) as usize;
            let mut sum_sq = 0.0_f64;
            for _ in 0..win {
                let (l, r_out, _) = r.process(0.0, 0.0, p_sr, eq_sr, tank, false);
                assert!(l.is_finite() && r_out.is_finite());
                sum_sq += (l as f64) * (l as f64) + (r_out as f64) * (r_out as f64);
            }
            (sum_sq / (win as f64 * 2.0)).sqrt() as f32
        };
    let rms_44k = measure_tail_at_sr(44_100.0, [0.65, 1.0, 0.0, 1.0], 0.0, 440.0);
    let rms_96k = measure_tail_at_sr(96_000.0, [0.65, 1.0, 0.0, 1.0], 0.0, 440.0);
    let sr_ratio = (rms_44k / rms_96k.max(1e-9)).max(rms_96k / rms_44k.max(1e-9));
    assert!(
        sr_ratio < 2.5,
        "Expected RT60 decay to stay consistent between 44.1 kHz and 96 kHz: 44k={rms_44k}, 96k={rms_96k}"
    );

    // 5. TANK LO DAMP attenuates low-frequency tail (80 Hz) & HI DAMP attenuates high-frequency tail (6 kHz)
    let lo_clean = measure_tail_at_sr(sr, [0.65, 0.0, 0.0, 1.0], 0.0, 80.0);
    let lo_damped = measure_tail_at_sr(sr, [0.65, 0.0, 1.0, 1.0], 0.0, 80.0);
    assert!(
        lo_damped < lo_clean * 0.5,
        "Expected LO DAMP=100% to attenuate 80 Hz tail: clean={lo_clean}, damped={lo_damped}"
    );

    let hi_bright = measure_tail_at_sr(sr, [0.65, 0.0, 0.0, 1.0], 1.0, 6_000.0);
    let hi_damped = measure_tail_at_sr(sr, [0.65, 0.0, 0.0, 0.0], 1.0, 6_000.0);
    assert!(
        hi_damped < hi_bright * 0.5,
        "Expected HI DAMP=500 Hz (with DAMP=100%) to attenuate 6 kHz tail: bright={hi_bright}, damped={hi_damped}"
    );
}

#[test]
fn fx_scope_accum_uniform_speed_and_peak_hold() {
    use jishyn_dsp::{FX_SCOPE_HZ, FX_SCOPE_LEN, FxScopeAccum, FxScopeRing};

    assert!((FX_SCOPE_HZ - 50.0).abs() < 1e-6);
    let window_secs = FX_SCOPE_LEN as f32 / FX_SCOPE_HZ;
    assert!((window_secs - 5.12).abs() < 1e-5);

    assert_eq!(FxScopeAccum::calc_samples_per_col(44_100.0), 882);
    assert_eq!(FxScopeAccum::calc_samples_per_col(48_000.0), 960);
    assert_eq!(FxScopeAccum::calc_samples_per_col(96_000.0), 1_920);
    assert_eq!(FxScopeAccum::calc_samples_per_col(192_000.0), 3_840);

    // Verify peak-hold captures a 1-sample transient anywhere inside the 960-sample 48 kHz column
    // and pushes exactly once at sample 960 (not before).
    let mut accum = FxScopeAccum::new(48_000.0);
    assert_eq!(accum.samples_per_col(), 960);
    let ring = FxScopeRing::new();
    let mut pre = [0.0_f32; FX_SCOPE_LEN];
    let mut post = [0.0_f32; FX_SCOPE_LEN];

    for i in 0..959 {
        let s = if i == 123 { 0.95 } else { 0.0 };
        let out = if i == 123 { 0.72 } else { 0.0 };
        let act = if i == 123 { 0.40 } else { 0.0 };
        accum.push_stereo(s, -s * 0.5, out, out * 0.5, act, &ring);
    }
    let act_before = ring.read_snapshot(&mut pre, &mut post);
    assert_eq!(act_before, 0.0);
    assert!(pre.iter().all(|&v| v == 0.0));

    // 960th sample triggers the column push with held peaks.
    accum.push_stereo(0.0, 0.0, 0.0, 0.0, 0.0, &ring);
    let act_after = ring.read_snapshot(&mut pre, &mut post);
    assert!((act_after - 0.40).abs() < 1e-6);
    assert!((pre[FX_SCOPE_LEN - 1] - 0.95).abs() < 1e-6);
    assert!((post[FX_SCOPE_LEN - 1] - 0.72).abs() < 1e-6);

    // Next 960 silent samples push a zeroed column (old peaks did not leak).
    for _ in 0..960 {
        accum.push_stereo(0.0, 0.0, 0.0, 0.0, 0.0, &ring);
    }
    let act_next = ring.read_snapshot(&mut pre, &mut post);
    assert_eq!(act_next, 0.0);
    assert_eq!(pre[FX_SCOPE_LEN - 1], 0.0);
    assert_eq!(post[FX_SCOPE_LEN - 1], 0.0);
    assert!((pre[FX_SCOPE_LEN - 2] - 0.95).abs() < 1e-6);
}

#[test]
fn adsr_preview_points_hit_exact_segment_endpoints() {
    use jishyn_dsp::{ADSR_PREVIEW_POINTS, AdsrParams, sample_adsr_preview_points};

    let cases = [
        (0.001_f32, 0.002_f32, 0.65_f32, 8.0_f32),
        (0.001, 0.02, 0.65, 2.0),
        (0.005, 0.25, 0.70, 1.5),
        (5.0, 5.0, 0.0, 8.0),
        (0.001, 0.002, 1.0, 0.002),
    ];

    for (attack_s, decay_s, sustain, release_s) in cases {
        let p = AdsrParams {
            attack_s,
            decay_s,
            sustain,
            release_s,
        };
        let pts = sample_adsr_preview_points(&p);
        assert_eq!(pts.len(), ADSR_PREVIEW_POINTS);
        assert_eq!(pts[0], (0.0, 0.0));
        assert!((pts[24].1 - 1.0).abs() < 1e-6, "missed 1.0 peak for {p:?}");
        assert!(
            (pts[56].1 - sustain).abs() < 1e-6,
            "missed sustain start for {p:?}"
        );
        assert!(
            (pts[57].1 - sustain).abs() < 1e-6,
            "missed sustain end for {p:?}"
        );
        assert_eq!(pts[89], (1.0, 0.0));

        for w in pts.windows(2) {
            assert!(w[0].0.is_finite() && w[0].1.is_finite());
            assert!(w[1].0.is_finite() && w[1].1.is_finite());
            assert!(w[0].0 >= 0.0 && w[1].0 <= 1.0);
            assert!(w[0].1 >= 0.0 && w[0].1 <= 1.0);
            assert!(w[1].1 >= 0.0 && w[1].1 <= 1.0);
            assert!(w[1].0 >= w[0].0, "t_norm not monotonic for {p:?}");
        }

        // Per-segment amplitude monotonicity
        for w in pts[0..=24].windows(2) {
            assert!(w[1].1 >= w[0].1 - 1e-6, "attack not non-decreasing");
        }
        for w in pts[24..=56].windows(2) {
            assert!(w[1].1 <= w[0].1 + 1e-6, "decay not non-increasing");
        }
        for w in pts[57..=89].windows(2) {
            assert!(w[1].1 <= w[0].1 + 1e-6, "release not non-increasing");
        }
    }
}

#[test]
fn adsr_dsp_and_preview_curve_parity() {
    use jishyn_dsp::{AdsrParams, evaluate_adsr_preview};

    let sr = 48_000.0_f32;
    let p = AdsrParams {
        attack_s: 0.05,
        decay_s: 0.20,
        sustain: 0.40,
        release_s: 0.30,
    };
    let hold = 0.25 * (p.attack_s + p.decay_s + p.release_s).clamp(0.05, 1.0);
    let total = p.attack_s + p.decay_s + hold + p.release_s;

    let mut env = AmpAdsr::new();
    env.reset_and_trigger();

    // Advance halfway through Attack (0.025 s)
    let half_atk_samples = (0.5 * p.attack_s * sr).round() as usize;
    for _ in 0..half_atk_samples {
        env.process(sr, p.attack_s, p.decay_s, p.sustain, p.release_s);
    }
    let preview_half_atk = evaluate_adsr_preview(&p, (0.5 * p.attack_s) / total);
    assert!(
        (env.level() - preview_half_atk).abs() < 1e-3,
        "attack parity mismatch: dsp={} preview={}",
        env.level(),
        preview_half_atk
    );

    // Finish Attack -> reach Decay, then advance halfway through Decay (0.10 s)
    for _ in 0..(half_atk_samples + 10) {
        env.process(sr, p.attack_s, p.decay_s, p.sustain, p.release_s);
        if env.stage() == AdsrStage::Decay {
            break;
        }
    }
    assert_eq!(env.stage(), AdsrStage::Decay);
    let half_dec_samples = (0.5 * p.decay_s * sr).round() as usize;
    for _ in 0..half_dec_samples {
        env.process(sr, p.attack_s, p.decay_s, p.sustain, p.release_s);
    }
    let preview_half_dec = evaluate_adsr_preview(&p, (p.attack_s + 0.5 * p.decay_s) / total);
    assert!(
        (env.level() - preview_half_dec).abs() < 2e-3,
        "decay parity mismatch: dsp={} preview={}",
        env.level(),
        preview_half_dec
    );

    // Settle into Sustain, then release and advance halfway through Release (0.15 s)
    for _ in 0..((p.decay_s * sr) as usize) {
        env.process(sr, p.attack_s, p.decay_s, p.sustain, p.release_s);
    }
    assert_eq!(env.stage(), AdsrStage::Sustain);
    env.release();
    let half_rel_samples = (0.5 * p.release_s * sr).round() as usize;
    for _ in 0..half_rel_samples {
        env.process(sr, p.attack_s, p.decay_s, p.sustain, p.release_s);
    }
    let preview_half_rel = evaluate_adsr_preview(
        &p,
        (p.attack_s + p.decay_s + hold + 0.5 * p.release_s) / total,
    );
    assert!(
        (env.level() - preview_half_rel).abs() < 1e-3,
        "release parity mismatch: dsp={} preview={}",
        env.level(),
        preview_half_rel
    );
}

#[test]
fn adsr_sustain_tracking_is_sample_rate_invariant() {
    let rates = [1_500.0_f32, 48_000.0_f32, 96_000.0_f32];
    let mut levels_after_2ms = [0.0_f32; 3];

    for (idx, &sr) in rates.iter().enumerate() {
        let mut env = AmpAdsr::new();
        env.reset_and_trigger();
        // Run 0.5 s at 0.8 sustain to settle cleanly into AdsrStage::Sustain
        let settle_steps = (0.5 * sr).round() as usize;
        for _ in 0..settle_steps {
            env.process(sr, 0.001, 0.002, 0.8, 0.05);
        }
        assert_eq!(env.stage(), AdsrStage::Sustain);
        assert!((env.level() - 0.8).abs() < 1e-3);

        // Step sustain down to 0.2 and advance by 2 ms (tau = 2 ms -> ~1 - 1/e of step)
        let steps_2ms = (0.002 * sr).round() as usize;
        for _ in 0..steps_2ms {
            env.process(sr, 0.001, 0.002, 0.2, 0.05);
        }
        levels_after_2ms[idx] = env.level();
    }

    let expected = 0.8 + (0.2 - 0.8) * (1.0 - (-1.0_f32).exp());
    for (idx, &lvl) in levels_after_2ms.iter().enumerate() {
        assert!(
            (lvl - expected).abs() < 0.01,
            "rate {} Hz diverged: got {lvl}, expected {expected}",
            rates[idx]
        );
    }
}

mod talk_wah {
    use jishyn_dsp::{filter::FilterState, *};
    use std::f64::consts::TAU;

    const SR: f32 = 48000.;
    const P: [f32; 4] = [0., 0.5, 1., 0.5];
    const EQ: [f32; 4] = [0.5, 0., 0., 0.];

    // Measure fundamental gain and residual energy across an integer number of cycles.
    fn probe(sr: f32, hz: f64, db: f64, drive: f32, bright: bool) -> (f64, f64) {
        let mut stage = TalkWahStereo::new(sr);
        let amp = 10_f64.powf(db / 20.);
        let mut power = 0.;
        let mut re = 0.;
        let mut im = 0.;
        let n = sr as usize;
        for i in 0..n * 2 {
            let (sin, cos) = (TAU * hz * i as f64 / n as f64).sin_cos();
            let (y, r, _) = TalkWahStereo::process_stacked(
                std::iter::once(&mut stage),
                (amp * sin) as f32,
                0.,
                P,
                [0.5, drive, 0., 0.],
                bright,
            );
            assert_eq!(r, 0.);
            if i >= n {
                let y = y as f64;
                power += y * y;
                re += y * cos;
                im += y * sin;
            }
        }
        let fund = 2. * re.hypot(im) / n as f64;
        let residual = (2. * power / n as f64 - fund * fund).max(0.).sqrt() / fund;
        (20. * (fund / amp).log10(), residual)
    }

    #[test]
    fn peaks_notches_and_bright_tilt() {
        for sr in [44_100., SR, 96_000.] {
            let gain = |hz, bright| probe(sr, hz, -26., 0., bright).0;
            for (hz, expected) in [(170., 15.), (821., 8.), (2051., 3.)] {
                let db = gain(hz, false);
                assert!(
                    (db - expected).abs() < 0.5,
                    "{sr} Hz sample rate, {hz} Hz: {db} dB"
                );
            }
            for hz in [550., 1780.] {
                let db = gain(hz, false);
                assert!(db < -10., "{sr} Hz sample rate, {hz} Hz: {db} dB");
            }
            let tilt = |hz| gain(hz, true) - gain(hz, false);
            assert!(tilt(900.).abs() < 0.05);
            assert!((tilt(4000.) - tilt(200.) - 26.).abs() < 0.2);
        }
    }

    #[test]
    fn linear_until_driven() {
        for hz in [200., 800.] {
            let (quiet, q_noise) = probe(SR, hz, -36., 0., false);
            let (loud, l_noise) = probe(SR, hz, -3., 0., false);
            assert!((quiet - loud).abs() < 0.05);
            assert!(q_noise < 1e-4 && l_noise < 1e-4);
            let (db, distortion) = probe(SR, hz, -3., 1., false);
            assert!(db.is_finite() && distortion > 0.001);
        }
    }

    #[test]
    fn compensated_saw_stack() {
        for bright in [false, true] {
            let mut reference = 0.;
            for count in 1..=4 {
                let mut stages: [_; 4] = std::array::from_fn(|_| TalkWahStereo::new(SR));
                let mut power = 0_f64;
                for i in 0..48000 {
                    let x = 0.1 * ((i as f32 * 110. / SR).fract() * 2. - 1.);
                    let (y, _, _) = TalkWahStereo::process_stacked(
                        stages[..count].iter_mut(),
                        x,
                        x,
                        [0.66, 0.5, 1., 0.5],
                        EQ,
                        bright,
                    );
                    if i >= 24000 {
                        power += (y as f64).powi(2);
                    }
                }
                if count == 1 {
                    reference = power;
                }
                let delta = 10. * (power / reference).log10();
                assert!(
                    delta.abs() <= 6.,
                    "bright={bright}, stack={count}, delta={delta}"
                );
            }
        }
    }

    #[test]
    fn voice_keytracking_and_response_match_fx() {
        for bright in [false, true] {
            let drive = u8::from(bright) as f32;
            let params = FilterParams {
                mode: FilterMode::TalkWah,
                cutoff_hz: cutoff_norm_to_hz(0.66),
                resonance: 0.5,
                drive,
                keytrack: 1.,
                mix: 0.7,
                ..FilterParams::default()
            };
            let mouth = cutoff_hz_to_norm(params.cutoff_hz);
            let freqs = talk_wah_freqs_hz(mouth, 0.5, 0., SR);
            for hz in freqs.into_iter().chain([900.]) {
                assert_eq!(
                    evaluate_filter_response_db(&params, hz),
                    evaluate_talk_wah_response_db(hz, freqs, 0.5, drive, params.mix, 1)
                );
            }
            for (note, shift) in [(48., 0.), (60., 0.5), (72., 1.)] {
                let mut filter = FilterState::new(params.cutoff_hz);
                filter.on_note_on(params.cutoff_hz, params.resonance, drive);
                let mut stage = TalkWahStereo::new(SR);
                for i in 0..4096 {
                    let x = if i == 0 { 1. } else { 0. };
                    let voice = filter.process_stereo(x, -x, &params, note, SR, EngineMode::Hq);
                    let (l, r, _) = TalkWahStereo::process_stacked(
                        std::iter::once(&mut stage),
                        x,
                        -x,
                        [mouth, 0.5, params.mix, shift],
                        EQ,
                        bright,
                    );
                    assert!((voice.0 - l).abs() < 1e-6 && (voice.1 - r).abs() < 1e-6);
                }
            }
        }
    }
}

#[test]
fn peak_notch_boosts_then_rejects_across_slopes() {
    use jishyn_dsp::{
        FilterMode, FilterParams, FilterSlope::*, FilterState, evaluate_filter_response_db,
    };
    let mode = FilterMode::from_index(18);
    assert_eq!(mode, FilterMode::PeakNotch);
    assert!(mode.is_multi() && mode.uses_aux() && !mode.has_fixed_12db_slope());
    for slope in [Db6, Db12, Db24, Db36, Db48] {
        let p = FilterParams {
            mode,
            slope,
            cutoff_hz: 250.,
            aux: 2. / 3.,
            resonance: 0.65,
            ..Default::default()
        };
        for hz in [250., 2000.] {
            let db = evaluate_filter_response_db(&p, hz);
            let mut state = FilterState::new(p.cutoff_hz);
            let mut energy = 0.;
            for i in 0..9600 {
                let x = 0.01 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin();
                let (l, r) = state.process_stereo(x, -x, &p, 60., 48000., EngineMode::Hq);
                assert!(l.is_finite() && r.is_finite());
                if i >= 4800 {
                    energy += l * l;
                }
            }
            let gain = (energy / (2400. * 0.01 * 0.01)).sqrt();
            if hz == p.cutoff_hz {
                assert!(db > 2. && gain > 1.25, "{slope:?}: {db} dB, gain {gain}");
            } else {
                assert!(db < -20. && gain < 0.1, "{slope:?}: {db} dB, gain {gain}");
            }
        }
    }
}

#[test]
fn independent_filter_mix_blends_each_stereo_sample() {
    use jishyn_dsp::{FilterMode, FilterParams, FilterState, evaluate_filter_response_db};
    for mode in (0..=18).map(FilterMode::from_index) {
        let mut p = FilterParams {
            mode,
            cutoff_hz: 800.,
            resonance: 0.6,
            drive: 0.2,
            aux: 0.7,
            ..Default::default()
        };
        let mut states = [0., 0.5, 1.].map(|mix| (mix, FilterState::new(p.cutoff_hz)));
        let mut changed = false;
        for i in 0..1024 {
            let x = (i as f32 * 0.11).sin() * 0.1;
            let y = x * -0.5;
            let [dry, half, wet] = states.each_mut().map(|(mix, state)| {
                p.mix = *mix;
                state.process_stereo(x, y, &p, 60., 48000., EngineMode::Hq)
            });
            assert_eq!(dry, (x, y));
            changed |= (wet.0 - x).abs() > 1e-5;
            assert!(
                (half.0 - (x + wet.0) * 0.5).abs() < 1e-6
                    && (half.1 - (y + wet.1) * 0.5).abs() < 1e-6,
                "{mode:?}"
            );
        }
        assert!(changed, "{mode:?}");
        p.mix = 0.;
        assert_eq!(evaluate_filter_response_db(&p, 600.), 0.);
    }
}

#[test]
fn filter_mix_destinations_append_and_roundtrip() {
    use jishyn_dsp::ModDestination;
    for idx in 0..2 {
        let dest = ModDestination::filter_mix(idx);
        assert_eq!(dest.index(), 108 + idx);
        assert_eq!(ModDestination::from_index(dest.index()), Some(dest));
    }
}

#[test]
fn noise_warps_use_pre_fader_signal_and_bypass_disabled_noise() {
    let bank = WavetableBank::new();
    let render = |mode, enabled| {
        let mut engine = SynthEngine::new(48_000.);
        let mut p = SynthParams::default();
        p.noise.enabled = enabled;
        p.noise.level = 0.;
        p.oscs[0].warp1_mode = mode;
        p.oscs[0].warp1_amount = 1.;
        engine.note_on(0, 60, 1., None, &p);
        (0..512)
            .map(|_| {
                engine.process_sample(&p, &bank);
                engine.voices[0].osc_out[0]
            })
            .collect::<Vec<_>>()
    };
    let dry = render(WarpMode::None, false);
    for mode in [WarpMode::FmNoise, WarpMode::RmNoise] {
        assert_eq!(dry, render(mode, false));
        let wet = render(mode, true);
        assert!(
            dry.iter()
                .zip(wet)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
                > 1.
        );
    }
}

#[test]
fn silent_audio_sources_route_bipolar_to_pitch_and_cutoff() {
    use jishyn_dsp::{ModDestination, ModMatrixSource};
    let bank = WavetableBank::new();
    for source in ModMatrixSource::AUDIO {
        let mut engine = SynthEngine::new(48_000.);
        let mut p = SynthParams::default();
        p.audio_mod_smooth = false;
        p.noise.enabled = true;
        p.noise.level = 0.;
        for o in &mut p.oscs {
            o.enabled = true;
            o.level = 0.;
        }
        let cutoff = ModDestination::filter_cutoff(0);
        let pitch = ModDestination::osc_pitch(1);
        for dest in [cutoff, pitch] {
            let i = p.mod_matrix.assign_or_update(source, dest, 0.125).unwrap();
            assert!(p.mod_matrix.slots[i].bipolar);
        }
        assert!(p.mod_matrix.is_source_routed(source));
        engine.note_on(0, 60, 1., None, &p);
        let mut range = (0_f32, 0_f32);
        for _ in 0..2048 {
            let v = &engine.voices[0];
            let raw = if source == ModMatrixSource::Noise {
                v.last_noise_raw
            } else {
                v.osc_out[source as usize - ModMatrixSource::Osc1 as usize]
            };
            engine.process_sample(&p, &bank);
            let offsets = &engine.voices[0].mod_offsets;
            let value = offsets[cutoff.index()];
            assert_eq!(value, offsets[pitch.index()]);
            assert!((value - raw.clamp(-1., 1.) * 0.125).abs() < 1e-6);
            range = (range.0.min(value), range.1.max(value));
        }
        assert!(range.0 < -0.01 && range.1 > 0.01, "{source:?}: {range:?}");
    }
}

#[test]
fn raw_audio_modulation_preserves_high_frequency_energy_in_both_modes() {
    use jishyn_dsp::{ModDestination, ModMatrixSource};
    let bank = WavetableBank::new();
    let energy = |mode, smooth| {
        let mut engine = SynthEngine::new(48_000.);
        let mut p = SynthParams::default();
        p.engine_mode = mode;
        p.audio_mod_smooth = smooth;
        p.noise.enabled = true;
        p.noise.level = 0.;
        let dest = ModDestination::filter_cutoff(0);
        p.mod_matrix
            .assign_or_update(ModMatrixSource::Noise, dest, 1.)
            .unwrap();
        engine.note_on(0, 60, 1., None, &p);
        // First differences weight the upper end of the modulation spectrum.
        let mut prev = 0.;
        let mut sum = 0.;
        for _ in 0..4096 {
            engine.process_sample(&p, &bank);
            let value = engine.voices[0].mod_offsets[dest.index()];
            sum += (value - prev).powi(2);
            prev = value;
        }
        sum
    };
    for mode in [EngineMode::Hq, EngineMode::Vintage2007] {
        let smooth = energy(mode, true);
        let raw = energy(mode, false);
        assert!(
            smooth > 0. && raw > smooth * 4.,
            "{mode:?} raw={raw}, smooth={smooth}"
        );
    }
}

mod limiter_regression {
    use jishyn_dsp::fx::limiter::{LimiterStereo, limiter_lookahead_samples};
    use std::f64::consts::TAU;

    const CEIL: f32 = 0.9999;
    fn advanced(punch: f32) -> [f32; 4] {
        [8_f32.ln() / 50_f32.ln(), 0., 1., punch] // 80 ms, hard knee, linked
    }

    #[test]
    fn step_clip_duration_falls_with_lookahead_at_all_rates() {
        for sr in [44100., 48000., 96000., 192000.] {
            for punch in [0., 1.] {
                let mut previous = f32::INFINITY;
                for tenth in 0..=30 {
                    let p = [0.5, 1., tenth as f32 / 30., 1.];
                    let delay = limiter_lookahead_samples(sr, p[2]);
                    let mut limiter = LimiterStereo::new(sr);
                    let mut clipped = 0;
                    for i in 0..delay + (sr * 0.007) as u32 {
                        let (_, _, activity) =
                            limiter.process(1., 1., p, advanced(punch), false, false);
                        if i < delay {
                            continue;
                        }
                        // At full mix the meter takes max(envelope GR, clip GR).
                        // Once past half the required dB reduction the envelope
                        // dominates, exposing the pre-clip settling threshold.
                        let excess = 12. + 20. * ((1. - activity) / CEIL).log10();
                        if excess > 0.15 {
                            clipped = i - delay + 1;
                        }
                        if tenth >= 10 {
                            assert!(excess.abs() <= 0.02, "{sr} {tenth} {punch}: {excess} dB");
                        }
                    }
                    let ms = clipped as f32 * 1000. / sr;
                    assert!(ms <= previous, "{sr} {punch} {tenth}: {ms} > {previous}");
                    if tenth == 0 {
                        let expected = if punch == 0. { 1.534 } else { 4.382 };
                        assert!((ms - expected).abs() < 0.04, "{sr} {punch}: {ms} ms");
                    }
                    previous = ms;
                }
            }
        }
    }

    #[test]
    fn punch_has_no_effect_on_full_lookahead_or_true_peak() {
        for (ms, tp) in [(1., false), (2., false), (3., false), (0.3, true)] {
            let mut a = LimiterStereo::new(48000.);
            let mut b = LimiterStereo::new(48000.);
            for i in 0..4096 {
                let x = if i % 811 == 0 { 1. } else { 0.02 };
                let p = [0.5, 1., ms / 3., 1.];
                assert_eq!(
                    a.process(x, -x, p, advanced(0.), tp, false),
                    b.process(x, -x, p, advanced(1.), tp, false)
                );
            }
        }
    }

    #[test]
    fn sustained_bass_thd_and_two_tone_imd() {
        const SR: usize = 48000;
        for ms in [0., 0.3, 1., 3.] {
            for two_tone in [false, true] {
                let mut limiter = LimiterStereo::new(SR as f32);
                let db = if two_tone { 9. } else { 12. };
                let p = [db / 24., 1., ms / 3., 1.];
                // Discard one second, then analyze a coherent one-second window.
                let mut spectrum = Vec::with_capacity(SR);
                for i in 0..2 * SR {
                    let phase = TAU * i as f64 / SR as f64;
                    let x = if two_tone {
                        0.7 * (phase * 50.).sin() + 0.3 * (phase * 1000.).sin()
                    } else {
                        (phase * 40.).sin()
                    } as f32;
                    let y = limiter.process(x, x, p, advanced(0.), false, false).0;
                    if i >= SR {
                        spectrum.push(rustfft::num_complex::Complex::new(y as f64, 0.));
                    }
                }
                rustfft::FftPlanner::new()
                    .plan_fft_forward(SR)
                    .process(&mut spectrum);
                let power = |hz: usize| spectrum[hz].norm_sqr();
                if two_tone {
                    // Sum both sidebands for the first four modulation orders,
                    // relative to the 1 kHz carrier.
                    let sidebands: f64 = (1..=4)
                        .map(|k| power(1000 - k * 50) + power(1000 + k * 50))
                        .sum();
                    let imd = 10. * (sidebands / power(1000)).log10();
                    eprintln!("{ms} ms: IMD {imd} dB");
                    assert!(imd < -34., "{ms} ms: IMD {imd} dB");
                } else {
                    let harmonics: f64 = (80..SR / 2).step_by(40).map(power).sum();
                    let thd = (harmonics / power(40)).sqrt();
                    eprintln!("{ms} ms: THD {thd}");
                    assert!(thd < 0.0025, "{ms} ms: THD {thd}");
                }
            }
        }
    }

    // Independent direct convolution in f64. Mirror the first two FIR phases
    // to meter both sides of each half-sample.
    fn meter(samples: &[f32]) -> f64 {
        let phases = [
            [
                -0.000736376,
                0.008582075,
                -0.035099794,
                0.122478925,
                0.972100259,
                -0.087466776,
                0.025620320,
                -0.005478632,
            ],
            [
                -0.004163442,
                0.030839805,
                -0.114695486,
                0.440706951,
                0.765796185,
                -0.154894996,
                0.044262507,
                -0.007851525,
            ],
        ];
        let mut pk = 0_f64;
        for w in samples.windows(8) {
            pk = pk.max(w[3].abs() as f64);
            for h in phases {
                let dot = |k: usize| (0..8).map(|i| w[i] as f64 * h[i ^ k]).sum::<f64>().abs();
                pk = pk.max(dot(0)).max(dot(7));
            }
        }
        pk
    }

    #[test]
    fn true_peak_limits_windowed_quarter_rate_and_double_impulse() {
        for ms in [0.3, 1., 3.] {
            for impulse in [false, true] {
                let mut limiter = LimiterStereo::new(48000.);
                let mut output = Vec::new();
                for i in 0..1536 {
                    let x = if impulse {
                        if i == 512 || i == 513 { 1. } else { 0. }
                    } else if i < 1024 {
                        let t = i as f64;
                        ((TAU * t / 1024. / 2.).sin().powi(2) * (TAU * (t / 4. + 0.125)).sin())
                            as f32
                    } else {
                        0.
                    };
                    output.push(
                        limiter
                            .process(x, x, [0.25, 1., ms / 3., 1.], advanced(1.), true, false)
                            .0,
                    );
                }
                let peak = meter(&output);
                eprintln!("{ms} ms impulse={impulse}: {peak}");
                assert!(
                    (0.99..=CEIL as f64 + 0.005).contains(&peak),
                    "{ms} ms impulse={impulse}: {peak}"
                );
            }
        }
    }

    #[test]
    fn bypassed_clipper_does_not_replay_a_transient() {
        let mut limiter = LimiterStereo::new(48000.);
        let mut run = |x, tp| limiter.process(x, x, [0., 1., 0., 1.], [0.5, 1., 1., 0.], tp, false);
        run(0.9, false);
        for _ in 0..512 {
            run(0., true);
        }
        for _ in 0..64 {
            assert_eq!(run(0., false).0, 0.);
        }
    }

    #[test]
    fn wakes_from_silence_at_unattenuated_gain() {
        for tp in [false, true] {
            let mut limiter = LimiterStereo::new(48000.);
            let mut run = |x| limiter.process(x, x, [0.5, 1., 0.1, 1.], advanced(0.), tp, false);
            for _ in 0..24000 {
                run(1.);
            }
            for _ in 0..144000 {
                run(0.);
            }
            for _ in 0..100 {
                run(0.1);
            }
            let (y, _, activity) = run(0.1);
            assert_eq!(activity, 0.);
            assert!((20. * (y / 0.1).log10() - 12.).abs() < 0.5, "{y}");
        }
    }
}
