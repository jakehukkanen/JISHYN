use super::*;
pub fn top(cx: &mut Context) {
    HStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            Element::new(cx).class("brand-pill");
            bold_label(cx, "SHYNKICK", "header-title").width(Auto);
        })
        .col_between(Pixels(SPACE_MD))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.))
        .width(Auto);
        Element::new(cx);
        use crate::worker::DialogGuard;
        Button::new(
            cx,
            |cx| {
                let reference = Ui::reference.get(cx);
                let Some(guard) = DialogGuard::acquire(&reference.picking) else {
                    return;
                };
                std::thread::spawn(move || {
                    let _guard = guard;
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Reference WAV", &["wav", "WAV"])
                        .pick_file()
                    {
                        reference.request(Some(path));
                    }
                });
            },
            |cx| bold_label(cx, Ui::reference.map(|r| r.label()), "tab-btn-label"),
        )
        .class("tab-btn")
        .checked(Ui::reference.map(|r| r.drop_hover.load(Ordering::Acquire)))
        .height(Pixels(CONTROL_H))
        .width(Pixels(CONTROL_H * 7.))
        .on_drop(ref_bar::drop_file)
        .on_geo_changed(|cx, _| {
            #[cfg(target_os = "linux")]
            {
                let b = cx.bounds();
                Ui::reference.get(cx).drop_bounds.lock().unwrap()[1] =
                    [b.x as i32, b.y as i32, b.w as i32, b.h as i32];
            }
        });
        ArrowButton::new(cx, |cx| cx.emit(Action::Preset(-1)), ArrowDir::Left)
            .class("tab-btn")
            .size(Pixels(CONTROL_H));
        Binding::new(cx, Ui::preset_rev, |cx, _| {
            let ui = cx.data::<Ui>().unwrap();
            let label = std::rc::Rc::new(ui.baseline.label(ui.params.clone()));
            Dropdown::new(
                cx,
                move |cx| {
                    let label = label.clone();
                    HStack::new(cx, move |cx| {
                        build_dropdown_trigger_labels(cx, Ui::params.map(move |_| label()))
                    })
                    .child_left(Pixels(SPACE_MD))
                    .child_right(Pixels(SPACE_MD))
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
            .class("tab-btn")
            .size(Pixels(CONTROL_H));
        button(cx, "SAVE", 54., |cx| cx.emit(Action::Save));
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
        build_header_knob_cell(cx, Ui::params, |p| &p.out_gain, "OUT", false);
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
        LedToggleSwitch::new(cx, Ui::params, |p| &p.keytrack, "KEYTRACK", "KEYTRACK")
            .width(Pixels(CONTROL_H * 4.))
            .height(Pixels(CONTROL_H));
        mini(cx, "ROOT");
        readout(cx, |p| &p.root_midi, 54.);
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
