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
                &routing_tab::DESTINATIONS,
                Ui::params.map(move |p| p.layers()[i].bus.value()),
                routing_tab::destination_label,
                move |cx, dest| {
                    set(
                        Ui::gui.get(cx).as_ref(),
                        &Ui::params.get(cx).layers()[i].bus,
                        dest,
                    )
                },
            )
            .width(Pixels(CONTROL_H * 6.))
            .height(Pixels(CONTROL_H));
            macro_rules! led {
                ($field:ident, $label:literal) => {
                    LedToggleSwitch::new(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].$field,
                        $label,
                        $label,
                    )
                    .width(Pixels(CONTROL_H * 3.2))
                    .height(Pixels(CONTROL_H));
                };
            }
            macro_rules! menu {
                ($field:ident, $label:literal, $ty:ident, $($v:ident),+) => {
                    mini(cx, $label);
                    build_enum_dropdown(
                        cx, Ui::params, Ui::params.get(cx), Ui::gui.get(cx),
                        move |p| &p.layers()[i].$field,
                        &[$((stringify!($v), $ty::$v)),+],
                    )
                    .width(Pixels(CONTROL_H * 4.))
                    .height(Pixels(CONTROL_H));
                };
            }
            led!(pitch_en, "PITCH");
            menu!(
                flt_mode,
                "FILTER",
                DrumFilterModeParam,
                Bypass,
                LP12,
                LP24,
                HP12,
                HP24,
                BP12,
                Notch
            );
            match kind {
                LayerKindParam::Osc => {
                    menu!(
                        osc_mode,
                        "MODE",
                        OscModeParam,
                        Sine,
                        Harmonic,
                        Triangle,
                        Saw,
                        FmPair
                    );
                }
                LayerKindParam::NoiseClap => {
                    menu!(nc_mode, "MODE", NoiseClapModeParam, Noise, Clap);
                    menu!(
                        noise_col,
                        "COLOR",
                        NoiseColorParam,
                        White,
                        Pink,
                        Brown,
                        Velvet,
                        Crackle
                    );
                }
                LayerKindParam::Sampler => {
                    led!(smp_inv, "INVERT");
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
        HStack::new(cx, |cx| {
            macro_rules! value {
                ($cx:ident, $field:ident, $title:literal) => {
                    VStack::new($cx, |cx| {
                        bold_label(cx, $title, "knob-title").height(Pixels(KNOB_TITLE_H));
                        readout(cx, move |p| &p.layers()[i].$field, SHYNKICK_VALUE_W);
                    })
                    .width(Pixels(SHYNKICK_VALUE_W))
                    .height(Auto)
                    .child_space(Stretch(1.))
                    .row_between(Pixels(SPACE_XS));
                };
            }
            VStack::new(cx, |cx| {
                mini(cx, "GENERATOR");
                value_row(cx, |cx| match kind {
                    LayerKindParam::Osc => {
                        mseg_canvas::phase(cx, i);
                        value!(cx, harm, "HARM");
                        value!(cx, harm_tilt, "TILT");
                    }
                    LayerKindParam::NoiseClap => {
                        value!(cx, clap_taps, "TAPS");
                        value!(cx, clap_spr, "SPREAD");
                        value!(cx, clap_jit, "JITTER");
                    }
                    LayerKindParam::Sampler => {
                        value!(cx, smp_start, "START");
                        value!(cx, smp_end, "END");
                        value!(cx, smp_fi, "FADE IN");
                        value!(cx, smp_fo, "FADE OUT");
                    }
                    _ => {}
                });
                value_row(cx, |cx| match kind {
                    LayerKindParam::Osc => {
                        value!(cx, fm_ratio, "RATIO");
                        value!(cx, fm_idx, "INDEX");
                    }
                    LayerKindParam::NoiseClap => {
                        value!(cx, clap_dec, "DECAY");
                        value!(cx, humanize, "HUMAN");
                    }
                    LayerKindParam::Sampler => {
                        value!(cx, smp_off, "OFFSET");
                        value!(cx, smp_hp, "HP");
                        value!(cx, smp_lp, "LP");
                        value!(cx, smp_tilt, "TILT");
                    }
                    _ => {}
                });
            })
            .child_space(Stretch(1.))
            .row_between(Pixels(SPACE_MD));
            divider(cx);
            VStack::new(cx, |cx| {
                mini(cx, "PITCH");
                HStack::new(cx, |cx| {
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].tune_st,
                        "TUNE",
                        true,
                        KNOB_OSC,
                    );
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].fine_ct,
                        "FINE",
                        true,
                        KNOB_OSC,
                    );
                })
                .width(Pixels(CONTROL_H * 7.5))
                .height(Auto);
                mini(cx, "FILTER & OUT");
                HStack::new(cx, |cx| {
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].flt_res,
                        "RES",
                        false,
                        KNOB_OSC,
                    );
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].pan,
                        "PAN",
                        true,
                        KNOB_OSC,
                    );
                    build_flex_knob_cell(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].gain,
                        "GAIN",
                        false,
                        KNOB_OSC,
                    );
                })
                .width(Pixels(CONTROL_H * 11.))
                .height(Auto);
            })
            .width(Pixels(CONTROL_H * 11.))
            .child_space(Stretch(1.))
            .row_between(Pixels(SPACE_XS));
        })
        .width(Stretch(1.))
        .height(Stretch(1.));
    })
    .child_space(Pixels(CARD_PAD))
    .row_between(Pixels(SPACE_MD))
    .height(Pixels(SHYNKICK_SOURCE_STRIP_H));
}

fn value_row(cx: &mut Context, build: impl FnOnce(&mut Context)) {
    HStack::new(cx, build)
        .width(Auto)
        .height(Auto)
        .col_between(Pixels(SPACE_LG));
}
fn divider(cx: &mut Context) {
    Element::new(cx)
        .class("seg-tab-sep")
        .width(Pixels(1.))
        .height(Stretch(1.))
        .left(Pixels(SPACE_MD))
        .right(Pixels(SPACE_MD));
}
