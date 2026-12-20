use super::*;
use LayerKindParam::*;
use jishyn_ui::widgets::LedToggleSwitchExt;
pub fn build(cx: &mut Context) {
    HStack::new(cx, |cx| {
        let params = Ui::params.get(cx);
        let layers = params.layers();
        let count = layers.iter().filter(|l| l.kind.value() != Off).count();
        Binding::new(cx, Ui::picker, move |cx, lens| {
            if lens.get(cx) && count < 6 {
                for (name, kind) in [
                    ("Oscillator", Osc),
                    ("Noise / Clap", NoiseClap),
                    ("Sampler", Sampler),
                ] {
                    button(cx, name, 120., move |cx| cx.emit(Action::Add(kind)));
                }
                button(cx, "Cancel", 70., |cx| cx.emit(Action::Picker));
                return;
            }
            HStack::new(cx, |cx| {
                let mut visible = 0;
                let mut numbers = [0; 4];
                for (i, l) in params.layers().iter().enumerate() {
                    let kind = l.kind.value();
                    let prefix = match kind {
                        Off => continue,
                        Osc => "OSC",
                        NoiseClap => "N/C",
                        Sampler => "SMP",
                    };
                    numbers[kind.to_index()] += 1;
                    if visible > 0 {
                        Element::new(cx).class("seg-tab-sep").width(Pixels(1.));
                    }
                    visible += 1;
                    let route = Ui::route.get(cx);
                    let active = Ui::focus.map(move |f| *f == i && !route);
                    HStack::new(cx, |cx| {
                        LedToggleSwitch::with_polarity(
                            cx,
                            Ui::params,
                            move |p| &p.layers()[i].mute,
                            "",
                            "",
                            true,
                        )
                        .inline()
                        .size(Pixels(CONTROL_H));
                        let title = format!("{prefix} {}", numbers[kind.to_index()]);
                        bold_label(cx, title.as_str(), "seg-tab-label")
                            .class("layer-action")
                            .on_press(move |cx| cx.emit(Action::Focus(i)))
                            .role(Role::Button)
                            .navigable(true)
                            .width(Stretch(1.))
                            .height(Stretch(1.));
                        bold_label(cx, "S", "layer-solo")
                            .class("layer-action")
                            .on_press(move |cx| {
                                let p = Ui::params.get(cx);
                                let solo = &p.layers()[i].solo;
                                set(Ui::gui.get(cx).as_ref(), solo, !solo.value())
                            })
                            .role(Role::Button)
                            .navigable(true)
                            .size(Pixels(CONTROL_H))
                            .toggle_class(
                                "solo-active",
                                Ui::params.map(move |p| p.layers()[i].solo.value()),
                            );
                        if count > 1 {
                            let _close = CrossButton::new(cx, move |cx| cx.emit(Action::Remove(i)))
                                .class("layer-action")
                                .size(Pixels(CONTROL_H));
                            #[cfg(feature = "ui-inspector")]
                            let _ = _close.name(
                                [
                                    "remove_1", "remove_2", "remove_3", "remove_4", "remove_5",
                                    "remove_6",
                                ][i],
                            );
                        }
                    })
                    .class("seg-tab-item")
                    .toggle_class("seg-tab-first", visible == 1)
                    .toggle_class("seg-tab-last", visible == count)
                    .toggle_class("seg-tab-active", active)
                    .child_left(Pixels(SPACE_XS))
                    .child_right(Pixels(SPACE_XS))
                    .height(Stretch(1.))
                    .width(Pixels(CONTROL_H * 5.5));
                }
            })
            .class("seg-tab-bar")
            .width(Auto)
            .height(Pixels(CONTROL_H + SPACE_SM));
            if count < 6 {
                button(cx, "+", 32., |cx| cx.emit(Action::Picker));
            }
        });
        Element::new(cx);
        button(cx, "ROUTE", 68., |cx| cx.emit(Action::Route)).checked(Ui::route);
    })
    .class("layer-strip")
    .height(Pixels(STANDALONE_FX_HEADER_H))
    .child_left(Pixels(CARD_PAD))
    .child_right(Pixels(CARD_PAD))
    .child_top(Stretch(1.))
    .child_bottom(Stretch(1.))
    .col_between(Pixels(SPACE_MD));
}
