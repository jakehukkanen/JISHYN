use super::*;
pub fn build(cx: &mut Context, i: usize) {
    let kind = Ui::params.get(cx).layers()[i].kind.value();
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            bold_label(
                cx,
                match kind {
                    LayerKindParam::Osc => "OSCILLATOR",
                    LayerKindParam::NoiseClap => "NOISE / CLAP",
                    LayerKindParam::Sampler => "SAMPLER",
                    _ => "ADD LAYER",
                },
                "module-title",
            )
            .width(Pixels(105.));
            mini(cx, "ROUTE");
            build_segmented_tab_bar(
                cx,
                &[0, 1, 2, 3],
                Ui::params
                    .map(move |p| routing_tab::destination(p.layers()[i].bus.value().to_index())),
                |n| ["A", "B", "C", "D"][n],
                move |cx, n| {
                    set(
                        Ui::gui.get(cx).as_ref(),
                        &Ui::params.get(cx).layers()[i].bus,
                        LayerBusDestParam::from_index(routing_tab::destination(n)),
                    )
                },
            )
            .width(Pixels(120.))
            .height(Pixels(CONTROL_H));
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
            pill!(solo, "SOLO", 2);
            pill!(pitch_en, "PITCH", 2);
            pill!(flt_mode, "FILTER", 7);
            match kind {
                LayerKindParam::Osc => {
                    pill!(osc_mode, "MODE", 5);
                }
                LayerKindParam::NoiseClap => {
                    pill!(nc_mode, "MODE", 2);
                    pill!(noise_col, "COLOR", 5);
                }
                LayerKindParam::Sampler => {
                    pill!(smp_inv, "INVERT", 2);
                    ArrowButton::new(cx, |cx| sample_browser::step(cx, -1), ArrowDir::Left)
                        .size(Pixels(CONTROL_H));
                    button(cx, "BROWSE", CONTROL_H * 3.5, |cx| cx.emit(Action::Browser));
                    ArrowButton::new(cx, |cx| sample_browser::step(cx, 1), ArrowDir::Right)
                        .size(Pixels(CONTROL_H));
                }
                _ => {}
            }
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_SM));
        let dense = kind == LayerKindParam::Sampler;
        let cell = if dense { 58. } else { 76. };
        HStack::new(cx, |cx| {
            macro_rules! knob {
                ($cx:ident,$field:ident,$title:literal,$bipolar:literal) => {
                    build_knob_cell_with_readout(
                        $cx,
                        Ui::params,
                        move |p| &p.layers()[i].$field,
                        $title,
                        $bipolar,
                        if dense { KNOB_OSC } else { KNOB_SOURCE },
                        cell,
                    );
                };
            }
            bank(cx, "GENERATOR", |cx| match kind {
                LayerKindParam::Osc => {
                    mseg_canvas::phase(cx, i);
                    knob!(cx, harm, "HARM", false);
                    knob!(cx, harm_tilt, "TILT", true);
                    knob!(cx, fm_ratio, "RATIO", false);
                    knob!(cx, fm_idx, "INDEX", false);
                }
                LayerKindParam::NoiseClap => {
                    knob!(cx, clap_taps, "TAPS", false);
                    knob!(cx, clap_spr, "SPREAD", false);
                    knob!(cx, clap_jit, "JITTER", false);
                    knob!(cx, clap_dec, "DECAY", false);
                    knob!(cx, humanize, "HUMAN", false);
                }
                LayerKindParam::Sampler => {
                    knob!(cx, smp_start, "START", false);
                    knob!(cx, smp_end, "END", false);
                    knob!(cx, smp_fi, "FADE IN", false);
                    knob!(cx, smp_fo, "FADE OUT", false);
                    knob!(cx, smp_off, "OFFSET", true);
                    knob!(cx, smp_hp, "HP", false);
                    knob!(cx, smp_lp, "LP", false);
                    knob!(cx, smp_tilt, "TILT", true);
                }
                _ => {}
            });
            divider(cx);
            bank(cx, "PITCH", |cx| {
                knob!(cx, tune_st, "TUNE", true);
                knob!(cx, fine_ct, "FINE", true);
            });
            divider(cx);
            bank(cx, "FILTER & OUT", |cx| {
                knob!(cx, flt_res, "RES", false);
                knob!(cx, pan, "PAN", true);
                knob!(cx, gain, "GAIN", false);
            });
        })
        .child_left(Stretch(1.))
        .child_right(Stretch(1.))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.));
    })
    .class("hardware-module")
    .child_space(Pixels(CARD_PAD))
    .row_between(Pixels(SPACE_MD))
    .height(Pixels(SHYNKICK_SOURCE_STRIP_H));
}

fn bank(cx: &mut Context, title: &'static str, build: impl FnOnce(&mut Context)) {
    VStack::new(cx, |cx| {
        bold_label(cx, title, "mini-label")
            .width(Stretch(1.))
            .height(Pixels(CONTROL_H))
            .child_space(Stretch(1.));
        HStack::new(cx, build).width(Auto).height(Auto);
    })
    .height(Auto)
    .width(Auto)
    .row_between(Pixels(SPACE_SM));
}
fn divider(cx: &mut Context) {
    Element::new(cx)
        .class("seg-tab-sep")
        .width(Pixels(1.))
        .height(Stretch(1.))
        .left(Pixels(SPACE_MD))
        .right(Pixels(SPACE_MD));
}
