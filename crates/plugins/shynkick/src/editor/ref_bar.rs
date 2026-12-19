use super::*;
use crate::worker::ReferenceSession;
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::sync::atomic::AtomicI32;

pub(super) fn drop_file(cx: &mut EventContext, data: DropData) {
    if let DropData::File(path) = data {
        Ui::reference.get(cx).request(Some(path));
    }
}

struct Adjustment {
    gain: bool,
    start: Option<(f32, i32)>,
}
fn control(r: &ReferenceSession, gain: bool) -> &AtomicI32 {
    if gain {
        &r.gain_tenths
    } else {
        &r.offset_tenths
    }
}
impl View for Adjustment {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e: &WindowEvent, meta| {
            let r = Ui::reference.get(cx);
            let value = control(&r, self.gain);
            let cursor = cx.mouse().cursorx - cx.mouse().cursory;
            match e {
                WindowEvent::MouseDown(MouseButton::Left) => {
                    self.start = Some((cursor, value.load(Ordering::Relaxed)));
                    cx.capture();
                }
                WindowEvent::MouseMove(..) if self.start.is_some() => {
                    let (x, v) = self.start.unwrap();
                    let (min, max) = if self.gain { (-240, 240) } else { (-500, 1000) };
                    let speed = if cx.modifiers().shift() {
                        1.
                    } else if self.gain {
                        2.
                    } else {
                        5.
                    };
                    value.store(
                        (v + ((cursor - x) * speed / cx.scale_factor()).round() as i32)
                            .clamp(min, max),
                        Ordering::Relaxed,
                    );
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                    value.store(0, Ordering::Relaxed);
                }
                WindowEvent::MouseUp(MouseButton::Left) => {
                    self.start = None;
                    cx.release();
                }
                _ => return,
            }
            cx.needs_redraw();
            meta.consume();
        });
    }
}
pub(super) fn build(cx: &mut Context) {
    let _bar = HStack::new(cx, |cx| {
        bold_label(cx, "REF", "mini-label")
            .width(Pixels(32.))
            .height(Pixels(CONTROL_H));
        Button::new(
            cx,
            |cx| {
                let reference = Ui::reference.get(cx);
                if reference.picking.swap(true, Ordering::AcqRel) {
                    return;
                }
                std::thread::spawn(move || {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Reference WAV", &["wav", "WAV"])
                        .pick_file()
                    {
                        reference.request(Some(path));
                    }
                    reference.picking.store(false, Ordering::Release);
                });
            },
            |cx| bold_label(cx, Ui::reference.map(|r| r.label()), "tab-btn-label"),
        )
        .class("tab-btn")
        .checked(Ui::reference.map(|r| r.drop_hover.load(Ordering::Acquire)))
        .height(Pixels(CONTROL_H))
        .width(Stretch(1.));
        build_segmented_tab_bar(
            cx,
            &[0, 1, 2],
            Ui::reference.map(|r| r.mode.load(Ordering::Relaxed)),
            |i| ["OVERLAY", "SPLIT", "OFF"][i],
            |cx, i| {
                Ui::reference.get(cx).mode.store(i, Ordering::Relaxed);
                cx.needs_redraw();
            },
        )
        .width(Pixels(183.))
        .height(Pixels(CONTROL_H));
        button(cx, "PITCH TRACE", 86., |cx| {
            Ui::reference
                .get(cx)
                .trace
                .fetch_xor(true, Ordering::Relaxed);
            cx.needs_redraw();
        })
        .checked(Ui::reference.map(|r| r.trace.load(Ordering::Relaxed)));
        for gain in [false, true] {
            Adjustment { gain, start: None }
                .build(cx, |cx| {
                    bold_label(
                        cx,
                        Ui::reference.map(move |r| {
                            let v = control(r, gain).load(Ordering::Relaxed) as f32 / 10.;
                            if gain {
                                format!("GAIN {v:+.1} dB")
                            } else {
                                format!("OFF {v:+.1} ms")
                            }
                        }),
                        "knob-readout-text",
                    )
                    .width(Stretch(1.))
                    .child_space(Stretch(1.))
                    .height(Stretch(1.))
                    .hoverable(false);
                })
                .class("knob-readout-box")
                .width(Pixels(99.))
                .height(Pixels(CONTROL_H))
                .cursor(CursorIcon::NsResize);
        }
        button(cx, "MATCH", 56., |cx| {
            let r = Ui::reference.get(cx);
            if let Some(analysis) = r.loaded() {
                let peak = Ui::wave.get(cx).peak();
                if peak > 0. && analysis.peak_linear > 0. {
                    let tenths = (200. * (peak / analysis.peak_linear).log10()).round();
                    r.gain_tenths
                        .store(tenths.clamp(-240., 240.) as i32, Ordering::Relaxed);
                    cx.needs_redraw();
                }
            }
        });
        button(cx, "REF A/B", 72., |cx| {
            let r = Ui::reference.get(cx);
            if r.loaded().is_some() {
                r.audition.fetch_xor(true, Ordering::AcqRel);
            }
        })
        .checked(Ui::reference.map(|r| r.audition.load(Ordering::Acquire)));
        CrossButton::new(cx, |cx| Ui::reference.get(cx).request(None)).size(Pixels(CONTROL_H));
    })
    .id("ref_bar")
    .on_drop(drop_file)
    .height(Pixels(CONTROL_H + SPACE_SM))
    .child_top(Stretch(1.))
    .child_bottom(Stretch(1.))
    .col_between(Pixels(SPACE_SM));
    #[cfg(feature = "ui-inspector")]
    let _ = _bar.name("ref_bar");
}
