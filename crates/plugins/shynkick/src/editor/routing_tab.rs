use super::*;
use fx_rack::FxRackParams;
use jishyn_dsp::FxBusTopology;

// The shared processor runs upstream lanes first. A is the final lane here.
pub const DESTINATIONS: [LayerBusDestParam; 4] = [
    LayerBusDestParam::BusC,
    LayerBusDestParam::BusB,
    LayerBusDestParam::BusA,
    LayerBusDestParam::Direct,
];
pub fn destination_label(dest: LayerBusDestParam) -> &'static str {
    ["A", "B", "C", "DIR"][DESTINATIONS.iter().position(|&d| d == dest).unwrap()]
}
fn heading(cx: &mut Context, title: &str) {
    bold_label(cx, title, "module-title")
        .top(Pixels(0.))
        .bottom(Pixels(0.))
        .height(Pixels(HEADER_STRIP_H))
        .width(Stretch(1.))
        .child_space(Stretch(1.));
}
fn column(cx: &mut Context, build: impl FnOnce(&mut Context)) {
    VStack::new(cx, build)
        .class("hardware-module")
        .child_space(Pixels(CARD_PAD))
        .child_left(Stretch(1.))
        .child_right(Stretch(1.))
        .row_between(Pixels(SPACE_SM))
        .width(Stretch(1.));
}
pub fn build(cx: &mut Context) {
    VStack::new(cx, |cx| {
        heading(cx, "SOURCE ROUTING");
        HStack::new(cx, |cx| {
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
                column(cx, |cx| {
                    heading(cx, &format!("{name} {}", counts[kind.to_index()]));
                    build_knob_cell_with_readout(
                        cx,
                        Ui::params,
                        move |p| &p.layers()[i].gain,
                        "GAIN",
                        false,
                        KNOB_SOURCE,
                        CONTROL_H * 4.,
                    );
                    for target in DESTINATIONS {
                        let title = destination_label(target);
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
        })
        .col_between(Pixels(SPACE_MD))
        .height(Stretch(1.));
        Element::new(cx).class("route-divider").height(Pixels(1.));
        heading(cx, "FX LANE TOPOLOGY");
        HStack::new(cx, |cx| {
            for (index, title) in ["BUS A", "BUS B", "BUS C"].into_iter().enumerate() {
                let bus = ShynkickParams::display_lane(index);
                column(cx, |cx| {
                    HStack::new(cx, |cx| {
                        LedToggleSwitch::new(
                            cx,
                            Ui::params,
                            move |p| p.fx_bus_enabled_param(bus),
                            "",
                            "",
                        )
                        .size(Pixels(CONTROL_H));
                        heading(cx, title);
                        let _mute = button(cx, "M", CONTROL_H, move |cx| {
                            let params = Ui::params.get(cx);
                            let m = params.fx_bus_muted_param(bus);
                            set(Ui::gui.get(cx).as_ref(), m, !m.value())
                        })
                        .checked(Ui::params.map(move |p| p.fx_bus_muted_param(bus).value()));
                        #[cfg(feature = "ui-inspector")]
                        let _ = _mute.name(["route_mute_a", "route_mute_b", "route_mute_c"][index]);
                    })
                    .height(Pixels(HEADER_STRIP_H))
                    .width(Pixels(CONTROL_H * 6.));
                    HStack::new(cx, |cx| {
                        build_knob_cell_with_readout(
                            cx,
                            Ui::params,
                            move |p| &p.routing.rack_order()[bus].level,
                            "LEVEL",
                            false,
                            KNOB_SOURCE,
                            CONTROL_H * 4.,
                        );
                        build_knob_cell_with_readout(
                            cx,
                            Ui::params,
                            move |p| &p.routing.rack_order()[bus].pan,
                            "PAN",
                            true,
                            KNOB_SOURCE,
                            CONTROL_H * 4.,
                        );
                    })
                    .height(Auto)
                    .width(Auto);
                    for (n, label) in ["MASTER", "BUS A", "BUS B"]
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
                });
            }
        })
        .col_between(Pixels(SPACE_MD))
        .height(Stretch(1.));
    })
    .row_between(Pixels(SPACE_SM))
    .height(Stretch(1.));
}
