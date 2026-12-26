//! Band pages, selectors and shared knob rows.
use super::*;

impl<P: ParametricEqUnitParams> ParametricEqPanel<P> {
    /// Mount only visible rows. Offscreen knobs would otherwise register drop targets
    /// over the footer and modulation source dock.
    pub(super) fn drawer(self: &Arc<Self>, cx: &mut Context) {
        const PER_PAGE: usize = 4;
        let host = self.clone();
        let mask = P::lens().map(|p| {
            (0..EQ_MAX_BANDS).fold(0u16, |mask, i| mask | ((p.band_state(i).used as u16) << i))
        });
        VStack::new(cx, move |cx| {
            Binding::new(cx, mask, move |cx, mask| {
                let mask = mask.get(cx);
                let pages: Vec<_> = (0..EQ_MAX_BANDS / PER_PAGE)
                    .filter(|page| mask & (0xf << (page * PER_PAGE)) != 0)
                    .collect();
                let first = pages.first().copied().unwrap_or(0);
                let current = EqState::selected.map(move |selection| {
                    selection
                        .filter(|i| mask & (1 << i) != 0)
                        .map_or(first, |i| i / PER_PAGE)
                });
                let paged = pages.len() > 1;
                let panel = host.clone();
                Binding::new(cx, current, move |cx, page| {
                    let start = page.get(cx) * PER_PAGE;
                    let pad = if paged { SPACE_SM } else { CARD_PAD };
                    for i in start..start + PER_PAGE {
                        if mask & (1 << i) == 0 {
                            continue;
                        }
                        VStack::new(cx, |cx| {
                            panel.band_header(cx, i, false);
                            panel.knobs(cx, Some(i), false);
                        })
                        .class("hardware-module")
                        .class("eq-row")
                        .child_space(Pixels(pad))
                        .row_between(Pixels(SPACE_SM))
                        .height(Pixels(CONTROL_H + EQ_ROW_H + SPACE_SM + 2. * pad));
                    }
                });
                if paged {
                    build_segmented_tab_bar(
                        cx,
                        &pages,
                        current,
                        |i| ["1–4", "5–8", "9–12", "13–16"][i],
                        move |cx, page| {
                            let start = page * PER_PAGE;
                            cx.emit(Action::Select(
                                (start..start + PER_PAGE).find(|i| mask & (1 << i) != 0),
                            ));
                        },
                    )
                    .height(Pixels(CONTROL_H));
                }
            });
        })
        .id("eq-drawer")
        .width(Pixels(EQ_DRAWER_W))
        .height(Stretch(1.))
        .row_between(Pixels(SPACE_XS))
        .child_right(Pixels(FX_LANE_SCROLL_GUTTER));
    }
    pub(super) fn choice<'a, T: Sync + 'static>(
        &self,
        cx: &'a mut Context,
        width: Units,
        items: &'static [(&'static str, T)],
        get: impl Fn(&P) -> usize + Send + Sync + Copy + 'static,
        set: impl Fn(&P, usize) + Send + Sync + Copy + 'static,
    ) -> Handle<'a, crate::controls::ScrollDropdown> {
        let p = self.params.clone();
        let change = move |cx: &mut EventContext, i| {
            set(&p, i);
            cx.emit(UiKitEvent::ModValChanged);
            cx.emit(PopupEvent::Close);
            cx.needs_redraw();
        };
        let scroll = change.clone();
        let values = self.params.clone();
        crate::controls::ScrollDropdown::new(
            cx,
            move |cx, step| {
                scroll(
                    cx,
                    (get(&values) as isize + step).rem_euclid(items.len() as isize) as usize,
                )
            },
            move |cx| {
                Dropdown::new(
                    cx,
                    move |cx| {
                        HStack::new(cx, move |cx| {
                            crate::controls::build_dropdown_trigger_labels(
                                cx,
                                P::lens().map(move |p| items[get(p)].0.to_owned()),
                            )
                        })
                    },
                    move |cx| {
                        VStack::new(cx, |cx| {
                            for (i, (label, _)) in items.iter().enumerate() {
                                let cb = change.clone();
                                bold_label(cx, *label, "dropdown-item")
                                    .on_press(move |cx| cb(cx, i));
                            }
                        })
                        .height(Auto);
                    },
                )
            },
        )
        .width(width)
        .height(Pixels(CONTROL_H))
    }
    pub(super) fn band_header(self: &Arc<Self>, cx: &mut Context, i: usize, wide: bool) {
        HStack::new(cx, |cx| {
            const BADGES: [&str; EQ_MAX_BANDS] = [
                "#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8", "#9", "#10", "#11", "#12", "#13",
                "#14", "#15", "#16",
            ];
            pill(
                cx,
                if wide { BADGES[i] } else { INDEX[i] },
                if wide { 34. } else { 24. },
                move |cx| cx.emit(Action::Select(Some(i))),
            )
            .toggle_class(
                "fx-subtab-active",
                EqState::selected.map(move |s| *s == Some(i)),
            );
            if self.params.global().is_none() {
                self.choice(
                    cx,
                    Stretch(1.),
                    EQ_SHAPE_ITEMS,
                    move |p| p.band_state(i).shape as usize,
                    move |p, j| {
                        let mut b = p.band_state(i);
                        b.shape = EQ_SHAPE_ITEMS[j].1.into();
                        p.write_band(i, b)
                    },
                );
                if wide {
                    self.choice(
                        cx,
                        Pixels(72.),
                        EQ_SLOPE_ITEMS,
                        move |p| p.band_state(i).slope as usize,
                        move |p, j| {
                            let mut b = p.band_state(i);
                            b.slope = EQ_SLOPE_ITEMS[j].1.into();
                            p.write_band(i, b)
                        },
                    );
                }
                self.choice(
                    cx,
                    Pixels(42.),
                    EQ_PLACEMENT_ITEMS,
                    move |p| p.band_state(i).placement as usize,
                    move |p, j| {
                        let mut b = p.band_state(i);
                        b.placement = EQ_PLACEMENT_ITEMS[j].1.into();
                        p.write_band(i, b)
                    },
                );
                let panel = self.clone();
                pill(cx, "S", CONTROL_H, move |cx| {
                    panel.edit_band(cx, i, |b| b.solo = !b.solo)
                })
                .toggle_class(
                    "fx-subtab-active",
                    P::lens().map(move |p| p.band_state(i).solo),
                );
                let panel = self.clone();
                pill(cx, "•", CONTROL_H, move |cx| {
                    panel.edit_band(cx, i, |b| b.enabled = !b.enabled)
                })
                .class("eq-enable")
                .toggle_class(
                    "fx-subtab-active",
                    P::lens().map(move |p| p.band_state(i).enabled),
                );
            } else {
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    move |p| p.band(i).unwrap().shape,
                    EQ_SHAPE_ITEMS,
                )
                .width(Stretch(1.))
                .height(Pixels(CONTROL_H));
                if wide {
                    build_enum_dropdown(
                        cx,
                        P::lens(),
                        self.params.clone(),
                        self.gui.clone(),
                        move |p| p.band(i).unwrap().slope,
                        EQ_SLOPE_ITEMS,
                    )
                    .width(Pixels(72.))
                    .height(Pixels(CONTROL_H));
                }
                build_enum_dropdown(
                    cx,
                    P::lens(),
                    self.params.clone(),
                    self.gui.clone(),
                    move |p| p.band(i).unwrap().placement,
                    EQ_PLACEMENT_ITEMS,
                )
                .width(Pixels(42.))
                .height(Pixels(CONTROL_H));
                let panel = self.clone();
                pill(cx, "S", CONTROL_H, move |cx| {
                    let s = panel.params.band(i).unwrap().solo;
                    panel.set(cx, s, !s.value())
                })
                .toggle_class(
                    "fx-subtab-active",
                    P::lens().map(move |p| p.band(i).unwrap().solo.value()),
                );
                LedToggleSwitch::new(cx, P::lens(), move |p| p.band(i).unwrap().enabled, "", "")
                    .width(Pixels(FX_UNIT_LED_W))
                    .height(Pixels(CONTROL_H));
            }
            let panel = self.clone();
            let delete = CrossButton::new(cx, move |cx| panel.remove(cx, i))
                .class("eq-delete-btn")
                .width(Pixels(CONTROL_H))
                .height(Pixels(CONTROL_H));
            if wide {
                delete.name("eq-delete");
            }
        })
        .height(Pixels(CONTROL_H))
        .width(if wide { Pixels(336.) } else { Stretch(1.) })
        .col_between(Pixels(SPACE_XS));
    }
    pub(super) fn knobs(&self, cx: &mut Context, band: Option<usize>, compact: bool) {
        let (titles, size) = if compact {
            (["SCALE", "GAIN", "MIX"], KNOB_FX_UNIT_2X2)
        } else if band.is_some() {
            (["FREQ", "GAIN", "Q"], EQ_KNOB)
        } else {
            (["SCALE", "OUT GAIN", "MIX"], EQ_GLOBAL_KNOB)
        };
        HStack::new(cx, |cx| {
            for (k, title) in titles.into_iter().enumerate() {
                VStack::new(cx, |cx| {
                    bold_label(cx, title, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    let idx = band.map_or(k, |i| 3 + i * 3 + k);
                    let target = self.params.mod_target(band, k);
                    let fmt: crate::widgets::ValueFormatter = Arc::new(move |n, _| eq_text(idx, n));
                    if let Some(i) = band
                        && self.params.global().is_none()
                    {
                        let read = self.params.clone();
                        let write = read.clone();
                        RotaryKnob::local(
                            cx,
                            move || read.band_state(i).normalized(k),
                            move |n| {
                                let mut b = write.band_state(i);
                                b.set_normalized(k, n);
                                write.write_band(i, b)
                            },
                            EqBandParams::default().normalized(k),
                            k == 1,
                            target,
                            fmt,
                        )
                    } else {
                        RotaryKnob::new_with_opt_mod_formatter(
                            cx,
                            P::lens(),
                            move |p| match band {
                                Some(i) => p.band(i).unwrap().values[k],
                                None => p.globals()[k],
                            },
                            k == 1 || (band.is_none() && k == 0),
                            target,
                            self.params.global().is_none().then_some(fmt),
                        )
                        .default_norm(self.params.global().is_none().then_some([0.75, 0.5, 1.][k]))
                    }
                    .enabled_by(self.params.clone(), move |p| {
                        band.is_none_or(|i| k != 1 || p.band_state(i).shape.has_gain())
                    })
                    .width(Pixels(size))
                    .height(Pixels(size))
                    .left(Stretch(1.))
                    .right(Stretch(1.));
                })
                .row_between(Pixels(SPACE_XS))
                .width(Stretch(1.));
            }
        })
        .width(if compact || band.is_some() {
            Stretch(1.)
        } else {
            Pixels(EQ_DRAWER_W)
        })
        .height(Pixels(if band.is_some() {
            EQ_ROW_H
        } else {
            size + KNOB_TITLE_H + SPACE_XS
        }));
    }
}
