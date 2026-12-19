use super::*;
use fx_rack::FxRackParams;
use jishyn_dsp::FxBusTopology;

// The shared processor runs upstream lanes first. A is the final lane here.
pub fn destination(index: usize) -> usize {
    if index == 3 {
        3
    } else {
        ShynkickParams::display_lane(index)
    }
}
fn heading(cx: &mut Context, title: &str) {
    bold_label(cx, title, "module-title")
        .height(Pixels(HEADER_STRIP_H))
        .width(Stretch(1.));
}
fn strip(cx: &mut Context, build: impl FnOnce(&mut Context)) {
    HStack::new(cx, build)
        .height(Pixels(KNOB_COMPACT + KNOB_TITLE_H + SPACE_SM * 2.))
        .col_between(Pixels(SPACE_SM))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.));
}
fn toggle(
    cx: &mut Context,
    title: &str,
    param: impl Fn(&ShynkickParams) -> &nih_plug::prelude::BoolParam + Copy + 'static,
    invert: bool,
) {
    button(cx, title, CONTROL_H * 3.5, move |cx| {
        let p = Ui::params.get(cx);
        let v = param(&p);
        set(Ui::gui.get(cx).as_ref(), v, !v.value())
    })
    .checked(Ui::params.map(move |p| param(p).value() != invert));
}
pub fn build(cx: &mut Context) {
    VStack::new(cx, |cx| {
        heading(cx, "Source Routing Matrix");
        let mut counts = [0; 4];
        for (i, l) in Ui::params.get(cx).layers().iter().enumerate() {
            let kind = l.kind.value();
            let name = match kind {
                LayerKindParam::Off => continue,
                LayerKindParam::Osc => "OSC",
                LayerKindParam::NoiseClap => "N/C",
                LayerKindParam::Sampler => "SMP",
            };
            counts[kind.to_index()] += 1;
            strip(cx, |cx| {
                bold_label(
                    cx,
                    &format!("{name} {}", counts[kind.to_index()]),
                    "tab-btn-label",
                )
                .width(Pixels(CONTROL_H * 4.));
                toggle(cx, "Mute", move |p| &p.layers()[i].mute, false);
                toggle(cx, "Solo", move |p| &p.layers()[i].solo, false);
                build_flex_knob_cell(
                    cx,
                    Ui::params,
                    move |p| &p.layers()[i].gain,
                    "Gain",
                    false,
                    KNOB_COMPACT,
                );
                for (n, title) in ["A", "B", "C", "DIR"].into_iter().enumerate() {
                    let target = LayerBusDestParam::from_index(destination(n));
                    button(cx, title, CONTROL_H * 3., move |cx| {
                        set(
                            Ui::gui.get(cx).as_ref(),
                            &Ui::params.get(cx).layers()[i].bus,
                            target,
                        )
                    })
                    .checked(Ui::params.map(move |p| p.layers()[i].bus.value() == target));
                }
            });
        }
        heading(cx, "FX Lane Topology");
        for (index, title) in ["Lane A", "Lane B", "Lane C"].into_iter().enumerate() {
            let bus = destination(index);
            strip(cx, |cx| {
                bold_label(cx, title, "tab-btn-label").width(Pixels(CONTROL_H * 4.));
                for (n, label) in ["Master", "Lane A", "Lane B"]
                    .into_iter()
                    .take(index + 1)
                    .enumerate()
                {
                    let target = [0, 2, 1][n];
                    button(cx, label, CONTROL_H * 3.5, move |cx| {
                        let params = Ui::params.get(cx);
                        let p = &params.routing.fx_topo;
                        let t: FxBusTopology = p.value().into();
                        let next = match bus {
                            0 => FxBusTopology::from_lane_targets(target, t.bus_b_target()),
                            1 => FxBusTopology::from_lane_targets(t.bus_a_target(), target),
                            _ => return,
                        };
                        set(Ui::gui.get(cx).as_ref(), p, next.into());
                    })
                    .checked(Ui::params.map(move |p| {
                        let t: FxBusTopology = p.routing.fx_topo.value().into();
                        target
                            == match bus {
                                0 => t.bus_a_target(),
                                1 => t.bus_b_target(),
                                _ => 0,
                            }
                    }));
                }
                build_flex_knob_cell(
                    cx,
                    Ui::params,
                    move |p| &p.routing.rack_order()[bus].level,
                    "Output Gain",
                    false,
                    KNOB_COMPACT,
                );
                build_flex_knob_cell(
                    cx,
                    Ui::params,
                    move |p| &p.routing.rack_order()[bus].pan,
                    "Pan",
                    true,
                    KNOB_COMPACT,
                );
                toggle(
                    cx,
                    "Bypass",
                    move |p| &p.routing.rack_order()[bus].enabled,
                    true,
                );
                toggle(
                    cx,
                    "Mute",
                    move |p| &p.routing.rack_order()[bus].muted,
                    false,
                );
            });
        }
    })
    .child_space(Pixels(CARD_PAD))
    .row_between(Pixels(SPACE_XS))
    .height(Auto);
}
