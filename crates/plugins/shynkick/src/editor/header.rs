use super::*;
pub fn top(cx: &mut Context) {
    HStack::new(cx, |cx| {
        Element::new(cx).class("brand-pill");
        bold_label(cx, "SHYNKICK", "header-title")
            .width(Auto)
            .height(Pixels(CONTROL_H * 1.5));
        Element::new(cx);
        ArrowButton::new(cx, |cx| cx.emit(Action::Preset(-1)), ArrowDir::Left)
            .size(Pixels(CONTROL_H));
        Binding::new(cx, Ui::preset_rev, |cx, _| {
            let ui = cx.data::<Ui>().unwrap();
            let label = std::rc::Rc::new(ui.compare.baseline.label(ui.params.clone()));
            Dropdown::new(
                cx,
                move |cx| {
                    let label = label.clone();
                    bold_label(cx, Ui::params.map(move |_| label()), "tab-btn-label")
                        .width(Stretch(1.))
                        .height(Pixels(CONTROL_H))
                },
                |cx| {
                    for (i, name) in presets::NAMES.iter().enumerate() {
                        bold_label(cx, *name, "dropdown-item").on_press(move |cx| {
                            cx.emit(PopupEvent::Close);
                            cx.emit(Action::Factory(i));
                        });
                    }
                    bold_label(cx, "Load JSON…", "dropdown-item").on_press(|cx| {
                        cx.emit(PopupEvent::Close);
                        cx.emit(Action::Load);
                    });
                },
            )
            .width(Pixels(CONTROL_H * 10.))
            .height(Pixels(CONTROL_H));
        });
        ArrowButton::new(cx, |cx| cx.emit(Action::Preset(1)), ArrowDir::Right)
            .size(Pixels(CONTROL_H));
        button(cx, "SAVE", 54., |cx| cx.emit(Action::Save));
        button(cx, "A | B", 54., |cx| cx.emit(Action::Compare))
            .checked(Ui::compare.map(|c| c.side_b));
        Element::new(cx);
        ExportPad::default()
            .build(cx, |cx| {
                bold_label(cx, "DRAG WAV", "tab-btn-label").hoverable(false);
            })
            .class("tab-btn")
            .width(Pixels(88.))
            .height(Pixels(CONTROL_H));
        button(cx, "AUDITION", 82., |cx| {
            Ui::audition.get(cx).store(true, Ordering::Release)
        });
        let _gear = Button::new(
            cx,
            |cx| cx.emit(Action::Settings),
            |cx| {
                GearIcon::new(cx)
                    .size(Pixels(KNOB_READOUT_H))
                    .child_space(Stretch(1.))
            },
        )
        .class("fx-mb-side-btn")
        .size(Pixels(CONTROL_H + SPACE_XS));
        #[cfg(feature = "ui-inspector")]
        let _ = _gear.name("settings_button");
    })
    .class("header-bar")
    .height(Pixels(HEADER_H))
    .child_left(Pixels(SPACE_LG))
    .child_right(Pixels(SPACE_LG))
    .child_top(Stretch(1.))
    .child_bottom(Stretch(1.))
    .col_between(Pixels(SPACE_MD));
}
pub fn footer(cx: &mut Context) {
    use OversampleParam::*;
    strip(cx, |cx| {
        ArrowButton::new(
            cx,
            |cx| Ui::audition.get(cx).store(true, Ordering::Release),
            ArrowDir::Right,
        )
        .size(Pixels(CONTROL_H));
        mini(cx, "VEL");
        readout(cx, |p| &p.audition_vel, 54.);
        Element::new(cx);
        mini(cx, "LOOP");
        build_segmented_tab_bar(
            cx,
            &[0, 1, 2],
            Ui::params.map(|p| p.loop_mode.value().to_index()),
            |i| ["OFF", "1/4", "2&4"][i],
            |cx, i| {
                set(
                    Ui::gui.get(cx).as_ref(),
                    &Ui::params.get(cx).loop_mode,
                    LoopPreviewParam::from_index(i),
                )
            },
        )
        .width(Pixels(138.))
        .height(Pixels(CONTROL_H));
        Element::new(cx);
        mini(cx, "OS");
        build_enum_dropdown(
            cx,
            Ui::params,
            Ui::params.get(cx),
            Ui::gui.get(cx),
            |p| &p.os,
            &[("1x", X1), ("2x", X2), ("4x", X4), ("8x", X8)],
        )
        .width(Pixels(58.))
        .height(Pixels(CONTROL_H));
        Element::new(cx);
        button(cx, "KEYTRACK", 80., |cx| {
            let p = Ui::params.get(cx);
            set(Ui::gui.get(cx).as_ref(), &p.keytrack, !p.keytrack.value());
        })
        .checked(Ui::params.map(|p| p.keytrack.value()));
        mini(cx, "ROOT");
        readout(cx, |p| &p.root_midi, 54.);
        Element::new(cx);
        mini(cx, "OUT dB");
        readout(cx, |p| &p.out_gain, 64.);
    });
}
#[derive(Default)]
struct ExportPad {
    start: Option<(f32, f32)>,
}
impl View for ExportPad {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e: &WindowEvent, _| {
            let (x, y) = (cx.mouse().cursorx, cx.mouse().cursory);
            match e {
                WindowEvent::MouseDown(MouseButton::Left) => {
                    self.start = Some((x, y));
                    cx.capture();
                }
                WindowEvent::MouseMove(..)
                    if self.start.is_some_and(|(a, b)| {
                        (a - x).hypot(b - y) > SPACE_SM * cx.scale_factor()
                    }) =>
                {
                    self.start = None;
                    *Ui::library.get(cx).export.lock().unwrap() = Some(true);
                }
                WindowEvent::MouseUp(MouseButton::Left) => {
                    cx.release();
                    if self.start.take().is_some() {
                        *Ui::library.get(cx).export.lock().unwrap() = Some(false);
                    }
                }
                _ => {}
            }
        });
    }
}
