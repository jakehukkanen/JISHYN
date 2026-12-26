//! Shared rack and standalone spectral workstation.
use super::{
    ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam,
    PitchClassStateParam as State,
    color_scales::{self as scales, Notes, rotated},
    params::{COLOR_KEY_ITEMS as KEYS, COLOR_MIDI_ITEMS, COLOR_MODE_ITEMS, COLOR_RES_ITEMS},
};
use crate::controls::{EnumDropdownCategory, build_multi_sectioned_enum_dropdown};
use crate::{
    controls::{bold_label, build_enum_dropdown, build_param_readout_box, build_segmented_tab_bar},
    scopes::ScopeFrame,
    shell::{TooltipState, UiKitEvent, UiShellState, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{KnobDimExt, RotaryKnob, capture_parameter_drag, pointer_inside_control},
};
use jishyn_dsp::{
    ColorTelemetry, color_hi_split_hz, color_hi_split_norm, color_lo_split_hz, color_lo_split_norm,
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

type Font = Cell<Option<vg::FontId>>;
pub struct ColorControls<'a> {
    pub enabled: &'a BoolParam,
    pub formant_snap: &'a BoolParam,
    pub gate_mute: &'a BoolParam,
    pub resolution: &'a EnumParam<ColorResParam>,
    pub mode: &'a EnumParam<ColorModeParam>,
    pub midi_mode: &'a EnumParam<ColorMidiModeParam>,
    pub root_key: &'a EnumParam<ColorRootKeyParam>,
    pub values: [&'a FloatParam; 13],
}
pub trait ColorUnitParams<P: Send + Sync + 'static>: Copy + Send + Sync + 'static {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone;
    fn revision() -> impl Lens<Target = u64> + Clone;
    fn controls(self, p: &P) -> ColorControls<'_>;
    fn notes(self, p: &P) -> Notes;
    fn write(self, p: &P, setter: &ParamSetter, states: Notes);
    fn scale_trigger(self, cx: &mut Context, p: Arc<P>);
    fn save_scale(self, cx: &mut EventContext, notes: Notes);
    fn slot(self) -> Option<(usize, usize)> {
        None
    }
}
pub trait ColorMeterSource: Send + Sync {
    fn meters(&self) -> &ColorTelemetry;
}
impl ColorMeterSource for ColorTelemetry {
    fn meters(&self) -> &ColorTelemetry {
        self
    }
}
type Panel<P, A> = Arc<ColorPanel<P, A>>;
pub struct ColorPanel<P, A> {
    traces: Arc<[AtomicBool; 2]>,
    params: Arc<P>,
    gui: Arc<dyn GuiContext>,
    meters: Arc<dyn ColorMeterSource>,
    adapter: A,
    targets: Option<(
        [jishyn_dsp::mod_matrix::ModDestination; 13],
        crate::fx_rack::ModHook,
        u8,
    )>,
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> ColorPanel<P, A> {
    pub fn new(
        params: Arc<P>,
        gui: Arc<dyn GuiContext>,
        adapter: A,
        meters: Arc<dyn ColorMeterSource>,
        targets: Option<(
            [jishyn_dsp::mod_matrix::ModDestination; 13],
            crate::fx_rack::ModHook,
            u8,
        )>,
    ) -> Panel<P, A> {
        Arc::new(Self {
            params,
            gui,
            adapter,
            meters,
            targets,
            traces: Arc::new(std::array::from_fn(|_| AtomicBool::new(true))),
        })
    }
    fn default_norm(&self, i: usize) -> Option<f32> {
        use jishyn_dsp::{FxSlotParams, FxType};
        self.adapter.slot().map(|_| match i {
            0..=3 => FxSlotParams::default_params_for_type(FxType::Color)[i],
            4..=7 => FxSlotParams::default_eq_params_for_type(FxType::Color)[i - 4],
            8..=11 => FxSlotParams::default_extra_params_for_type(FxType::Color)[i - 8],
            _ => 0.5,
        })
    }
    fn controls(&self) -> ColorControls<'_> {
        self.adapter.controls(&self.params)
    }
    fn notes(&self) -> Notes {
        self.adapter.notes(&self.params)
    }
    fn target(
        &self,
        i: usize,
    ) -> Option<(
        jishyn_dsp::mod_matrix::ModDestination,
        crate::fx_rack::ModHook,
        u8,
    )> {
        self.targets.as_ref().map(|(d, h, t)| (d[i], h.clone(), *t))
    }
    fn formatter(&self, i: usize) -> Option<crate::widgets::ValueFormatter> {
        self.adapter.slot().map(|_| {
            Arc::new(move |v, _| {
                super::format_fx_slot_param_value(jishyn_dsp::FxType::Color, false, 0, i, v)
            }) as crate::widgets::ValueFormatter
        })
    }
    fn set<T: Param>(&self, cx: &mut EventContext, param: &T, value: T::Plain) {
        let setter = ParamSetter::new(self.gui.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
        cx.emit(UiKitEvent::ModValChanged);
    }
}
pub fn build_color_header<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    header: &Panel<P, A>,
) {
    let a = header.adapter;

    bold_label(cx, "RES", "mini-label")
        .width(Auto)
        .height(Pixels(CONTROL_H))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
    let meters = header.meters.clone();
    build_enum_dropdown(
        cx,
        A::lens(),
        header.params.clone(),
        header.gui.clone(),
        move |p| a.controls(p).resolution,
        COLOR_RES_ITEMS,
    )
    .id("j-color-res")
    .width(Pixels(76.))
    .height(Pixels(CONTROL_H))
    .top(Stretch(1.))
    .bottom(Stretch(1.));
    MidiBadgeView {
        meters,
        bold_font: Font::default(),
    }
    .build(cx, |_| {})
    .width(Pixels(52.))
    .height(Pixels(PILL_H))
    .top(Stretch(1.))
    .bottom(Stretch(1.));
}
#[derive(Default, Lens)]
struct Deck {
    sculpt: bool,
}
impl Model for Deck {
    fn event(&mut self, _: &mut EventContext, event: &mut Event) {
        event.map(|tab: &SelectTab, meta| {
            self.sculpt = tab.0;
            meta.consume();
        });
    }
}
struct SelectTab(bool);
pub fn build_color_workstation_body<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
) {
    VStack::new(cx, |cx| {
        for (height, gap, build) in [
            (
                COLOR_SPECTRUM_CARD_H,
                SPACE_MD,
                spectrum as fn(&mut Context, &Panel<P, A>),
            ),
            (COLOR_KEYBOARD_CARD_H, SPACE_SM, keyboard),
        ] {
            VStack::new(cx, |cx| build(cx, panel))
                .class("hardware-module")
                .height(Pixels(height))
                .child_space(Pixels(CARD_PAD))
                .row_between(Pixels(gap));
        }
        VStack::new(cx, |cx| {
            Deck::default().build(cx);
            build_segmented_tab_bar(
                cx,
                &[false, true],
                Deck::sculpt,
                |s| if s { "SCULPT" } else { "MAIN" },
                |cx, s| cx.emit(SelectTab(s)),
            )
            .height(Pixels(PILL_H));
            let panel = panel.clone();
            Binding::new(cx, Deck::sculpt, move |cx, selected| {
                let panel = &panel;
                HStack::new(cx, |cx| {
                    if selected.get(cx) {
                        bank(
                            cx,
                            panel,
                            "PITCH",
                            &[("FOCUS", 4, false), ("GLIDE", 5, false)],
                        );
                        divider(cx);
                        bank(
                            cx,
                            panel,
                            "COLOR",
                            &[("BLOOM", 6, false), ("TILT", 7, true), ("FRMNT", 8, true)],
                        );
                    } else {
                        bank(
                            cx,
                            panel,
                            "MAP & GATE",
                            &[("PULL", 0, false), ("SNAP", 1, false), ("THRESH", 2, false)],
                        );
                        divider(cx);
                        bank(cx, panel, "I/O", &[("MIX", 3, false), ("OUT", 12, true)]);
                    }
                })
                .col_between(Pixels(SPACE_MD));
            });
        })
        .class("hardware-module")
        .height(Pixels(COLOR_DECK_CARD_H))
        .child_space(Pixels(CARD_PAD))
        .row_between(Pixels(SPACE_SM));
    })
    .row_between(Pixels(SPACE_LG));
}
fn divider(cx: &mut Context) {
    Element::new(cx)
        .class("seg-tab-sep")
        .width(Pixels(1.))
        .height(Stretch(1.));
}
fn bank<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    title: &'static str,
    items: &[(&'static str, usize, bool)],
) {
    let a = panel.adapter;
    VStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            bold_label(cx, title, "mini-label")
                .height(Stretch(1.))
                .width(Stretch(1.))
                .child_top(Stretch(1.))
                .child_bottom(Stretch(1.));
            if title == "COLOR" {
                let host = panel.clone();
                Button::new(
                    cx,
                    move |cx| {
                        host.set(
                            cx,
                            host.controls().formant_snap,
                            !host.controls().formant_snap.value(),
                        )
                    },
                    |cx| bold_label(cx, "ST", "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    A::lens().map(move |p| a.controls(p).formant_snap.value()),
                )
                .width(Pixels(32.))
                .height(Pixels(PILL_H));
            }

            if title == "MAP & GATE" {
                gate(cx, panel, false);
            }
        })
        .height(Pixels(PILL_H));
        HStack::new(cx, |cx| {
            for &(name, pick, bipolar) in items {
                VStack::new(cx, |cx| {
                    bold_label(cx, name, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    let knob = RotaryKnob::new_with_opt_mod_formatter(
                        cx,
                        A::lens(),
                        move |p| a.controls(p).values[pick],
                        bipolar,
                        panel.target(pick),
                        panel.formatter(pick),
                    )
                    .default_norm(panel.default_norm(pick))
                    .enabled_by(panel.params.clone(), move |p| a.controls(p).enabled.value())
                    .width(Pixels(COLOR_KNOB))
                    .height(Pixels(COLOR_KNOB))
                    .left(Stretch(1.))
                    .right(Stretch(1.));
                    if name == "FRMNT" {
                        knob.bind(
                            A::lens().map(move |p| a.controls(p).formant_snap.value()),
                            |knob, snap| {
                                let enabled = snap.get(&knob);
                                knob.snap_steps(if enabled { 48 } else { 0 });
                            },
                        );
                    }
                })
                .width(Stretch(1.))
                .row_between(Pixels(SPACE_MD))
                .child_top(Stretch(1.))
                .child_bottom(Stretch(1.));
            }
        })
        .height(Stretch(1.));
    })
    .width(Stretch(items.len() as f32))
    .row_between(Pixels(SPACE_SM));
}
struct Scrub<P: Send + Sync + 'static, A: ColorUnitParams<P>> {
    panel: Panel<P, A>,
    pick: usize,
    drag: Option<(f32, f32)>,
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> Scrub<P, A> {
    fn cancel(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter(self.panel.controls().values[self.pick]);
            release(cx);
        }
    }
}
fn release(cx: &mut EventContext) {
    cx.release();
    cx.unlock_cursor_icon();
    cx.set_active(false);
    cx.emit(UiKitEvent::HideTooltip);
    cx.needs_redraw();
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> View for Scrub<P, A> {
    fn draw(&self, cx: &mut DrawContext, _: &mut Canvas) {
        if let Some((dest, host, tag)) = self.panel.target(self.pick) {
            host.register_drop_rect(dest, tag, cx.bounds());
        }
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let param = self.panel.controls().values[self.pick];
            match e {
                WindowEvent::MouseDown(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.drag = Some((cx.mouse().cursory, param.unmodulated_normalized_value()));
                    ParamSetter::new(self.panel.gui.as_ref()).begin_set_parameter(param);
                    capture_parameter_drag(cx, Self::cancel);
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.panel.set(
                        cx,
                        param,
                        self.panel
                            .default_norm(self.pick)
                            .unwrap_or_else(|| param.default_plain_value()),
                    )
                }
                WindowEvent::MouseMove(_, y) if self.drag.is_some() => {
                    let (last, value) = self.drag.unwrap();
                    let sensitivity = if cx.modifiers().shift() { 0.12 } else { 1. };
                    let v = (value + (last - *y) * sensitivity / (150. * cx.scale_factor()))
                        .clamp(0., 1.);
                    self.drag = Some((*y, v));
                    ParamSetter::new(self.panel.gui.as_ref()).set_parameter_normalized(param, v);
                    cx.emit(UiKitEvent::ModValChanged);
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => self.cancel(cx),
                _ => return,
            }
            meta.consume();
        });
    }
}

impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> Drop for Scrub<P, A> {
    fn drop(&mut self) {
        if let Some((dest, host, _)) = self.panel.target(self.pick) {
            host.unregister_drop_rect(dest);
        }
    }
}
fn label(cx: &mut Context, name: &'static str) {
    bold_label(cx, name, "mini-label")
        .width(Auto)
        .height(Stretch(1.))
        .child_space(Stretch(1.));
}
fn scrub<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    name: &'static str,
    id: &'static str,
    width: f32,
    pick: usize,
) {
    let a = panel.adapter;
    label(cx, name);
    Scrub {
        panel: panel.clone(),
        pick,
        drag: None,
    }
    .build(cx, move |cx| {
        if let Some(fmt) = panel.formatter(pick) {
            HStack::new(cx, move |cx| {
                bold_label(
                    cx,
                    A::lens().map(move |p| fmt(a.controls(p).values[pick].value(), None)),
                    "knob-readout-text",
                )
                .child_space(Stretch(1.))
                .width(Stretch(1.))
                .height(Stretch(1.));
            })
            .class("knob-readout-box")
        } else {
            build_param_readout_box(cx, A::lens(), move |p| a.controls(p).values[pick])
        }
        .width(Stretch(1.))
        .height(Stretch(1.))
        .hoverable(false);
    })
    .cursor(CursorIcon::NsResize)
    .id(id)
    .width(Pixels(width))
    .height(Pixels(PILL_H))
    .top(Stretch(1.))
    .bottom(Stretch(1.));
}
fn spectrum<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
) {
    let a = panel.adapter;
    HStack::new(cx, |cx| {
        bold_label(cx, "SPECTRUM", "mini-label")
            .width(Auto)
            .height(Stretch(1.))
            .child_top(Stretch(1.))
            .child_bottom(Stretch(1.));
        let theme = &cx.data::<UiShellState>().unwrap().active_theme;

        let colors = [theme.mod_seq.as_str(), theme.accent_primary.as_str()].map(theme::hex_to_rgb);
        for (i, label) in ["IN", "OUT"].into_iter().enumerate() {
            let traces = panel.traces.clone();
            let active = traces.clone();
            Button::new(
                cx,
                move |cx| {
                    traces[i].fetch_xor(true, Relaxed);
                    cx.emit(UiKitEvent::ModValChanged);
                    cx.needs_redraw();
                },
                move |cx| {
                    bold_label(cx, label, "mini-label")
                        .color(Color::rgb(colors[i].0, colors[i].1, colors[i].2))
                        .hoverable(false)
                },
            )
            .id(["trace-in", "trace-out"][i])
            .class("fx-mb-side-btn")
            .opacity(A::revision().map(move |_| if active[i].load(Relaxed) { 1.0 } else { 0.38 }))
            .left(Pixels(SPACE_SM))
            .width(Pixels(38.))
            .height(Pixels(PILL_H));
        }

        Element::new(cx).width(Stretch(1.));
        Peaks {
            meters: panel.meters.clone(),
            bold_font: Font::default(),
        }
        .build(cx, |_| {})
        .width(Pixels(190.))
        .height(Pixels(PILL_H));
        let host = panel.clone();
        Button::new(
            cx,
            move |cx| {
                host.set(
                    cx,
                    host.controls().enabled,
                    !host.controls().enabled.value(),
                )
            },
            |cx| bold_label(cx, "BYPASS", "mini-label").hoverable(false),
        )
        .id("j-color-bypass")
        .class("fx-mb-side-btn")
        .toggle_class(
            "fx-subtab-active",
            A::lens().map(move |p| !a.controls(p).enabled.value()),
        )
        .width(Pixels(56.))
        .height(Pixels(PILL_H));
    })
    .height(Pixels(PILL_H));
    ColorSpectrumScope {
        drag: None,
        hover: None,
        panel: panel.clone(),
        bold_font: Font::default(),
    }
    .build(cx, |_| {})
    .height(Pixels(126.));

    HStack::new(cx, |cx| {
        scrub(cx, panel, "LO", "j-color-lo-scrub", 54., 10);
        scrub(cx, panel, "HI", "j-color-hi-scrub", 54., 11);

        Element::new(cx).width(Stretch(1.));

        let host = panel.clone();
        use ColorModeParam::{Remap, Resonate};
        build_segmented_tab_bar(
            cx,
            &[Remap, ColorModeParam::Color, Resonate],
            A::lens().map(move |p| a.controls(p).mode.value()),
            |m| match m {
                Remap => "REMAP",
                ColorModeParam::Color => "COLOR",
                Resonate => "RESONATE",
            },
            move |cx, v| host.set(cx, host.controls().mode, v),
        )
        .width(Pixels(228.))
        .height(Pixels(PILL_H));
    })
    .height(Pixels(PILL_H))
    .col_between(Pixels(SPACE_MD));
}
struct Peaks {
    meters: Arc<dyn ColorMeterSource>,
    bold_font: Font,
}
impl View for Peaks {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let p = theme::current_palette(cx);
        for (i, (label, value)) in [
            ("IN", &self.meters.meters().peak_in),
            ("OUT", &self.meters.meters().peak_out),
        ]
        .into_iter()
        .enumerate()
        {
            let db = 20. * f32::from_bits(value.load(Relaxed)).max(1e-5).log10();
            text(
                canvas,
                &self.bold_font,
                b.x + b.w * (0.25 + 0.5 * i as f32),
                b.y + b.h * 0.5,
                &format!("{label} {db:.1} dB"),
                10. * cx.scale_factor(),
                &p.text_muted,
            );
        }
    }
}
fn text(canvas: &mut Canvas, font: &Font, x: f32, y: f32, s: &str, size: f32, color: &str) {
    if let Some(id) = ensure_canvas_bold_font(canvas, font) {
        let mut paint = vg::Paint::color(vg_color(color, 255));
        paint.set_font(&[id]);
        paint.set_font_size(size);
        paint.set_text_align(vg::Align::Center);
        paint.set_text_baseline(vg::Baseline::Middle);
        let _ = canvas.fill_text(x, y, s, &paint);
    }
}
fn line(canvas: &mut Canvas, x: f32, y: f32, x2: f32, y2: f32, color: &str, alpha: u8, width: f32) {
    let mut path = vg::Path::new();
    path.move_to(x, y);
    path.line_to(x2, y2);
    let mut paint = vg::Paint::color(vg_color(color, alpha));
    paint.set_line_width(width);
    canvas.stroke_path(&path, &paint);
}
fn dot(canvas: &mut Canvas, x: f32, y: f32, r: f32, color: &str, alpha: u8) {
    let mut path = vg::Path::new();
    path.circle(x, y, r);
    canvas.fill_path(&path, &vg::Paint::color(vg_color(color, alpha)));
}

