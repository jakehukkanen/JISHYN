use super::*;
pub fn build(cx: &mut Context, i: usize) {
    let kind = Ui::params.get(cx).layers()[i].kind.value();
    VStack::new(cx, |cx| {
        row(cx, |cx| {
            bold_label(
                cx,
                match kind {
                    LayerKindParam::Osc => "OSCILLATOR",
                    LayerKindParam::NoiseClap => "NOISE / CLAP",
                    LayerKindParam::Sampler => "SAMPLER",
                    _ => "ADD LAYER",
                },
                "tab-btn-label",
            )
            .width(Pixels(115.));
            bold_label(cx, "Route", "tab-btn-label").width(Pixels(50.));
            for (n, label) in ["A", "B", "C", "D"].into_iter().enumerate() {
                let n = routing_tab::destination(n);
                button(cx, label, 30., move |cx| {
                    set(
                        Ui::gui.get(cx).as_ref(),
                        &Ui::params.get(cx).layers()[i].bus,
                        LayerBusDestParam::from_index(n),
                    )
                })
                .checked(Ui::params.map(move |p| p.layers()[i].bus.value().to_index() == n));
            }
            macro_rules! pill {
                ($field:ident,$label:literal,$steps:literal) => {
                    build_inline_pill_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].$field,
                        $label,
                        $steps,
                        1.,
                    );
                };
            }
            pill!(solo, "Solo", 2);
            pill!(pitch_en, "Pitch", 2);
            pill!(flt_mode, "Filter", 7);
            match kind {
                LayerKindParam::Osc => {
                    pill!(osc_mode, "Mode", 5);
                }
                LayerKindParam::NoiseClap => {
                    pill!(nc_mode, "Mode", 2);
                    pill!(noise_col, "Color", 5);
                }
                LayerKindParam::Sampler => {
                    pill!(smp_inv, "Invert", 2);
                    ArrowButton::new(cx, |cx| sample_browser::step(cx, -1), ArrowDir::Left)
                        .size(Pixels(CONTROL_H));
                    button(cx, "Browse", CONTROL_H * 3.5, |cx| cx.emit(Action::Browser));
                    ArrowButton::new(cx, |cx| sample_browser::step(cx, 1), ArrowDir::Right)
                        .size(Pixels(CONTROL_H));
                }
                _ => {}
            }
        });
        HStack::new(cx, |cx| {
            macro_rules! knob {
                ($field:ident,$title:literal,$bipolar:literal) => {
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].$field,
                        $title,
                        $bipolar,
                        KNOB_OSC,
                    );
                };
            }
            match kind {
                LayerKindParam::Osc => {
                    mseg_canvas::phase(cx, i);
                    knob!(harm, "Harm", false);
                    knob!(harm_tilt, "Tilt", true);
                    knob!(fm_ratio, "Ratio", false);
                    knob!(fm_idx, "Index", false);
                }
                LayerKindParam::NoiseClap => {
                    knob!(clap_taps, "Taps", false);
                    knob!(clap_spr, "Spread", false);
                    knob!(clap_jit, "Jitter", false);
                    knob!(clap_dec, "Decay", false);
                    knob!(humanize, "Human", false);
                }
                LayerKindParam::Sampler => {
                    knob!(smp_start, "Start", false);
                    knob!(smp_end, "End", false);
                    knob!(smp_fi, "Fade in", false);
                    knob!(smp_fo, "Fade out", false);
                    knob!(smp_off, "Offset", true);
                    knob!(smp_hp, "HP", false);
                    knob!(smp_lp, "LP", false);
                    knob!(smp_tilt, "Tilt", true);
                }
                _ => {}
            }
            knob!(tune_st, "Tune", true);
            knob!(fine_ct, "Fine", true);
            knob!(flt_res, "Res", false);
            knob!(pan, "Pan", true);
            knob!(gain, "Gain", false);
        })
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.));
    })
    .class("panel")
    .height(Pixels(SHYNKICK_SOURCE_STRIP_H));
}
