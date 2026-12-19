use super::*;
use LayerKindParam::*;
struct Meter(Arc<ShynkickTelemetry>, usize, std::cell::Cell<f32>);
impl View for Meter {
    fn draw(&self, cx: &mut DrawContext, c: &mut Canvas) {
        let b = cx.bounds();
        let pal = theme::current_palette(cx);
        let level = self.0.take_peak(self.1).max(self.2.get() * 0.9).min(1.);
        self.2.set(level);
        for (v, col) in [(1., &pal.surface_mid), (level, &pal.accent_primary)] {
            if v * b.w < 1. {
                continue;
            }
            let mut path = vg::Path::new();
            path.rect(b.x, b.y, b.w * v, b.h);
            c.fill_path(&path, &vg::Paint::color(theme::vg_color(col, 255)));
        }
    }
}
pub fn build(cx: &mut Context) {
    strip(cx, |cx| {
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
                VStack::new(cx, |cx| {
                    HStack::new(cx, |cx| {
                        Button::new(
                            cx,
                            move |cx| {
                                let p = Ui::params.get(cx);
                                let m = &p.layers()[i].mute;
                                set(Ui::gui.get(cx).as_ref(), m, !m.value());
                            },
                            move |cx| {
                                bold_label(
                                    cx,
                                    Ui::params.map(move |p| {
                                        if p.layers()[i].mute.value() {
                                            "○"
                                        } else {
                                            "●"
                                        }
                                    }),
                                    "tab-btn-label",
                                )
                            },
                        )
                        .class("tab-btn")
                        .size(Pixels(CONTROL_H));
                        button(
                            cx,
                            format!("{prefix} {}", numbers[kind.to_index()]),
                            60.,
                            move |cx| cx.emit(Action::Focus(i)),
                        )
                        .checked(Ui::focus.map(move |f| *f == i));
                        if count > 1 {
                            let _close = CrossButton::new(cx, move |cx| cx.emit(Action::Remove(i)))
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
                    .height(Pixels(CONTROL_H));
                    Meter(Ui::live.get(cx), i, Default::default())
                        .build(cx, |_| {})
                        .width(Stretch(1.))
                        .height(Pixels(SPACE_SM))
                        .hoverable(false);
                })
                .width(Pixels(CONTROL_H * 5.))
                .height(Pixels(CONTROL_H + SPACE_MD))
                .row_between(Pixels(SPACE_XS));
            }
            if count < 6 {
                button(cx, "+", 32., |cx| cx.emit(Action::Picker));
            }
        });
        Element::new(cx);
        button(cx, "ROUTE", 68., |cx| cx.emit(Action::Route)).checked(Ui::route);
    });
}
