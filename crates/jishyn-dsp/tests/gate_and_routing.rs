use jishyn_dsp::{
    DirectDest, MAX_MODSEQ_STEPS, ModSeqParams, ModSeqRetrig, ModSeqState, ModSeqStep, NoiseParams,
    NoiseState, SynthEngine, SynthParams, WavetableBank,
};

#[test]
fn gate_loop_freezes_then_fades_from_current_level() {
    let mut state = ModSeqState::new();
    let p = ModSeqParams::default();
    let steps = [ModSeqStep::default(); MAX_MODSEQ_STEPS];
    state.phase = 0.9999;
    state.advance(0.01, 120., &p, &steps);
    let phase = state.phase;
    assert!(phase > 0. && phase < 0.01);
    let start = state.smoothed_out;
    assert!(start > 0.);
    for tick in 1..=240 {
        state.set_gate(false);
        let out = state.advance(1. / 48000., 120., &p, &steps);
        assert_eq!(state.phase, phase);
        assert!((out - start * (1. - tick as f32 / 192.).max(0.)).abs() < 1e-6);
    }
    state.trigger();
    assert_eq!(state.phase, 0.);
    assert_eq!(state.advance(0.01, 120., &p, &steps), start);
    assert_eq!(state.phase, 0.005);
}

#[test]
fn global_gate_follows_last_held_voice() {
    let mut p = SynthParams::default();
    p.modseqs[0].retrig = ModSeqRetrig::MonoGlobal;
    let mut e = SynthEngine::new(48000.);
    let bank = WavetableBank::new();
    let advance = |e: &mut SynthEngine| {
        for _ in 0..512 {
            e.process_sample(&p, &bank);
        }
        e.telemetry().modseq_phase(0)
    };
    e.note_on(0, 60, 1., None, &p);
    e.note_on(0, 64, 1., None, &p);
    let start = advance(&mut e);
    e.note_off(0, 60, None, &p);
    let held = advance(&mut e);
    assert!(held > start);
    e.note_off(0, 64, None, &p);
    assert_eq!(advance(&mut e), held);
    e.note_on(0, 67, 1., None, &p);
    assert!(advance(&mut e) < held);
}

#[test]
fn noise_balance_and_keytracked_tilt() {
    let energy = |pan, color, note| {
        let p = NoiseParams {
            enabled: true,
            pan,
            color,
            keytrack: true,
            ..Default::default()
        };
        let mut noise = NoiseState::new();
        let mut power = [0.; 2];
        for _ in 0..4096 {
            let (l, r) = noise.process_stereo(&p, 48000., note);
            power[0] += l * l;
            power[1] += r * r;
        }
        power
    };
    let center = energy(0., 0., 60.);
    assert!(center[0] > 0.);
    assert_eq!(center[0], center[1]);
    assert_eq!(center, energy(0., 0., 84.));
    for (pan, side) in [(-1., 0), (1., 1)] {
        let power = energy(pan, 0., 60.);
        assert!(power[side] > center[side]);
        assert_eq!(power[1 - side], 0.);
    }
    assert!(energy(0., -0.7, 84.)[0] > energy(0., -0.7, 36.)[0] * 2.);
    assert!(energy(0., 0.9, 84.)[0] < energy(0., 0.9, 36.)[0]);
}

#[test]
fn direct_out_reaches_master_with_all_lanes_muted() {
    let bank = WavetableBank::new();
    let render = |dest| {
        let mut p = SynthParams::default();
        p.routing.osc_direct[0] = dest;
        p.fx_bus_a.level = 0.;
        p.fx_bus_b.level = 0.;
        p.fx_bus_c.level = 0.;
        let mut e = SynthEngine::new(48000.);
        e.note_on(0, 60, 1., None, &p);
        (0..4096)
            .map(|_| {
                let (l, r) = e.process_sample(&p, &bank);
                l * l + r * r
            })
            .sum::<f32>()
    };
    assert!(render(DirectDest::BusA) < 1e-6);
    let power = render(DirectDest::DirectOut);
    assert!(power.is_finite() && power > 0.01);
}
