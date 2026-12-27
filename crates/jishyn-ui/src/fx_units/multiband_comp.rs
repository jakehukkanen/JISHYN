//! Shared multiband dynamics card and workstation.
use super::{comp::default_norm, params::MbBandCountParam as Count};
use crate::{
    controls::{bold_label, build_named_segmented_tab_bar, build_segmented_tab_bar},
    fx_rack::{FxRackEvent, ModHook},
    scopes::DynamicsHistoryScope,
    shell::{UiKitEvent, ensure_canvas_bold_font},
    theme,
    tokens::*,
    widgets::{KnobDimExt, RotaryKnob, TransferCurveEditor, TransferCurveEvent, ValueFormatter},
};
use jishyn_dsp::{
    CurveDynamicsMode as Mode, CurvePolarityMode as Pol, DetectorFilterMode as Filter,
    FxSlotParams, FxType, MbBandSettings, MbCompTelemetry, ModDestination, TransferCurve,
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use std::{
    cell::Cell,
    sync::{Arc, atomic::Ordering::Relaxed},
};

pub trait MbCompUnitParams<P: Send + Sync + 'static>: Copy + Send + Sync + 'static {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone;
    fn count(self, p: &P) -> &EnumParam<Count>;
    fn global(self, p: &P, k: usize) -> &FloatParam;
    fn external(self, _p: &P) -> Option<[&BoolParam; 2]> {
        None
    }
    fn band(self, p: &P, i: usize) -> MbBandSettings;
    fn write(self, p: &P, i: usize, b: MbBandSettings, gui: &dyn GuiContext);
    fn knob(self, p: &P, i: usize, k: usize) -> Option<&FloatParam>;
}

pub struct MbCompPanel<P, A> {
    pub params: Arc<P>,
    pub gui: Arc<dyn GuiContext>,
    pub adapter: A,
    pub meters: Arc<MbCompTelemetry>,
    pub tabs: Option<Arc<dyn super::MultibandTabHost>>,
    pub targets: Option<([ModDestination; 12], ModHook, u8)>,
}

/// The rack exposes four output trims and three master controls in addition to globals.
pub fn band_target(i: usize, k: usize) -> Option<usize> {
    match (i, k) {
        (0..=3, 4) => Some(5 + i),
        (4, 0) => Some(9),
        (4, 4) => Some(10),
        (4, 3) => Some(11),
        _ => None,
    }
}

#[derive(Lens)]
struct Selection {
    band: usize,
}
struct Select(usize);
impl Model for Selection {
    fn event(&mut self, _: &mut EventContext, event: &mut Event) {
        event.map(|a: &Select, meta| {
            self.band = a.0;
            meta.consume();
        });
    }
}
#[derive(Clone, Copy, PartialEq)]
struct Snapshot(TransferCurve);
impl Data for Snapshot {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl<P: Send + Sync + 'static, A: MbCompUnitParams<P>> MbCompPanel<P, A> {
    fn update(&self, i: usize, f: impl FnOnce(&mut MbBandSettings)) {
        let mut b = self.adapter.band(&self.params, i);
        f(&mut b);
        self.adapter.write(&self.params, i, b, self.gui.as_ref());
    }
    fn count_bar(self: &Arc<Self>, cx: &mut Context) {
        let a = self.adapter;
        let panel = self.clone();
        build_named_segmented_tab_bar(
            cx,
            &[Count::Three, Count::Four],
            A::lens().map(move |p| a.count(p).value()),
            |v| {
                if v == Count::Three {
                    "3-BAND"
                } else {
                    "4-BAND"
                }
            },
            move |cx, v| {
                let setter = ParamSetter::new(panel.gui.as_ref());
                let param = a.count(&panel.params);
                setter.begin_set_parameter(param);
                setter.set_parameter(param, v);
                setter.end_set_parameter(param);
                cx.emit(UiKitEvent::ModValChanged);
            },
            |v| match v {
                Count::Three => Some("mbc-three"),
                Count::Four => Some("mbc-four"),
            },
        )
        .height(Pixels(CONTROL_H))
        .width(Stretch(1.));
    }
    fn tabs(&self, cx: &mut Context, compact: bool, four: bool) {
        let mut tabs = vec![0, 1, 2];
        if four {
            tabs.push(3);
        }
        tabs.push(4);
        if compact {
            tabs.push(5);
        }
        let host = self.tabs.clone();
        build_named_segmented_tab_bar(
            cx,
            &tabs,
            Selection::band,
            move |i| {
                [
                    "1",
                    "2",
                    "3",
                    "4",
                    if compact { "M" } else { "MSTR" },
                    "XOV",
                ][i]
            },
            move |cx, i| {
                if compact && let Some(host) = &host {
                    host.set_mb_tab(i as u8);
                }
                cx.emit(Select(i));
            },
            |i| {
                Some(
                    [
                        "mbc-band-1",
                        "mbc-band-2",
                        "mbc-band-3",
                        "mbc-band-4",
                        "mbc-master",
                        "mbc-xov",
                    ][i],
                )
            },
        )
        .class("mbc-tabs")
        .height(Pixels(PILL_H))
        .width(Stretch(1.));
    }
    fn toggle(
        self: &Arc<Self>,
        cx: &mut Context,
        i: usize,
        title: &'static str,
        read: fn(&MbBandSettings) -> bool,
        change: fn(&mut MbBandSettings),
    ) {
        let a = self.adapter;
        let host = self.clone();
        let disabled = i == 4 && title == "SOLO";
        Button::new(
            cx,
            move |cx| {
                if disabled {
                    return;
                }
                host.update(i, change);
                cx.emit(UiKitEvent::ModValChanged);
            },
            move |cx| bold_label(cx, title, "fx-subtab-lbl").hoverable(false),
        )
        .class("fx-mb-side-btn")
        .disabled(disabled)
        .opacity(if disabled { 0.4 } else { 1. })
        .toggle_class(
            "fx-subtab-active",
            A::lens().map(move |p| read(&a.band(p, i))),
        )
        .width(Stretch(1.))
        .height(Pixels(CONTROL_H));
    }
    fn modes(self: &Arc<Self>, cx: &mut Context, i: usize, compact: bool) {
        let a = self.adapter;
        let host = self.clone();
        let width = if compact { Pixels(74.) } else { Stretch(2.) };
        build_named_segmented_tab_bar(
            cx,
            &[false, true],
            A::lens().map(move |p| a.band(p, i).mode == Mode::Shape),
            |v| if v { "SHP" } else { "COMP" },
            move |cx, v| {
                host.update(i, |b| b.mode = if v { Mode::Shape } else { Mode::Comp });
                cx.emit(UiKitEvent::ModValChanged);
            },
            |v| match (compact, v) {
                (true, true) => Some("mbc-card-shape"),
                (true, false) => Some("mbc-card-comp"),
                (false, true) => Some("mbc-shape"),
                (false, false) => Some("mbc-comp"),
            },
        )
        .width(width)
        .height(Pixels(CONTROL_H));
        let host = self.clone();
        build_named_segmented_tab_bar(
            cx,
            &[false, true],
            A::lens().map(move |p| a.band(p, i).polarity == Pol::Asym),
            |v| if v { "ASYM" } else { "SYM" },
            move |cx, v| {
                host.update(i, |b| b.polarity = if v { Pol::Asym } else { Pol::Sym });
                cx.emit(UiKitEvent::ModValChanged);
            },
            |v| (!compact).then_some(if v { "mbc-asym" } else { "mbc-sym" }),
        )
        .disabled(A::lens().map(move |p| a.band(p, i).mode == Mode::Comp))
        .opacity(A::lens().map(move |p| {
            if a.band(p, i).mode == Mode::Comp {
                0.4
            } else {
                1.
            }
        }))
        .width(width)
        .height(Pixels(CONTROL_H));
    }
    fn editor(self: &Arc<Self>, cx: &mut Context, i: usize, slot: Option<(usize, usize)>) {
        let a = self.adapter;
        let host = self.clone();
        Binding::new(
            cx,
            A::lens().map(move |p| {
                let b = a.band(p, i);
                (b.mode as u8) * 2 + b.polarity as u8
            }),
            move |cx, _| {
                let b = a.band(&host.params, i);
                let panel = host.clone();
                let editor = TransferCurveEditor::new(
                    cx,
                    b.curve,
                    b.mode,
                    b.polarity,
                    slot.is_none(),
                    host.meters.bands[i].clone(),
                    move |cx, event| match event {
                        TransferCurveEvent::Changed(c) => {
                            panel.update(i, |b| b.curve = *c);
                            cx.emit(UiKitEvent::ModValChanged);
                        }
                        TransferCurveEvent::OpenPopout => {
                            if let Some((bus, slot)) = slot {
                                cx.emit(FxRackEvent::OpenFxPopout(bus, slot));
                            }
                        }
                    },
                );
                let editor = if slot.is_some() {
                    editor
                        .name("mbcomp-preview")
                        .height(Pixels(FX_UNIT_SCOPE_TALL_H))
                } else {
                    editor
                };
                editor.bind(
                    A::lens().map(move |p| Snapshot(a.band(p, i).curve)),
                    |handle, lens| {
                        let curve = lens.get(&handle).0;
                        handle.modify(move |editor| editor.sync_curve(curve));
                    },
                );
            },
        );
    }
    fn knob(self: &Arc<Self>, cx: &mut Context, band: Option<usize>, k: usize) {
        let a = self.adapter;
        let ty = if band.is_some() {
            FxType::Comp
        } else {
            FxType::MultibandComp
        };
        let dest = match band {
            Some(i) => band_target(i, k),
            None => Some(k),
        };
        let target = self
            .targets
            .as_ref()
            .and_then(|(d, h, t)| dest.map(|n| (d[n], h.clone(), *t)));
        let default = if band.is_some() {
            default_norm(k)
        } else if k == 4 {
            0.5
        } else {
            FxSlotParams::default_params_for_type(ty)[k]
        };
        let bipolar = if band.is_some() {
            matches!(k, 0 | 4 | 7)
        } else {
            k == 4
        };
        let fmt: ValueFormatter =
            Arc::new(move |n, _| super::format_fx_slot_param_value(ty, false, 0, k, n));
        VStack::new(cx, |cx| {
            bold_label(
                cx,
                super::fx_slot_param_label(ty, false, false, 0, k),
                "knob-title",
            )
            .height(Pixels(KNOB_TITLE_H))
            .width(Stretch(1.))
            .child_space(Stretch(1.));
            if let Some(i) = band
                && a.knob(&self.params, i, k).is_none()
            {
                let read = self.clone();
                let write = self.clone();
                RotaryKnob::local(
                    cx,
                    move || a.band(&read.params, i).values[k],
                    move |n| write.update(i, |b| b.values[k] = n),
                    default,
                    bipolar,
                    target,
                    fmt,
                )
            } else {
                RotaryKnob::new_with_opt_mod_formatter(
                    cx,
                    A::lens(),
                    move |p| match band {
                        Some(i) => a.knob(p, i, k).unwrap(),
                        None => a.global(p, k),
                    },
                    bipolar,
                    target,
                    Some(fmt),
                )
                .default_norm(Some(default))
            }
            .size(Pixels(KNOB_FX_UNIT_2X2))
            .left(Stretch(1.))
            .right(Stretch(1.));
        })
        .class("knob-cell")
        .width(Stretch(1.))
        .row_between(Pixels(SPACE_XS));
    }
    fn scope(self: &Arc<Self>, cx: &mut Context) {
        Xover {
            panel: self.clone(),
            drag: None,
            font: Cell::new(None),
        }
        .build(cx, |_| {})
        .name("mbcomp-xover")
        .cursor(CursorIcon::Hand)
        .height(Pixels(FX_UNIT_SCOPE_TALL_H))
        .width(Stretch(1.));
    }
    fn card(self: &Arc<Self>, cx: &mut Context, i: usize, four: bool, bus: usize, slot: usize) {
        HStack::new(cx, |cx| {
            if i == 5 {
                self.count_bar(cx);
            } else {
                self.modes(cx, i, true);
            }
            Button::new(
                cx,
                move |cx| cx.emit(FxRackEvent::OpenFxPopout(bus, slot)),
                |cx| bold_label(cx, "EDIT", "fx-subtab-lbl").hoverable(false),
            )
            .name("mbc-edit")
            .class("fx-mb-side-btn")
            .height(Pixels(CONTROL_H))
            .width(if i == 5 { Pixels(38.) } else { Stretch(1.) });
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_XS));
        if i == 5 {
            self.scope(cx);
        } else {
            self.editor(cx, i, Some((bus, slot)));
        }
        for row in 0..2 {
            HStack::new(cx, |cx| {
                if i == 5 {
                    for k in if row == 0 {
                        0..if four { 3 } else { 2 }
                    } else {
                        3..5
                    } {
                        self.knob(cx, None, k);
                    }
                } else if row == 0 {
                    for k in [0, 4, 3] {
                        self.knob(cx, Some(i), k);
                    }
                } else {
                    for k in [1, 2] {
                        self.knob(cx, Some(i), k);
                    }
                    VStack::new(cx, |cx| {
                        self.toggle(cx, i, "SOLO", |b| b.solo, |b| b.solo = !b.solo);
                        self.toggle(cx, i, "BYP", |b| !b.enabled, |b| b.enabled = !b.enabled);
                    })
                    .width(Stretch(1.))
                    .row_between(Pixels(SPACE_SM))
                    .child_top(Stretch(1.))
                    .child_bottom(Stretch(1.));
                }
            })
            .class("fx-unit-2x2")
            .height(Pixels(FX_UNIT_KNOB_ROW_2X2_H));
        }
    }
    fn deck(self: &Arc<Self>, cx: &mut Context, i: usize, four: bool) {
        let a = self.adapter;
        HStack::new(cx, |cx| {
            self.toggle(cx, i, "SOLO", |b| b.solo, |b| b.solo = !b.solo);
            self.toggle(cx, i, "MUTE", |b| b.mute, |b| b.mute = !b.mute);
            self.toggle(cx, i, "BYP", |b| !b.enabled, |b| b.enabled = !b.enabled);
            self.modes(cx, i, false);
            self.toggle(cx, i, "DC", |b| b.dc, |b| b.dc = !b.dc);
            let host = self.clone();
            build_segmented_tab_bar(
                cx,
                &[0u8, 1, 2, 3],
                A::lens().map(move |p| a.band(p, i).filter as u8),
                |v| ["OFF", "HP", "BP", "LP"][v as usize],
                move |cx, v| {
                    host.update(i, |b| {
                        b.filter = [Filter::Off, Filter::Hp, Filter::Bp, Filter::Lp][v as usize]
                    });
                    cx.emit(UiKitEvent::ModValChanged);
                },
            )
            .width(Stretch(3.))
            .height(Pixels(CONTROL_H));
        })
        .height(Pixels(CONTROL_H))
        .col_between(Pixels(SPACE_SM));
        self.editor(cx, i, None);
        let meters = self.meters.bands[i].clone();
        Binding::new(
            cx,
            A::lens().map(move |p| a.band(p, i).curve.floor as u8),
            move |cx, _| {
                let floor = a.band(&A::lens().get(cx), i).curve.floor;
                DynamicsHistoryScope::for_band(cx, meters.clone(), floor)
                    .height(Pixels(FX_UNIT_SCOPE_H));
            },
        );
        HStack::new(cx, |cx| {
            for k in [0, 4, 1, 2, 8, 5, 10, 6, 3, 9, 7] {
                self.knob(cx, Some(i), k);
            }
        })
        .class("fx-unit-2x2")
        .height(Pixels(FX_UNIT_KNOB_ROW_2X2_H));
        HStack::new(cx, |cx| {
            for k in 0..if four { 3 } else { 2 } {
                self.knob(cx, None, k);
            }
            Element::new(cx).width(Stretch(2.));
            if a.external(&self.params).is_some() {
                for (n, title) in ["EXT SC", "SC LISTEN"].into_iter().enumerate() {
                    super::build_fx_toggle_btn(
                        cx,
                        A::lens(),
                        self.params.clone(),
                        self.gui.clone(),
                        title,
                        move |p| a.external(p).unwrap()[n],
                    );
                }
            }
            for k in [4, 3] {
                self.knob(cx, None, k);
            }
        })
        .class("fx-unit-2x2")
        .col_between(Pixels(SPACE_SM))
        .height(Pixels(FX_UNIT_KNOB_ROW_2X2_H));
    }
}

fn build<P: Send + Sync + 'static, A: MbCompUnitParams<P>>(
    cx: &mut Context,
    panel: &Arc<MbCompPanel<P, A>>,
    slot: Option<(usize, usize)>,
) {
    let a = panel.adapter;
    let panel = panel.clone();
    let compact = slot.is_some();
    Binding::new(
        cx,
        A::lens().map(move |p| a.count(p).value() == Count::Four),
        move |cx, four| {
            let four = four.get(cx);
            VStack::new(cx, |cx| {
                let mut band = panel.tabs.as_ref().map_or(0, |t| t.mb_tab() as usize);
                if band > 5 || (!four && band == 3) || (!compact && band == 5) {
                    band = 0;
                }
                Selection { band }.build(cx);
                if compact {
                    panel.tabs(cx, true, four);
                } else {
                    panel.scope(cx);
                    HStack::new(cx, |cx| {
                        panel.count_bar(cx);
                        Element::new(cx).width(Stretch(0.5));
                        panel.tabs(cx, false, four);
                    })
                    .height(Pixels(CONTROL_H))
                    .col_between(Pixels(SPACE_MD));
                }
                let host = panel.clone();
                Binding::new(cx, Selection::band, move |cx, i| {
                    let i = i.get(cx);
                    if let Some((bus, slot)) = slot {
                        host.card(cx, i, four, bus, slot);
                    } else {
                        host.deck(cx, i, four);
                    }
                });
            })
            .class("mbc-card")
            .height(if compact { Auto } else { Stretch(1.) })
            .width(if compact {
                Pixels(FX_UNIT_W - 2. * CARD_PAD)
            } else {
                Stretch(1.)
            })
            // Auto inherits the chassis padding, leaving room for stretched cells to round.
            .left(if compact { Stretch(1.) } else { Auto })
            .right(if compact { Stretch(1.) } else { Auto })
            .row_between(Pixels(SPACE_SM));
        },
    );
}
pub fn build_mb_comp_fx_unit<P: Send + Sync + 'static, A: MbCompUnitParams<P>>(
    cx: &mut Context,
    panel: &Arc<MbCompPanel<P, A>>,
    bus: usize,
    slot: usize,
) {
    build(cx, panel, Some((bus, slot)));
}
pub fn build_mb_comp_workstation_body<P: Send + Sync + 'static, A: MbCompUnitParams<P>>(
    cx: &mut Context,
    panel: &Arc<MbCompPanel<P, A>>,
) {
    build(cx, panel, None);
}

