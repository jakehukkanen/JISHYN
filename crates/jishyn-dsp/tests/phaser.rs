use jishyn_dsp::{
    EngineMode, FilterMode, FilterParams, FilterSlope, FilterState,
    filter::evaluate_filter_response_db_at_rate, fx::modulation::PhaserStereo, phaser_freq_hz,
};

// Measure the small-signal transfer from the impulse response, independently of the plot.
fn measure(sr: f32, hz: f32, mut process: impl FnMut(f32) -> f32) -> f32 {
    let mut re = 0.0;
    let mut im = 0.0;
    for i in 0..16384 {
        let y = process(if i == 0 { 0.001 } else { 0.0 });
        assert!(y.is_finite());
        let (s, c) = (std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64).sin_cos();
        re += y as f64 * c;
        im += y as f64 * s;
    }
    (re.hypot(im) * 1000.) as f32
}

#[test]
fn filter_phaser_response_matches_audio() {
    use FilterSlope::*;
    for sr in [44100., 48000., 96000., 192000.] {
        for mode in [FilterMode::PhaserPos, FilterMode::PhaserNeg] {
            for slope in [Db6, Db12, Db24, Db36, Db48] {
                for (hz, resonance, drive, mix) in [(1500., 0., 0., 1.), (3125., 0.88, 0.4, 0.67)] {
                    let p = FilterParams {
                        mode,
                        slope,
                        cutoff_hz: 1500.,
                        resonance,
                        drive,
                        ..FilterParams::default_filter_1()
                    };
                    let mut state = FilterState::new(p.cutoff_hz);
                    state.on_note_on(p.cutoff_hz, resonance, drive);
                    let gain = measure(sr, hz, |x| {
                        let (l, r) = state.process_stereo(x, 0., &p, 60., sr, EngineMode::Hq);
                        assert_eq!(r, 0.);
                        l
                    });
                    if slope == Db6 && resonance == 0. {
                        let expected = if mode == FilterMode::PhaserPos {
                            0.
                        } else {
                            1.
                        };
                        assert!((gain - expected).abs() < 0.001);
                    }
                    // The scope blends magnitudes, so measure the fully wet transfer first.
                    let plotted =
                        evaluate_filter_response_db_at_rate(&FilterParams { mix, ..p }, hz, sr);
                    let measured = (20. * (1. - mix + mix * gain).log10()).clamp(-36., 24.);
                    assert!(
                        (measured - plotted).abs() < 0.02,
                        "{mode:?} {slope:?} at {sr}: {measured} vs {plotted}"
                    );
                }
            }
        }
    }
}

#[test]
fn filter_phaser_extremes_and_reset() {
    for sr in [44100., 192000.] {
        let mut state = FilterState::new(20.);
        let mut p = FilterParams {
            mode: FilterMode::PhaserNeg,
            slope: FilterSlope::Db48,
            drive: 1.,
            resonance: 1.,
            ..FilterParams::default_filter_1()
        };
        for i in 0..8192 {
            p.cutoff_hz = if i % 1024 < 512 { 20. } else { 20000. };
            let (l, r) = state.process_stereo(2., -2., &p, 60., sr, EngineMode::Hq);
            assert!(l.is_finite() && r.is_finite());
        }
        state.reset();
        assert_eq!(
            state.process_stereo(0., 0., &p, 60., sr, EngineMode::Hq),
            (0., 0.)
        );
    }
}

#[test]
fn fx_invert_swaps_center_notch_and_peak() {
    for sr in [44100., 96000.] {
        for invert in [false, true] {
            for feedback in [0., 0.5, 1.] {
                let mut fx = PhaserStereo::new(sr);
                let gain = measure(sr, phaser_freq_hz(0.65), |x| {
                    let (l, r, _) =
                        fx.process(x, -x, [0., 0., 0.65, 1.], [feedback, 0., 0., 1.], 0, invert);
                    assert!(r.is_finite());
                    l
                });
                if feedback == 0.5 {
                    let expected = if invert { 1. } else { 0. };
                    assert!((gain - expected).abs() < 0.001);
                }
            }
        }
    }
}