struct MidiBadgeView {
    meters: Arc<dyn ColorMeterSource>,
    bold_font: Font,
}
impl View for MidiBadgeView {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        let active = self.meters.meters().midi_active.load(Relaxed);
        let color = if active { &p.mod_midi } else { &p.text_dim };
        let y = b.y + b.h / 2.;
        let mut pill = vg::Path::new();
        pill.rounded_rect(b.x, b.y, b.w, b.h, b.h / 2.);
        canvas.fill_path(&pill, &vg::Paint::color(vg_color(&p.surface_dark, 255)));
        dot(canvas, b.x + 11. * d, y, 3. * d, color, 255);
        if !active {
            dot(canvas, b.x + 11. * d, y, 2. * d, &p.surface_dark, 255);
        }
        text(
            canvas,
            &self.bold_font,
            b.x + b.w * 0.56,
            y,
            "MIDI",
            10. * d,
            color,
        );
    }
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> ColorPanel<P, A> {
    fn apply(&self, cx: &mut EventContext, states: [State; 12]) {
        self.adapter
            .write(&self.params, &ParamSetter::new(self.gui.as_ref()), states);
        cx.emit(UiKitEvent::ModValChanged);
    }
    fn key(&self, cx: &mut EventContext, key: ColorRootKeyParam) {
        let old = self.controls().root_key.value();
        let notes = rotated(self.notes(), old as usize, key as usize);
        self.set(cx, self.controls().root_key, key);
        self.apply(cx, notes);
    }
    fn state(&self, i: usize) -> State {
        if self.controls().midi_mode.value() == ColorMidiModeParam::Off {
            self.notes()[i]
        } else if self.meters.meters().effective_active_mask.load(Relaxed) & (1 << i) != 0 {
            State::Active
        } else {
            State::Remap
        }
    }
}
fn keyboard<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
) {
    let a = panel.adapter;
    HStack::new(cx, |cx| {
        key_scale(cx, panel, false);
        Element::new(cx).width(Stretch(1.));
        label(cx, "MIDI");
        use ColorMidiModeParam::*;
        let host = panel.clone();
        build_segmented_tab_bar(
            cx,
            &[Off, Live, Latch],
            A::lens().map(move |p| a.controls(p).midi_mode.value()),
            |m| match m {
                Off => "OFF",
                Live => "LIVE",
                Latch => "LATCH",
            },
            move |cx, v| host.set(cx, host.controls().midi_mode, v),
        )
        .width(Pixels(126.))
        .height(Pixels(PILL_H))
        .top(Stretch(1.))
        .bottom(Stretch(1.));
    })
    .height(Pixels(CONTROL_H))
    .col_between(Pixels(SPACE_MD));
    ColorPianoView {
        panel: panel.clone(),
        bold_font: Font::default(),
        paint: None,
    }
    .build(cx, |_| {})
    .id("j-color-piano")
    .height(Pixels(88.))
    .width(Stretch(1.));
    HStack::new(cx, |cx| {
        for (name, id) in [
            ("ALL", "j-color-all"),
            ("CLR", "j-color-clr"),
            ("INV", "j-color-inv"),
        ] {
            let host = panel.clone();
            Button::new(
                cx,
                move |cx| {
                    let states = host.notes().map(|n| match name {
                        "ALL" => State::Active,
                        "CLR" => State::Remap,
                        _ => match n {
                            State::Active => State::Remap,
                            State::Remap => State::Active,
                            State::Suppress => State::Suppress,
                        },
                    });
                    host.apply(cx, states);
                },
                move |cx| bold_label(cx, name, "fx-subtab-lbl").hoverable(false),
            )
            .id(id)
            .class("fx-mb-side-btn")
            .width(Pixels(32.))
            .height(Pixels(PILL_H))
            .top(Stretch(1.))
            .bottom(Stretch(1.));
        }
        Element::new(cx).width(Stretch(1.));
        scrub(cx, panel, "SHFT", "j-color-shift-scrub", 64., 9);
    })
    .height(Pixels(PILL_H))
    .col_between(Pixels(SPACE_MD));
}
const WHITE: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];
const BLACK: [(usize, usize); 5] = [(1, 1), (2, 3), (4, 6), (5, 8), (6, 10)];
fn hit_key(x: f32, y: f32) -> usize {
    let pos = x * 7.;
    if y < 0.6 {
        for (edge, i) in BLACK {
            if (pos - edge as f32).abs() < 0.29 {
                return i;
            }
        }
    }
    WHITE[(pos as usize).min(6)]
}
struct ColorPianoView<P: Send + Sync + 'static, A: ColorUnitParams<P>> {
    panel: Panel<P, A>,
    bold_font: Font,
    paint: Option<(MouseButton, State, usize)>,
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> View for ColorPianoView<P, A> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let b = cx.bounds();
            let i = hit_key(
                (cx.mouse().cursorx - b.x) / b.w,
                (cx.mouse().cursory - b.y) / b.h,
            );
            let mut notes = self.panel.notes();
            let n = notes[i];
            match e {
                WindowEvent::MouseDown(button @ (MouseButton::Left | MouseButton::Right))
                    if pointer_inside_control(cx) =>
                {
                    let target = if *button == MouseButton::Left {
                        State::Active
                    } else {
                        State::Suppress
                    };
                    let v = if n == target { State::Remap } else { target };
                    self.paint = Some((*button, v, i));
                    cx.capture();
                    notes[i] = v;
                    self.panel.apply(cx, notes);
                }
                WindowEvent::MouseMove(..) if pointer_inside_control(cx) => {
                    if let Some((button, v, last)) = self.paint
                        && last != i
                    {
                        notes[i] = v;
                        self.panel.apply(cx, notes);
                        self.paint = Some((button, v, i));
                    }
                }
                WindowEvent::MouseUp(_) | WindowEvent::FocusOut | WindowEvent::WindowClose
                    if self.paint.take().is_some() =>
                {
                    cx.release()
                }
                _ => return,
            }
            meta.consume();
            cx.needs_redraw();
        });
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let p = theme::current_palette(cx);
        let d = cx.scale_factor();
        let w = b.w / 7.;
        let mut draw = |i: usize, x: f32, width: f32, h: f32, black: bool| {
            let x = b.x + x * w;
            let width = width * w;
            let y = b.y + h * b.h;
            let state = self.panel.state(i);
            let mut path = vg::Path::new();
            path.rounded_rect(x + d, b.y, width - 2. * d, y - b.y, 3. * d);
            let base = if black {
                &p.surface_dark
            } else {
                &p.surface_mid
            };
            canvas.fill_path(&path, &vg::Paint::color(vg_color(base, 255)));
            let color = match state {
                State::Active => &p.accent_primary,
                State::Suppress => &p.mod_midi,
                State::Remap => &p.text_muted,
            };
            if state != State::Remap {
                canvas.fill_path(
                    &path,
                    &vg::Paint::color(vg_color(color, if black { 60 } else { 85 })),
                );
                let energy =
                    f32::from_bits(self.panel.meters.meters().note_energy[i].load(Relaxed));
                line(
                    canvas,
                    x + 3. * d,
                    y - 2. * d,
                    x + 3. * d + (width - 6. * d) * energy,
                    y - 2. * d,
                    color,
                    245,
                    3. * d,
                );
            }
            if state == State::Suppress {
                line(
                    canvas,
                    x + 6. * d,
                    y - 8. * d,
                    x + 15. * d,
                    y - 20. * d,
                    color,
                    225,
                    2. * d,
                );
            }
            if i == self.panel.controls().root_key.value() as usize {
                dot(canvas, x + width / 2., y - 27. * d, 2.5 * d, color, 255);
            }
            text(
                canvas,
                &self.bold_font,
                x + width / 2.,
                y - 13. * d,
                KEYS[i].0,
                11. * d,
                color,
            );
        };
        for (pos, i) in WHITE.into_iter().enumerate() {
            draw(i, pos as f32, 1., 1., false)
        }
        for (pos, i) in BLACK {
            draw(i, pos as f32 - 0.29, 0.58, 0.6, true)
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Lo,
    Hi,
    Thr,
}
#[derive(Copy, Clone)]
struct Splits {
    lo: f32,
    hi: f32,
    thr: f32,
    rack: bool,
}
impl Splits {
    fn hz(self, high: bool, v: f32) -> f32 {
        if self.rack {
            jishyn_dsp::color_rack_split_hz(high, v)
        } else if high {
            color_hi_split_hz(v)
        } else {
            color_lo_split_hz(v)
        }
    }
    fn norm(self, high: bool, hz: f32) -> f32 {
        if self.rack {
            jishyn_dsp::color_rack_split_norm(high, hz)
        } else if high {
            color_hi_split_norm(hz)
        } else {
            color_lo_split_norm(hz)
        }
    }
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> ColorPanel<P, A> {
    fn splits(&self) -> Splits {
        let values = self.controls().values;
        let effective = |i: usize| {
            let offset = self
                .targets
                .as_ref()
                .map_or(0., |(d, h, _)| h.dest_offset(d[i]));
            (values[i].unmodulated_normalized_value() + offset).clamp(0., 1.)
        };
        Splits {
            lo: effective(10),
            hi: effective(11),
            thr: effective(2),
            rack: self.adapter.slot().is_some(),
        }
    }
}
impl Edge {
    fn index(self) -> usize {
        match self {
            Self::Lo => 10,
            Self::Hi => 11,
            Self::Thr => 2,
        }
    }
    fn param<'a>(self, p: ColorControls<'a>) -> &'a FloatParam {
        p.values[self.index()]
    }
    fn name(self) -> &'static str {
        match self {
            Self::Lo => "LO",
            Self::Hi => "HI",
            Self::Thr => "THR",
        }
    }
    fn hz(self, p: Splits) -> f32 {
        let hi = p.hz(true, p.hi);
        match self {
            Self::Lo => {
                let lo = p.hz(false, p.lo);
                if hi > 0. { lo.min(hi) } else { lo }
            }
            Self::Hi => hi,
            Self::Thr => unreachable!(),
        }
    }
    fn position(self, p: Splits) -> f32 {
        if self == Self::Thr {
            p.thr
        } else {
            self.position_for_hz(self.hz(p))
        }
    }
    fn position_for_hz(self, hz: f32) -> f32 {
        if hz == 0. {
            if self == Self::Lo { 0. } else { 1. }
        } else {
            (hz / 20.).ln() / 1000_f32.ln()
        }
    }
    fn drag_value(self, pos: f32, p: Splits) -> (f32, f32) {
        let pos = pos.clamp(0., 1.);
        let hz = 20. * 1000_f32.powf(pos);
        let (value, effective_hz) = match self {
            Self::Thr => return (pos, pos),
            Self::Lo => {
                let hi = Self::Hi.hz(p);
                let v = p.norm(
                    false,
                    if p.rack && hz < 40. {
                        0.
                    } else if hi > 0. {
                        hz.min(hi)
                    } else {
                        hz
                    },
                );
                (v, p.hz(false, v))
            }
            Self::Hi => {
                let v = if pos >= 1. || (p.rack && pos > self.position_for_hz(18000.)) {
                    p.norm(true, 0.)
                } else {
                    p.norm(true, hz.max(p.hz(false, p.lo)))
                };
                (v, p.hz(true, v))
            }
        };
        // Anchor the next delta at the limit even if the host applies edits later.
        // Keep sub-threshold movement so small drags can leave either OFF range.
        let anchor = if effective_hz == 0. {
            pos
        } else {
            self.position_for_hz(effective_hz)
        };
        (value, anchor)
    }
}
struct ColorSpectrumScope<P: Send + Sync + 'static, A: ColorUnitParams<P>> {
    drag: Option<(Edge, f32, f32)>,
    hover: Option<Edge>,
    panel: Panel<P, A>,
    bold_font: Font,
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> ColorSpectrumScope<P, A> {
    fn hit(&self, cx: &EventContext) -> Option<Edge> {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let offset = cx.mouse().cursorx - b.x - 7. * d;
        let distance =
            |edge: Edge| (offset - edge.position(self.panel.splits()) * (b.w - 14. * d)).abs();
        let lo = distance(Edge::Lo);
        let hi = distance(Edge::Hi);
        let y = b.bottom() - 20. * d - Edge::Thr.position(self.panel.splits()) * (b.h - 26. * d);
        if (cx.mouse().cursory - y).abs() < 7. * d && lo.min(hi) > 12. * d {
            return Some(Edge::Thr);
        }
        if lo.min(hi) > 12. * d {
            return None;
        }
        let top = cx.mouse().cursory < b.y + b.h * 0.5;
        Some(if (lo - hi).abs() < 2. * d {
            if top { Edge::Lo } else { Edge::Hi }
        } else if lo < hi {
            Edge::Lo
        } else {
            Edge::Hi
        })
    }
    fn cursor(&mut self, cx: &mut EventContext, on: Option<Edge>) {
        if self.hover != on {
            self.hover = on;
            cx.needs_redraw();
            cx.emit(WindowEvent::SetCursor(if on == Some(Edge::Thr) {
                CursorIcon::NsResize
            } else if on.is_some() {
                CursorIcon::EwResize
            } else {
                CursorIcon::Default
            }));
        }
    }
    fn cancel(&mut self, cx: &mut EventContext) {
        if let Some((edge, ..)) = self.drag.take() {
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter(edge.param(self.panel.controls()));
            release(cx);
            self.cursor(cx, None);
        }
    }
    fn tooltip(&self, cx: &mut EventContext, edge: Edge, value: f32) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let param = edge.param(self.panel.controls());
        cx.emit(UiKitEvent::ShowTooltip(TooltipState {
            visible: true,
            text: format!(
                "{}  {}",
                edge.name(),
                self.panel.formatter(edge.index()).map_or_else(
                    || param.normalized_value_to_string(value, true),
                    |f| f(value, None)
                )
            ),
            center_x: cx.mouse().cursorx / d,
            anchor_top: b.y / d,
            anchor_bottom: b.bottom() / d,
        }));
    }
}
impl<P: Send + Sync + 'static, A: ColorUnitParams<P>> View for ColorSpectrumScope<P, A> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            match e {
                WindowEvent::MouseDown(MouseButton::Left)
                | WindowEvent::MouseDoubleClick(MouseButton::Left)
                    if pointer_inside_control(cx) =>
                {
                    let Some(edge) = self.hit(cx) else {
                        return;
                    };
                    let param = edge.param(self.panel.controls());
                    if matches!(e, WindowEvent::MouseDoubleClick(_)) {
                        self.panel.set(
                            cx,
                            param,
                            self.panel
                                .default_norm(edge.index())
                                .unwrap_or_else(|| param.default_plain_value()),
                        );
                        self.cursor(cx, None);
                    } else {
                        ParamSetter::new(self.panel.gui.as_ref()).begin_set_parameter(param);
                        self.drag = Some((
                            edge,
                            if edge == Edge::Thr {
                                -cx.mouse().cursory
                            } else {
                                cx.mouse().cursorx
                            },
                            if edge == Edge::Lo && edge.hz(self.panel.splits()) == 0. {
                                let pad = 7. * cx.scale_factor();
                                ((cx.mouse().cursorx - cx.bounds().x - pad)
                                    / (cx.bounds().w - 2. * pad).max(1.))
                                .clamp(0., 1.)
                            } else {
                                edge.position(self.panel.splits())
                            },
                        ));
                        self.tooltip(cx, edge, param.unmodulated_normalized_value());
                        self.cursor(cx, Some(edge));
                        capture_parameter_drag(cx, Self::cancel);
                    }
                }
                WindowEvent::MouseMove(x, y) => {
                    if let Some((edge, last, pos)) = self.drag {
                        let sensitivity = if cx.modifiers().shift() { 0.1 } else { 1. };
                        let (coord, span) = if edge == Edge::Thr {
                            (-*y, cx.bounds().h - 26. * cx.scale_factor())
                        } else {
                            (*x, cx.bounds().w - 14. * cx.scale_factor())
                        };
                        let pos = pos + (coord - last) * sensitivity / span.max(1.);
                        let (v, anchor) = edge.drag_value(pos, self.panel.splits());
                        self.drag = Some((edge, coord, anchor));
                        ParamSetter::new(self.panel.gui.as_ref())
                            .set_parameter_normalized(edge.param(self.panel.controls()), v);
                        self.tooltip(cx, edge, v);
                        cx.emit(UiKitEvent::ModValChanged);
                        cx.needs_redraw();
                    } else {
                        let on = self.hit(cx);
                        self.cursor(cx, on);
                        if let Some(edge) = on {
                            self.tooltip(
                                cx,
                                edge,
                                edge.param(self.panel.controls())
                                    .unmodulated_normalized_value(),
                            );
                        } else {
                            cx.emit(UiKitEvent::HideTooltip);
                        }
                        return;
                    }
                }
                WindowEvent::MouseOut if self.drag.is_none() => {
                    cx.emit(UiKitEvent::HideTooltip);
                    self.cursor(cx, None);
                    return;
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => self.cancel(cx),
                _ => return,
            }
            meta.consume();
        });
    }
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let d = cx.scale_factor();
        let f = ScopeFrame::begin(
            canvas,
            cx.bounds(),
            d,
            7.,
            6.,
            self.panel.controls().enabled.value(),
            &p,
        );
        let bottom = f.bottom - 14. * d;
        let x = |hz: f32| f.ix + f.iw * (hz / 20.).ln() / 1000_f32.ln();
        let label_min = f.ix + 8. * d;
        let label_max = (f.ix + f.iw - 10. * d).max(label_min);
        for (hz, label) in [
            (60., "60"),
            (200., "200"),
            (1000., "1k"),
            (4000., "4k"),
            (16000., "16k"),
        ] {
            line(canvas, x(hz), f.iy, x(hz), bottom, &p.text_dim, 75, d);
            text(
                canvas,
                &self.bold_font,
                x(hz).clamp(label_min, label_max),
                0.5 * (bottom + f.bounds.bottom()),
                label,
                9. * d,
                &p.text_muted,
            );
        }
        for i in 0..=4 {
            let y = f.iy + (bottom - f.iy) * i as f32 / 4.;
            line(canvas, f.ix, y, f.ix + f.iw, y, &p.text_dim, 55, d);
        }
        let meters = self.panel.meters.meters();

        for note in 20..=135 {
            let hz = 440. * 2_f32.powf((note as f32 - 69.) / 12.);
            if !(20.0..=20000.).contains(&hz) {
                continue;
            }
            let color = match self.panel.state(note % 12) {
                State::Active => &p.accent_primary,
                State::Suppress => &p.mod_midi,
                _ => continue,
            };
            line(canvas, x(hz), f.iy, x(hz), bottom, color, 32, 3. * d);
        }
        let threshold = bottom - Edge::Thr.position(self.panel.splits()) * (bottom - f.iy);
        let mut floor = vg::Path::new();
        floor.rect(f.ix, threshold, f.iw, bottom - threshold);
        canvas.fill_path(&floor, &vg::Paint::color(vg_color(&p.mod_midi, 28)));
        for (i, (values, color)) in [
            (&meters.spec_in, p.mod_seq.as_str()),
            (&meters.spec_out, p.accent_primary.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            if !self.panel.traces[i].load(Relaxed) {
                continue;
            }
            crate::scopes::spectrum::draw(canvas, &f, bottom, color, true, |k| {
                f32::from_bits(values[k].load(Relaxed))
            });
        }
        for edge in [Edge::Lo, Edge::Hi] {
            let low = edge == Edge::Lo;
            let active = edge.hz(self.panel.splits()) > 0.;
            let center = f.ix + edge.position(self.panel.splits()) * f.iw;
            let color = if active { &p.text_bright } else { &p.text_dim };
            if active {
                let mut zone = vg::Path::new();
                let (left, right) = if low {
                    (f.ix, center)
                } else {
                    (center, f.ix + f.iw)
                };
                zone.rect(left, f.iy, right - left, bottom - f.iy);
                canvas.fill_path(&zone, &vg::Paint::color(vg_color(&p.surface_mid, 135)));
                let mut y = f.iy;
                while y < bottom {
                    line(
                        canvas,
                        center,
                        y,
                        center,
                        (y + 4. * d).min(bottom),
                        color,
                        200,
                        d,
                    );
                    y += 7. * d;
                }
            }
            let tab_x = center.clamp(f.ix + 6. * d, (f.ix + f.iw - 6. * d).max(f.ix + 6. * d));
            let tab_y = if low { f.iy + 6. * d } else { bottom - 6. * d };
            let mut tab = vg::Path::new();
            tab.rounded_rect(tab_x - 11. * d, tab_y - 6. * d, 22. * d, 12. * d, 2. * d);
            canvas.fill_path(
                &tab,
                &vg::Paint::color(vg_color(
                    if self.hover == Some(edge) {
                        &p.accent_primary
                    } else {
                        &p.surface_hover
                    },
                    245,
                )),
            );
            text(
                canvas,
                &self.bold_font,
                tab_x,
                tab_y,
                edge.name(),
                9. * d,
                color,
            );
        }

        let mut dash = f.ix;
        while dash < f.ix + f.iw {
            line(
                canvas,
                dash,
                threshold,
                (dash + 4. * d).min(f.ix + f.iw),
                threshold,
                &p.mod_midi,
                200,
                d,
            );
            dash += 8. * d;
        }
        let mut tab = vg::Path::new();
        let tab_x = f.ix + f.iw - 35. * d;
        tab.rounded_rect(
            tab_x - 14. * d,
            threshold - 6. * d,
            28. * d,
            12. * d,
            2. * d,
        );
        canvas.fill_path(
            &tab,
            &vg::Paint::color(vg_color(
                if self.hover == Some(Edge::Thr) {
                    &p.surface_mid
                } else {
                    &p.surface_hover
                },
                255,
            )),
        );
        text(
            canvas,
            &self.bold_font,
            tab_x,
            threshold,
            "THR",
            9. * d,
            &p.mod_midi,
        );
        f.end(canvas, &p);
    }
}
fn key_scale<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    compact: bool,
) {
    let a = panel.adapter;
    if !compact {
        label(cx, "KEY");
    }
    let wheel = panel.clone();
    let host = panel.clone();
    build_multi_sectioned_enum_dropdown(
        cx,
        A::lens().map(move |p| KEYS[a.controls(p).root_key.value() as usize].0.to_owned()),
        || true,
        move |cx, d| {
            wheel.key(
                cx,
                KEYS[(wheel.controls().root_key.value() as isize + d).rem_euclid(12) as usize].1,
            )
        },
        move |cx, k| host.key(cx, k),
        &[EnumDropdownCategory {
            name: "KEY",
            items: &KEYS,
        }],
    )
    .id(if compact {
        "color-card-key"
    } else {
        "j-color-key"
    })
    .width(Pixels(46.))
    .height(Pixels(CONTROL_H));
    if !compact {
        label(cx, "SCALE");
    }
    let host = panel.clone();
    let params = panel.params.clone();
    crate::controls::build_cascading_menu_dropdown(
        cx,
        move |cx| a.scale_trigger(cx, params.clone()),
        scales::menu,
        move |cx, choice| {
            if let Some(notes) = choice {
                host.apply(
                    cx,
                    rotated(notes, 0, host.controls().root_key.value() as usize),
                );
            } else {
                a.save_scale(
                    cx,
                    rotated(host.notes(), host.controls().root_key.value() as usize, 0),
                );
            }
        },
    )
    .id(if compact {
        "color-card-scale"
    } else {
        "j-color-scale"
    })
    .width(if compact { Stretch(1.) } else { Pixels(136.) })
    .height(Pixels(CONTROL_H));
}
fn gate<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    compact: bool,
) {
    let a = panel.adapter;
    let host = panel.clone();
    Button::new(
        cx,
        move |cx| {
            host.set(
                cx,
                host.controls().gate_mute,
                !host.controls().gate_mute.value(),
            )
        },
        |cx| {
            bold_label(
                cx,
                A::lens().map(move |p| {
                    if a.controls(p).gate_mute.value() {
                        "MUTE"
                    } else {
                        "DRY"
                    }
                }),
                "fx-subtab-lbl",
            )
            .hoverable(false)
        },
    )
    .id(if compact {
        "color-card-gate"
    } else {
        "j-color-gate-mode"
    })
    .class("fx-mb-side-btn")
    .toggle_class(
        "fx-subtab-active",
        A::lens().map(move |p| a.controls(p).gate_mute.value()),
    )
    .width(Pixels(if compact { 48. } else { 42. }))
    .height(Pixels(if compact { CONTROL_H } else { PILL_H }));
}
pub fn build_color_fx_unit_body<P: Send + Sync + 'static, A: ColorUnitParams<P>>(
    cx: &mut Context,
    panel: &Panel<P, A>,
    bus: usize,
    slot: usize,
) {
    let a = panel.adapter;
    VStack::new(cx, |cx| {
        ColorSpectrumScope {
            drag: None,
            hover: None,
            panel: panel.clone(),
            bold_font: Font::default(),
        }
        .build(cx, |_| {})
        .height(Pixels(FX_UNIT_SCOPE_TALL_H))
        .width(Stretch(1.));
        HStack::new(cx, |cx| {
            build_enum_dropdown(
                cx,
                A::lens(),
                panel.params.clone(),
                panel.gui.clone(),
                move |p| a.controls(p).resolution,
                COLOR_RES_ITEMS,
            )
            .width(Pixels(74.))
            .height(Pixels(CONTROL_H));
            gate(cx, panel, true);
            Button::new(
                cx,
                move |cx| cx.emit(crate::fx_rack::FxRackEvent::OpenFxPopout(bus, slot)),
                |cx| bold_label(cx, "EDIT", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .height(Pixels(CONTROL_H))
            .width(Stretch(1.));
        })
        .col_between(Pixels(SPACE_SM))
        .height(Pixels(CONTROL_H));
        HStack::new(cx, |cx| key_scale(cx, panel, true))
            .col_between(Pixels(SPACE_SM))
            .height(Pixels(CONTROL_H));
        HStack::new(cx, |cx| {
            build_enum_dropdown(
                cx,
                A::lens(),
                panel.params.clone(),
                panel.gui.clone(),
                move |p| a.controls(p).mode,
                COLOR_MODE_ITEMS,
            )
            .width(Stretch(1.))
            .height(Pixels(CONTROL_H));
            build_enum_dropdown(
                cx,
                A::lens(),
                panel.params.clone(),
                panel.gui.clone(),
                move |p| a.controls(p).midi_mode,
                COLOR_MIDI_ITEMS,
            )
            .width(Pixels(68.))
            .height(Pixels(CONTROL_H));
        })
        .col_between(Pixels(SPACE_SM))
        .height(Pixels(CONTROL_H));
        HStack::new(cx, |cx| {
            for (i, label) in [(0, "PULL"), (1, "SNAP"), (3, "MIX")] {
                VStack::new(cx, |cx| {
                    bold_label(cx, label, "knob-title")
                        .height(Pixels(KNOB_TITLE_H))
                        .width(Stretch(1.))
                        .child_space(Stretch(1.));
                    RotaryKnob::new_with_opt_mod_formatter(
                        cx,
                        A::lens(),
                        move |p| a.controls(p).values[i],
                        false,
                        panel.target(i),
                        panel.formatter(i),
                    )
                    .default_norm(panel.default_norm(i))
                    .enabled_by(panel.params.clone(), move |p| a.controls(p).enabled.value())
                    .width(Pixels(KNOB_FX_UNIT_2X2))
                    .height(Pixels(KNOB_FX_UNIT_2X2))
                    .left(Stretch(1.))
                    .right(Stretch(1.));
                })
                .class("knob-cell")
                .width(Stretch(1.))
                .row_between(Pixels(SPACE_XS));
            }
        })
        .class("fx-unit-2x2")
        .child_left(Pixels(SPACE_SM))
        .child_right(Pixels(SPACE_SM))
        .height(Pixels(FX_UNIT_KNOB_ROW_2X2_H));
    })
    .width(Pixels(FX_UNIT_W - 2. * CARD_PAD))
    .left(Stretch(1.))
    .right(Stretch(1.))
    .height(Auto)
    .row_between(Pixels(SPACE_SM));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rack_splits_reach_off_at_outer_edges() {
        let p = Splits {
            lo: 0.5,
            hi: 0.5,
            thr: 0.,
            rack: true,
        };
        assert_eq!(Edge::Lo.drag_value(0., p).0, 0.);
        assert_eq!(Edge::Hi.drag_value(1., p).0, 0.);
        for edge in [Edge::Lo, Edge::Hi] {
            let v = edge.drag_value(edge.position(p), p).0;
            assert!((v - 0.5).abs() < 0.0001);
        }
    }
    #[test]
    fn split_drag_reverses_immediately_after_overshoot() {
        let p = Splits {
            lo: 0.,
            hi: 1.,
            thr: 0.,
            rack: false,
        };
        let (lo, anchor) = Edge::Lo.drag_value(0.95, p);
        assert_eq!(lo, 1.);
        assert!(Edge::Lo.drag_value(anchor - 0.001, p).0 < lo);

        let (hi, anchor) = Edge::Hi.drag_value(0.05, p);
        assert_eq!(hi, 0.);
        assert!(Edge::Hi.drag_value(anchor + 0.001, p).0 > hi);
    }

    #[test]
    fn rack_high_split_enters_and_leaves_off_in_fine_steps() {
        let mut p = Splits {
            lo: 0.,
            hi: 1.,
            thr: 0.,
            rack: true,
        };
        let limit = Edge::Hi.position(p);
        assert!(Edge::Hi.drag_value(limit, p).0 > 0.);
        let (off, _) = Edge::Hi.drag_value(limit + 0.001, p);
        assert_eq!(off, 0.);
        p.hi = off;
        let mut anchor = Edge::Hi.position(p);
        for _ in 0..16 {
            (p.hi, anchor) = Edge::Hi.drag_value(anchor - 0.001, p);
        }
        assert!((0.99..1.).contains(&p.hi));
    }

    #[test]
    fn low_split_can_leave_off_in_fine_steps() {
        let p = Splits {
            lo: 0.,
            hi: 1.,
            thr: 0.,
            rack: false,
        };
        let mut anchor = 0.;
        // 40 Hz lies just beyond 10% of the 20 Hz–20 kHz axis.
        for _ in 0..11 {
            anchor = Edge::Lo.drag_value(anchor + 0.01, p).1;
        }
        assert!(Edge::Lo.drag_value(anchor, p).0 > 0.);
    }

    #[test]
    fn threshold_drag_reverses_immediately_after_overshoot() {
        let p = Splits {
            lo: 0.,
            hi: 1.,
            thr: 0.,
            rack: false,
        };
        for (pos, limit, delta) in [(2., 1., -0.01), (-1., 0., 0.01)] {
            let (v, a) = Edge::Thr.drag_value(pos, p);
            assert_eq!(v, limit);
            assert_eq!(Edge::Thr.drag_value(a + delta, p).0, limit + delta);
        }
    }
    #[test]
    fn black_keys_take_priority() {
        assert_eq!(hit_key(0.9 / 7., 0.2), 1);
        assert_eq!(hit_key(0.9 / 7., 0.9), 0);
        assert_eq!(hit_key(1.1 / 7., 0.9), 2);
    }
    #[test]
    fn key_rotation_keeps_suppression() {
        let mut notes = [State::Remap; 12];
        notes[0] = State::Active;
        notes[1] = State::Suppress;
        let shifted = rotated(notes, 0, 11);
        assert_eq!(shifted[0], State::Suppress);
        assert_eq!(shifted[11], State::Active);
        assert_eq!(rotated(shifted, 11, 0), notes);
    }
}