struct Xover<P, A> {
    panel: Arc<MbCompPanel<P, A>>,
    drag: Option<usize>,
    font: Cell<Option<vg::FontId>>,
}
impl<P: Send + Sync + 'static, A: MbCompUnitParams<P>> Xover<P, A> {
    fn positions(&self, b: BoundingBox) -> ([f32; 3], usize) {
        let p = &self.panel;
        let v = |k| p.adapter.global(&p.params, k).value();
        let config = jishyn_dsp::MbCurveCompParams {
            xover_hz: [
                jishyn_dsp::mb_comp_xover1_hz(v(0)),
                jishyn_dsp::mb_comp_xover2_hz(v(1)),
                jishyn_dsp::mb_comp_xover3_hz(v(2)),
            ],
            ..Default::default()
        };
        let sr = f32::from_bits(p.meters.spectrum.sample_rate.load(Relaxed));
        (
            config
                .ordered_hz(sr)
                .map(|hz| b.x + b.w * (hz / 20.).log(1000.)),
            if p.adapter.count(&p.params).value() == Count::Four {
                3
            } else {
                2
            },
        )
    }
}
impl<P: Send + Sync + 'static, A: MbCompUnitParams<P>> View for Xover<P, A> {
    fn element(&self) -> Option<&'static str> {
        Some("mbcomp-xover")
    }
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let b = cx.bounds();
            let p = &self.panel;
            let setter = ParamSetter::new(p.gui.as_ref());
            let param = |i| p.adapter.global(&p.params, i);
            match e {
                WindowEvent::MouseDown(MouseButton::Left) => {
                    let (xs, n) = self.positions(b);
                    let dist = |i: usize| (xs[i] - cx.mouse().cursorx).abs();
                    if let Some(i) = (0..n).min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
                        && dist(i) < 12. * cx.scale_factor()
                    {
                        self.drag = Some(i);
                        setter.begin_set_parameter(param(i));
                        cx.capture();
                        meta.consume();
                    }
                }
                WindowEvent::MouseMove(x, _) => {
                    if let Some(i) = self.drag {
                        let hz = 20. * 1000f32.powf(((*x - b.x) / b.w.max(1.)).clamp(0., 1.));
                        let v = match i {
                            0 => jishyn_dsp::mb_comp_xover1_to_norm(hz),
                            1 => jishyn_dsp::mb_comp_xover2_to_norm(hz),
                            _ => jishyn_dsp::mb_comp_xover3_to_norm(hz),
                        };
                        setter.set_parameter(param(i), v);
                        cx.emit(UiKitEvent::ModValChanged);
                        meta.consume();
                    }
                }
                WindowEvent::MouseUp(MouseButton::Left) => {
                    if let Some(i) = self.drag.take() {
                        setter.end_set_parameter(param(i));
                        cx.release();
                        meta.consume();
                    }
                }
                _ => {}
            }
        });
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let pal = theme::current_palette(cx);
        let meters = &self.panel.meters;
        let (xs, n) = self.positions(b);
        canvas.save();
        canvas.intersect_scissor(b.x, b.y, b.w, b.h);
        let rect = |canvas: &mut Canvas, x, y, w, h, color: &str, alpha| {
            let mut path = vg::Path::new();
            path.rect(x, y, w, h);
            canvas.fill_path(&path, &vg::Paint::color(theme::vg_color(color, alpha)));
        };
        rect(canvas, b.x, b.y, b.w, b.h, &pal.text_muted, 20);
        let mut trace = vg::Path::new();
        trace.move_to(b.x, b.y + b.h);
        let bins = &meters.spectrum.post_bins;
        for (i, v) in bins.iter().enumerate() {
            let db = f32::from_bits(v.load(Relaxed));
            trace.line_to(
                b.x + b.w * i as f32 / (bins.len() - 1) as f32,
                b.y + b.h * (-db / 90.).clamp(0., 1.),
            );
        }
        trace.line_to(b.x + b.w, b.y + b.h);
        trace.close();
        canvas.fill_path(
            &trace,
            &vg::Paint::color(theme::vg_color(&pal.accent_primary, 130)),
        );
        let mut left = b.x;
        for (i, right) in xs[..n].iter().copied().chain([b.x + b.w]).enumerate() {
            let gr = meters.bands[i].levels_db()[3].max(0.);
            rect(
                canvas,
                left,
                b.y,
                right - left,
                b.h * (gr / 24.).min(1.),
                &pal.accent_gold,
                90,
            );
            if right - left > 60. * d
                && let Some(font) = ensure_canvas_bold_font(canvas, &self.font)
            {
                let mut paint = vg::Paint::color(theme::vg_color(&pal.accent_gold, 255));
                paint.set_font(&[font]);
                paint.set_font_size(10. * d);
                let _ = canvas.fill_text(
                    left + 5. * d,
                    b.y + 14. * d,
                    format!("{}  {:.1} dB", i + 1, gr),
                    &paint,
                );
            }
            if i < n {
                rect(
                    canvas,
                    right - d,
                    b.y,
                    2. * d,
                    b.h,
                    &pal.accent_primary,
                    230,
                );
                rect(
                    canvas,
                    right - 4. * d,
                    b.y + b.h * 0.5 - 6. * d,
                    8. * d,
                    12. * d,
                    &pal.accent_primary,
                    255,
                );
            }
            left = right;
        }
        canvas.restore();
    }
}
