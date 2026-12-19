use super::*;
pub fn top(cx: &mut Context) {
    row(cx, |cx| {
        bold_label(cx, "SHYNKICK", "header-title")
            .width(Pixels(140.))
            .height(Pixels(CONTROL_H * 1.5));
        ArrowButton::new(cx, |cx| cx.emit(Action::Preset(-1)), ArrowDir::Left)
            .size(Pixels(CONTROL_H));
        button(cx, crate::PRESET_NAME, 120., |cx| {
            cx.emit(Action::Preset(0))
        });
        ArrowButton::new(cx, |cx| cx.emit(Action::Preset(1)), ArrowDir::Right)
            .size(Pixels(CONTROL_H));
        button(cx, "Save", 54., |cx| cx.emit(Action::Save));
        button(cx, "A | B", 54., |cx| cx.emit(Action::Compare));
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
        button(cx, "*", CONTROL_H * 1.5, |cx| cx.emit(Action::Settings));
    });
}
pub fn footer(cx: &mut Context) {
    row(cx, |cx| {
        ArrowButton::new(
            cx,
            |cx| Ui::audition.get(cx).store(true, Ordering::Release),
            ArrowDir::Right,
        )
        .size(Pixels(CONTROL_H));
        bold_label(cx, "Vel", "tab-btn-label").width(Pixels(CONTROL_H * 1.6));
        nih_plug_vizia::widgets::ParamSlider::new(cx, Ui::params, |p| &p.audition_vel)
            .width(Pixels(CONTROL_H * 3.))
            .height(Pixels(CONTROL_H));
        bold_label(cx, "Loop", "tab-btn-label").width(Pixels(44.));
        for (i, label) in ["Off", "1/4", "2&4"].into_iter().enumerate() {
            button(cx, label, 46., move |cx| {
                set(
                    Ui::gui.get(cx).as_ref(),
                    &Ui::params.get(cx).loop_mode,
                    LoopPreviewParam::from_index(i),
                )
            })
            .checked(Ui::params.map(move |p| p.loop_mode.value().to_index() == i));
        }
        build_inline_pill_cell(cx, Ui::params, |p| &p.os, "OS", 4, 1.);
        build_inline_pill_cell(cx, Ui::params, |p| &p.keytrack, "Keytrack", 2, 1.);
        bold_label(cx, "Root", "tab-btn-label").width(Pixels(42.));
        nih_plug_vizia::widgets::ParamSlider::new(cx, Ui::params, |p| &p.root_midi)
            .width(Pixels(60.))
            .height(Pixels(CONTROL_H));
        bold_label(cx, "Out dB", "tab-btn-label")
            .width(Pixels(60.))
            .height(Pixels(CONTROL_H));
        nih_plug_vizia::widgets::ParamSlider::new(cx, Ui::params, |p| &p.out_gain)
            .width(Pixels(70.))
            .height(Pixels(CONTROL_H));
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
