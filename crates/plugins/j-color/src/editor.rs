//! Expanded standalone spectral workstation.
use crate::{
    ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam, JColorParams,
    PitchClassStateParam as State, presets,
    scales::{self, rotated},
};
use jishyn_dsp::{
    ColorTelemetry, color_hi_split_hz, color_hi_split_norm, color_lo_split_hz, color_lo_split_norm,
};
use jishyn_ui::controls::{EnumDropdownCategory, build_multi_sectioned_enum_dropdown};
use jishyn_ui::{
    controls::{bold_label, build_enum_dropdown, build_param_readout_box, build_segmented_tab_bar},
    fx_units::{
        ExpandedStandaloneHeaderSpec, StandaloneFxUiData, build_expanded_standalone_shell,
        create_standalone_fx_editor,
    },
    scopes::ScopeFrame,
    shell::{TooltipState, UiKitEvent, UiShellState, ensure_canvas_bold_font},
    theme::{self, vg_color},
    tokens::*,
    widgets::{KnobDimExt, RotaryKnob, capture_parameter_drag, pointer_inside_control},
};
use nih_plug::prelude::{Editor, FloatParam, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

type DataModel = StandaloneFxUiData<JColorParams>;
type Picker = fn(&Arc<JColorParams>) -> &FloatParam;
type Font = Cell<Option<vg::FontId>>;
#[derive(Clone)]
struct Panel {
    traces: Arc<[AtomicBool; 2]>,
    params: Arc<JColorParams>,
    gui: Arc<dyn GuiContext>,
    meters: Arc<ColorTelemetry>,
}
impl Panel {
    fn set<P: Param>(&self, cx: &mut EventContext, param: &P, value: P::Plain) {
        let setter = ParamSetter::new(self.gui.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
        cx.emit(UiKitEvent::ModValChanged);
    }
}
pub fn create(params: Arc<JColorParams>, meters: Arc<ColorTelemetry>) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        presets::install(cx, params.clone(), gui.clone());
        let panel = Panel {
            traces: Arc::new(std::array::from_fn(|_| AtomicBool::new(true))),
            params: params.clone(),
            gui,
            meters: meters.clone(),
        };
        let header = panel.clone();
        build_expanded_standalone_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "J-COLOR",
                width: COLOR_WINDOW_W,
                height: COLOR_WINDOW_H,
            },
            params.clone(),
            theme,
            scale,
            true,
            move |cx| {
                use ColorResParam::*;
                presets::header(cx, header.params.clone());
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
                    DataModel::params,
                    header.params.clone(),
                    header.gui,
                    |p| &p.resolution,
                    &[
                        ("1024", Standard),
                        ("2048", High),
                        ("4096", Chord),
                        ("4096 HQ", ChordHq),
                    ],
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
            },
            move |cx| build_body(cx, &panel),
        );
        presets::overlay(cx);
    })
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
fn build_body(cx: &mut Context, panel: &Panel) {
    VStack::new(cx, |cx| {
        for (height, gap, build) in [
            (
                COLOR_SPECTRUM_CARD_H,
                SPACE_MD,
                spectrum as fn(&mut Context, &Panel),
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
                            &[
                                ("PURIFY", |p| &p.purify, false),
                                ("GLIDE", |p| &p.glide, false),
                            ],
                        );
                        divider(cx);
                        bank(
                            cx,
                            panel,
                            "COLOR",
                            &[
                                ("FRMNT", |p| &p.formant, true),
                                ("BLOOM", |p| &p.bloom, false),
                                ("TILT", |p| &p.tilt, true),
                            ],
                        );
                    } else {
                        bank(
                            cx,
                            panel,
                            "MAP & GATE",
                            &[
                                ("PULL", |p| &p.pull, false),
                                ("THRESH", |p| &p.thresh, false),
                                ("SNAP", |p| &p.snap, false),
                            ],
                        );
                        divider(cx);
                        bank(
                            cx,
                            panel,
                            "I/O",
                            &[("MIX", |p| &p.mix, false), ("OUT", |p| &p.out_gain, true)],
                        );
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
fn bank(
    cx: &mut Context,
    panel: &Panel,
    title: &'static str,
    items: &[(&'static str, Picker, bool)],
) {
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
                            &host.params.formant_snap,
                            !host.params.formant_snap.value(),
                        )
                    },
                    |cx| bold_label(cx, "ST", "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    DataModel::params.map(|p| p.formant_snap.value()),
                )
                .width(Pixels(32.))
                .height(Pixels(PILL_H));
            }

            if title == "MAP & GATE" {
                let host = panel.clone();
                Button::new(
                    cx,
                    move |cx| host.set(cx, &host.params.gate_mute, !host.params.gate_mute.value()),
                    |cx| {
                        bold_label(
                            cx,
                            DataModel::params
                                .map(|p| if p.gate_mute.value() { "MUTE" } else { "DRY" }),
                            "fx-subtab-lbl",
                        )
                        .hoverable(false)
                    },
                )
                .id("j-color-gate-mode")
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    DataModel::params.map(|p| p.gate_mute.value()),
                )
                .width(Pixels(42.))
                .height(Pixels(PILL_H));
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
                    let knob = RotaryKnob::new(cx, DataModel::params, pick, bipolar)
                        .width(Pixels(COLOR_KNOB))
                        .height(Pixels(COLOR_KNOB))
                        .left(Stretch(1.))
                        .right(Stretch(1.));
                    if name == "FRMNT" {
                        knob.bind(
                            DataModel::params.map(|p| p.formant_snap.value()),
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
struct Scrub {
    panel: Panel,
    pick: Picker,
    drag: Option<(f32, f32)>,
}
impl Scrub {
    fn cancel(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            ParamSetter::new(self.panel.gui.as_ref())
                .end_set_parameter((self.pick)(&self.panel.params));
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
impl View for Scrub {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let param = (self.pick)(&self.panel.params);
            match e {
                WindowEvent::MouseDown(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.drag = Some((cx.mouse().cursory, param.unmodulated_normalized_value()));
                    ParamSetter::new(self.panel.gui.as_ref()).begin_set_parameter(param);
                    capture_parameter_drag(cx, Self::cancel);
                }
                WindowEvent::MouseDoubleClick(MouseButton::Left) if pointer_inside_control(cx) => {
                    self.panel.set(cx, param, param.default_plain_value())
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

fn label(cx: &mut Context, name: &'static str) {
    bold_label(cx, name, "mini-label")
        .width(Auto)
        .height(Stretch(1.))
        .child_space(Stretch(1.));
}
fn scrub(
    cx: &mut Context,
    panel: &Panel,
    name: &'static str,
    id: &'static str,
    width: f32,
    pick: Picker,
) {
    label(cx, name);
    Scrub {
        panel: panel.clone(),
        pick,
        drag: None,
    }
    .build(cx, move |cx| {
        build_param_readout_box(cx, DataModel::params, pick)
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
fn spectrum(cx: &mut Context, panel: &Panel) {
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
            .opacity(
                DataModel::val_rev.map(move |_| if active[i].load(Relaxed) { 1.0 } else { 0.38 }),
            )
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
            move |cx| host.set(cx, &host.params.enabled, !host.params.enabled.value()),
            |cx| bold_label(cx, "BYPASS", "mini-label").hoverable(false),
        )
        .id("j-color-bypass")
        .class("fx-mb-side-btn")
        .toggle_class(
            "fx-subtab-active",
            DataModel::params.map(|p| !p.enabled.value()),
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
        scrub(cx, panel, "LO", "j-color-lo-scrub", 54., |p| &p.lo_split);
        scrub(cx, panel, "HI", "j-color-hi-scrub", 54., |p| &p.hi_split);

        Element::new(cx).width(Stretch(1.));

        let host = panel.clone();
        use ColorModeParam::{Remap, Resonate};
        build_segmented_tab_bar(
            cx,
            &[Remap, ColorModeParam::Color, Resonate],
            DataModel::params.map(|p| p.mode.value()),
            |m| match m {
                Remap => "REMAP",
                ColorModeParam::Color => "COLOR",
                Resonate => "RESONATE",
            },
            move |cx, v| host.set(cx, &host.params.mode, v),
        )
        .width(Pixels(228.))
        .height(Pixels(PILL_H));
    })
    .height(Pixels(PILL_H))
    .col_between(Pixels(SPACE_MD));
}
struct Peaks {
    meters: Arc<ColorTelemetry>,
    bold_font: Font,
}
impl View for Peaks {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        let p = theme::current_palette(cx);
        for (i, (label, value)) in [("IN", &self.meters.peak_in), ("OUT", &self.meters.peak_out)]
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
    meters: Arc<ColorTelemetry>,
    bold_font: Font,
}
impl View for MidiBadgeView {
    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let p = theme::current_palette(cx);
        let b = cx.bounds();
        let d = cx.scale_factor();
        let active = self.meters.midi_active.load(Relaxed);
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
const KEYS: [(&str, ColorRootKeyParam); 12] = [
    ("C", ColorRootKeyParam::C),
    ("C#", ColorRootKeyParam::Cs),
    ("D", ColorRootKeyParam::D),
    ("D#", ColorRootKeyParam::Ds),
    ("E", ColorRootKeyParam::E),
    ("F", ColorRootKeyParam::F),
    ("F#", ColorRootKeyParam::Fs),
    ("G", ColorRootKeyParam::G),
    ("G#", ColorRootKeyParam::Gs),
    ("A", ColorRootKeyParam::A),
    ("A#", ColorRootKeyParam::As),
    ("B", ColorRootKeyParam::B),
];
impl Panel {
    fn apply(&self, cx: &mut EventContext, states: [State; 12]) {
        for (n, v) in self.params.notes().into_iter().zip(states) {
            if n.value() != v {
                self.set(cx, n, v)
            }
        }
    }
    fn key(&self, cx: &mut EventContext, key: ColorRootKeyParam) {
        let old = self.params.root_key.value();
        let notes = rotated(
            self.params.notes().map(|n| n.value()),
            old as usize,
            key as usize,
        );
        self.set(cx, &self.params.root_key, key);
        self.apply(cx, notes);
    }
    fn state(&self, i: usize) -> State {
        if self.params.midi_mode.value() == ColorMidiModeParam::Off {
            self.params.notes()[i].value()
        } else if self.meters.effective_active_mask.load(Relaxed) & (1 << i) != 0 {
            State::Active
        } else {
            State::Remap
        }
    }
}
fn keyboard(cx: &mut Context, panel: &Panel) {
    HStack::new(cx, |cx| {
        label(cx, "KEY");
        let wheel = panel.clone();
        let host = panel.clone();
        build_multi_sectioned_enum_dropdown(
            cx,
            DataModel::params.map(|p| KEYS[p.root_key.value() as usize].0.to_owned()),
            || true,
            move |cx, d| {
                wheel.key(
                    cx,
                    KEYS[(wheel.params.root_key.value() as isize + d).rem_euclid(12) as usize].1,
                )
            },
            move |cx, k| host.key(cx, k),
            &[EnumDropdownCategory {
                name: "KEY",
                items: &KEYS,
            }],
        )
        .id("j-color-key")
        .width(Pixels(46.))
        .height(Pixels(CONTROL_H));
        label(cx, "SCALE");
        let host = panel.clone();
        let params = panel.params.clone();
        jishyn_ui::controls::build_cascading_menu_dropdown(
            cx,
            move |cx| presets::scale_trigger(cx, params.clone()),
            scales::menu,
            move |cx, choice| {
                if let Some(notes) = choice {
                    host.apply(cx, rotated(notes, 0, host.params.root_key.value() as usize));
                } else {
                    presets::open_scale(cx);
                }
            },
        )
        .id("j-color-scale")
        .width(Pixels(136.))
        .height(Pixels(CONTROL_H));
        Element::new(cx).width(Stretch(1.));
        label(cx, "MIDI");
        use ColorMidiModeParam::*;
        let host = panel.clone();
        build_segmented_tab_bar(
            cx,
            &[Off, Live, Latch],
            DataModel::params.map(|p| p.midi_mode.value()),
            |m| match m {
                Off => "OFF",
                Live => "LIVE",
                Latch => "LATCH",
            },
            move |cx, v| host.set(cx, &host.params.midi_mode, v),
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
                    let states = host.params.notes().map(|n| match name {
                        "ALL" => State::Active,
                        "CLR" => State::Remap,
                        _ => match n.value() {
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
        scrub(cx, panel, "SHFT", "j-color-shift-scrub", 64., |p| &p.shift);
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
struct ColorPianoView {
    panel: Panel,
    bold_font: Font,
    paint: Option<(MouseButton, State, usize)>,
}
impl View for ColorPianoView {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|e, meta| {
            let b = cx.bounds();
            let i = hit_key(
                (cx.mouse().cursorx - b.x) / b.w,
                (cx.mouse().cursory - b.y) / b.h,
            );
            let n = self.panel.params.notes()[i];
            match e {
                WindowEvent::MouseDown(button @ (MouseButton::Left | MouseButton::Right))
                    if pointer_inside_control(cx) =>
                {
                    let target = if *button == MouseButton::Left {
                        State::Active
                    } else {
                        State::Suppress
                    };
                    let v = if n.value() == target {
                        State::Remap
                    } else {
                        target
                    };
                    self.paint = Some((*button, v, i));
                    cx.capture();
                    self.panel.set(cx, n, v);
                }
                WindowEvent::MouseMove(..) if pointer_inside_control(cx) => {
                    if let Some((button, v, last)) = self.paint
                        && last != i
                    {
                        self.panel.set(cx, n, v);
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
                let energy = f32::from_bits(self.panel.meters.note_energy[i].load(Relaxed));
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
            if i == self.panel.params.root_key.value() as usize {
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
impl Edge {
    fn param(self, p: &JColorParams) -> &FloatParam {
        match self {
            Self::Lo => &p.lo_split,
            Self::Hi => &p.hi_split,
            Self::Thr => &p.thresh,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Lo => "LO",
            Self::Hi => "HI",
            Self::Thr => "THR",
        }
    }
    fn hz(self, p: &JColorParams) -> f32 {
        let hi = color_hi_split_hz(p.hi_split.value());
        match self {
            Self::Lo => {
                let lo = color_lo_split_hz(p.lo_split.value());
                if hi > 0. { lo.min(hi) } else { lo }
            }
            Self::Hi => hi,
            Self::Thr => unreachable!(),
        }
    }
    fn position(self, p: &JColorParams) -> f32 {
        if self == Self::Thr {
            p.thresh.unmodulated_normalized_value()
        } else {
            self.position_for_hz(self.hz(p))
        }
    }
    fn position_for_hz(self, hz: f32) -> f32 {
        if hz == 0. {
            if self == Self::Lo { 0. } else { 1. }
        } else {
            (hz / 25.).ln() / 800_f32.ln()
        }
    }
    fn drag_value(self, pos: f32, p: &JColorParams) -> (f32, f32) {
        let pos = pos.clamp(0., 1.);
        let hz = 25. * 800_f32.powf(pos);
        let (value, effective_hz) = match self {
            Self::Thr => return (pos, pos),
            Self::Lo => {
                let hi = Self::Hi.hz(p);
                let v = color_lo_split_norm(if hi > 0. { hz.min(hi) } else { hz });
                (v, color_lo_split_hz(v))
            }
            Self::Hi => {
                let v = if pos >= 1. {
                    1.
                } else {
                    color_hi_split_norm(hz.max(color_lo_split_hz(p.lo_split.value())))
                };
                (v, color_hi_split_hz(v))
            }
        };
        // Anchor the next delta at the limit even if the host applies edits later.
        // Keep sub-threshold movement so small drags can leave LO's OFF range.
        let anchor = if effective_hz == 0. {
            pos
        } else {
            self.position_for_hz(effective_hz)
        };
        (value, anchor)
    }
}
struct ColorSpectrumScope {
    drag: Option<(Edge, f32, f32)>,
    hover: Option<Edge>,
    panel: Panel,
    bold_font: Font,
}
impl ColorSpectrumScope {
    fn hit(&self, cx: &EventContext) -> Option<Edge> {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let offset = cx.mouse().cursorx - b.x - 7. * d;
        let distance =
            |edge: Edge| (offset - edge.position(&self.panel.params) * (b.w - 14. * d)).abs();
        let lo = distance(Edge::Lo);
        let hi = distance(Edge::Hi);
        let y = b.bottom() - 20. * d - Edge::Thr.position(&self.panel.params) * (b.h - 26. * d);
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
                .end_set_parameter(edge.param(&self.panel.params));
            release(cx);
            self.cursor(cx, None);
        }
    }
    fn tooltip(&self, cx: &mut EventContext, edge: Edge, value: f32) {
        let b = cx.bounds();
        let d = cx.scale_factor();
        let param = edge.param(&self.panel.params);
        cx.emit(UiKitEvent::ShowTooltip(TooltipState {
            visible: true,
            text: format!(
                "{}  {}",
                edge.name(),
                param.normalized_value_to_string(value, true)
            ),
            center_x: cx.mouse().cursorx / d,
            anchor_top: b.y / d,
            anchor_bottom: b.bottom() / d,
        }));
    }
}
impl View for ColorSpectrumScope {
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
                    let param = edge.param(&self.panel.params);
                    if matches!(e, WindowEvent::MouseDoubleClick(_)) {
                        self.panel.set(cx, param, param.default_plain_value());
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
                            edge.position(&self.panel.params),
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
                        let (v, anchor) = edge.drag_value(pos, &self.panel.params);
                        self.drag = Some((edge, coord, anchor));
                        ParamSetter::new(self.panel.gui.as_ref())
                            .set_parameter_normalized(edge.param(&self.panel.params), v);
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
                                edge.param(&self.panel.params)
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
            self.panel.params.enabled.value(),
            &p,
        );
        let bottom = f.bottom - 14. * d;
        let x = |hz: f32| f.ix + f.iw * (hz / 25.).ln() / 800_f32.ln();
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
        let meters = &self.panel.meters;

        for note in 20..=135 {
            let hz = 440. * 2_f32.powf((note as f32 - 69.) / 12.);
            if !(25.0..=20000.).contains(&hz) {
                continue;
            }
            let color = match self.panel.state(note % 12) {
                State::Active => &p.accent_primary,
                State::Suppress => &p.mod_midi,
                _ => continue,
            };
            line(canvas, x(hz), f.iy, x(hz), bottom, color, 32, 3. * d);
        }
        let threshold = bottom - Edge::Thr.position(&self.panel.params) * (bottom - f.iy);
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
            let mut path = vg::Path::new();
            for (i, v) in values.iter().enumerate() {
                let x = f.ix + f.iw * i as f32 / (values.len() - 1) as f32;
                let y = bottom - f32::from_bits(v.load(Relaxed)) * (bottom - f.iy);
                if i == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            let mut paint = vg::Paint::color(vg_color(color, 220));
            paint.set_line_width(1.5 * d);
            canvas.stroke_path(&path, &paint);
        }
        for edge in [Edge::Lo, Edge::Hi] {
            let low = edge == Edge::Lo;
            let active = edge.hz(&self.panel.params) > 0.;
            let center = f.ix + edge.position(&self.panel.params) * f.iw;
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_drag_reverses_immediately_after_overshoot() {
        let p = JColorParams::default();
        let (lo, anchor) = Edge::Lo.drag_value(0.95, &p);
        assert_eq!(lo, 1.);
        assert!(Edge::Lo.drag_value(anchor - 0.001, &p).0 < lo);

        let (hi, anchor) = Edge::Hi.drag_value(0.05, &p);
        assert_eq!(hi, 0.);
        assert!(Edge::Hi.drag_value(anchor + 0.001, &p).0 > hi);
    }

    #[test]
    fn low_split_can_leave_off_in_fine_steps() {
        let p = JColorParams::default();
        let mut anchor = 0.;
        for _ in 0..10 {
            anchor = Edge::Lo.drag_value(anchor + 0.01, &p).1;
        }
        assert!(Edge::Lo.drag_value(anchor, &p).0 > 0.);
    }

    #[test]
    fn threshold_drag_reverses_immediately_after_overshoot() {
        let p = JColorParams::default();
        for (pos, limit, delta) in [(2., 1., -0.01), (-1., 0., 0.01)] {
            let (v, a) = Edge::Thr.drag_value(pos, &p);
            assert_eq!(v, limit);
            assert_eq!(Edge::Thr.drag_value(a + delta, &p).0, limit + delta);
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
