use super::*;
use crate::config::ShynkickConfig;
pub(super) fn overlay(
    cx: &mut Context,
    title: &'static str,
    close: Action,
    build: impl FnOnce(&mut Context),
) {
    ZStack::new(cx, |cx| {
        VStack::new(cx, |cx| {
            row(cx, |cx| {
                bold_label(cx, title, "header-title").height(Pixels(CONTROL_H * 1.5));
                Element::new(cx);
                let _close = CrossButton::new(cx, move |cx| cx.emit(close.clone()))
                    .size(Pixels(CONTROL_H))
                    .id("overlay_close");
                #[cfg(feature = "ui-inspector")]
                let _ = _close.name("overlay_close");
            });
            build(cx);
        })
        .class("section-panel")
        .child_space(Pixels(SPACE_LG * 2.))
        .row_between(Pixels(SPACE_SM))
        .width(Pixels(CONTROL_H * 32.))
        .height(Pixels(CONTROL_H * 25.))
        .space(Stretch(1.));
    })
    .position_type(PositionType::SelfDirected)
    .size(Percentage(100.));
}
fn caption(cx: &mut Context, text: &str) {
    bold_label(cx, text, "tab-btn-label")
        .height(Pixels(CONTROL_H))
        .width(Pixels(CONTROL_H * 9.));
}
fn choice(
    cx: &mut Context,
    label: &str,
    selected: impl Fn(&ShynkickConfig) -> bool + Send + Sync + 'static,
    change: impl Fn(&mut ShynkickConfig) + Send + Sync + 'static,
) {
    button(cx, label, CONTROL_H * 7., move |cx| {
        Ui::library.get(cx).update(&change)
    })
    .checked(Ui::library.map(move |l| selected(&l.config.lock().unwrap())));
}
pub fn mount(cx: &mut Context) {
    Binding::new(cx, Ui::settings, |cx, open| {
        if !open.get(cx) {
            return;
        }
        overlay(cx, "Settings", Action::Settings, |cx| {
            caption(cx, "Sample Library Root Folder");
            row(cx, |cx| {
                Label::new(
                    cx,
                    Ui::library.map(|l| {
                        l.config
                            .lock()
                            .unwrap()
                            .root()
                            .map_or_else(|| "Choose folder".into(), |p| p.display().to_string())
                    }),
                )
                .width(Stretch(1.))
                .height(Pixels(CONTROL_H))
                .text_wrap(false)
                .overflow(Overflow::Hidden);
                button(cx, "Browse", CONTROL_H * 4., |cx| {
                    Ui::library.get(cx).browse.store(true, Ordering::Release);
                });
                button(cx, "Scan", CONTROL_H * 3., |cx| {
                    Ui::library.get(cx).scan.store(true, Ordering::Release)
                });
            });
            Label::new(cx, Ui::library.map(|l| l.status.lock().unwrap().clone()))
                .height(Pixels(CONTROL_H));
            caption(cx, "Audio & Export");
            for live in [true, false] {
                row(cx, move |cx| {
                    caption(
                        cx,
                        if live {
                            "Live oversampling"
                        } else {
                            "Render oversampling"
                        },
                    );
                    for factor in [1, 2, 4, 8] {
                        button(cx, format!("{factor}x"), CONTROL_H * 3., move |cx| {
                            Ui::library.get(cx).update(|c| {
                                if live {
                                    c.default_os_live = factor
                                } else {
                                    c.default_os_render = factor
                                }
                            });
                            if live {
                                set(
                                    Ui::gui.get(cx).as_ref(),
                                    &Ui::params.get(cx).os,
                                    OversampleParam::from_index(factor.trailing_zeros() as usize),
                                );
                            }
                        })
                        .checked(Ui::library.map(move |l| {
                            let c = l.config.lock().unwrap();
                            factor
                                == if live {
                                    c.default_os_live
                                } else {
                                    c.default_os_render
                                }
                        }));
                    }
                });
            }
            row(cx, |cx| {
                caption(cx, "24-bit WAV");
                choice(
                    cx,
                    "Normalize -0.3 dB",
                    |c| c.export_normalize_db.is_some(),
                    |c| c.export_normalize_db = c.export_normalize_db.is_none().then_some(-0.3),
                );
                choice(
                    cx,
                    "Auto-trim",
                    |c| c.export_trim_silence,
                    |c| c.export_trim_silence = !c.export_trim_silence,
                );
            });
            row(cx, |cx| {
                caption(cx, "Preset samples");
                choice(
                    cx,
                    "Relative Path",
                    |c| !c.preset_embed_samples,
                    |c| c.preset_embed_samples = false,
                );
                choice(
                    cx,
                    "Embed in Preset",
                    |c| c.preset_embed_samples,
                    |c| c.preset_embed_samples = true,
                );
            });
            caption(cx, "Interface");
            row(cx, |cx| {
                caption(cx, "UI Scale");
                build_ui_scale_picker(cx)
                    .width(Pixels(CONTROL_H * 4.))
                    .height(Pixels(CONTROL_H));
                bold_label(cx, "Theme", "tab-btn-label").width(Pixels(CONTROL_H * 4.));
                build_theme_picker(cx)
                    .width(Pixels(CONTROL_H * 10.))
                    .height(Pixels(CONTROL_H));
            });
        });
    });
}
