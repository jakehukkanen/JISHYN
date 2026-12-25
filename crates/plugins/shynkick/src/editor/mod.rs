mod fx_host;
mod header;
mod layer_tabs;
#[cfg(target_os = "macos")]
mod macos_drop;
pub(crate) mod mseg_canvas;
mod ref_bar;
mod routing_tab;
use crate::presets::{self, ShynkickPreset};
mod sample_browser;
mod settings_modal;
mod source_strip;
#[cfg(target_os = "linux")]
pub(crate) mod x11_drop;
use crate::params::*;
use fx_host::ShynkickFxRackHost;
use jishyn_dsp::shynkick::*;
use jishyn_ui::{
    UiKitEvent,
    controls::*,
    fx_rack::{
        self, FxRackEvent, FxRackLayoutMode,
        picker_menu::{FxOverlayMenuKind, FxOverlayMenuState},
    },
    fx_units::create_standalone_fx_editor,
    theme,
    tokens::*,
    widgets::LedToggleSwitch,
};
use nih_plug::prelude::{Editor, Enum, GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::{prelude::*, vg};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Lens)]
struct ShynkickUiData {
    params: Arc<ShynkickParams>,
    library: Arc<crate::worker::Library>,
    generation: u64,
    route: bool,
    baseline: ShynkickPreset,
    preset_rev: u64,
    settings: bool,
    browser: bool,
    search: String,
    folder: Option<String>,
    gui: Arc<dyn GuiContext>,
    host: Arc<ShynkickFxRackHost>,
    reference: Arc<crate::worker::ReferenceSession>,
    wave: Arc<arc_swap::ArcSwap<mseg_canvas::Wave>>,
    audition: Arc<AtomicBool>,
    layer_tabs_rev: u64,
    fx_ui_rev: u64,
    fx_val_rev: u64,
    fx_menu: FxOverlayMenuState,
    pub fx_popout: jishyn_ui::fx_rack::popout::FxPopoutState,
    focus: usize,
    curve: usize,
    snap: usize,
    zoom: bool,
    picker: bool,
    clipboard: [Option<DrumMsegCurve>; 3],
    snapped: bool,
}
use ShynkickUiData as Ui;
#[derive(Clone)]
enum ShynkickUiEvent {
    Focus(usize),
    Picker,
    Add(LayerKindParam),
    Remove(usize),
    Curve(usize),
    Snap(usize),
    Zoom,
    Copy,
    Paste,
    Snapped(bool),
    Sync,
    Preset(i8),
    Factory(usize),
    Load,
    Save,
    DialogReady,
    Browser,
    Search(String),
    Folder(Option<String>),
    Settings,
    Route,
}
use ShynkickUiEvent as Action;
fn set<P: Param>(gui: &dyn GuiContext, p: &P, value: P::Plain) {
    let setter = ParamSetter::new(gui);
    setter.begin_set_parameter(p);
    setter.set_parameter(p, value);
    setter.end_set_parameter(p);
}
fn dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("SHYNKICK preset", &["json"])
}
fn report(error: std::io::Error) {
    rfd::MessageDialog::new()
        .set_title("Preset error")
        .set_description(error.to_string())
        .show();
}
impl Ui {
    fn select(&mut self, p: ShynkickPreset) {
        self.restore(&p);
        self.baseline = p;
    }
    fn restore(&mut self, p: &ShynkickPreset) {
        p.apply(&self.params, self.gui.as_ref());
        self.host.bank.request_sync();
        self.focus = 0;
        self.fx_ui_rev += 1;
        self.fx_val_rev += 1;
        self.layer_tabs_rev += 1;
        self.preset_rev += 1;
    }
}
impl Drop for Ui {
    fn drop(&mut self) {
        self.library
            .editor
            .lock()
            .unwrap()
            .close(self.generation, &self.baseline);
    }
}
impl Model for Ui {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|kit_event, meta| match kit_event {
            UiKitEvent::ModUiChanged => {
                self.fx_ui_rev = self.fx_ui_rev.wrapping_add(1);
                self.fx_val_rev = self.fx_val_rev.wrapping_add(1);
                meta.consume();
            }
            UiKitEvent::ModValChanged => {
                self.fx_val_rev = self.fx_val_rev.wrapping_add(1);
                meta.consume();
            }
            _ => {}
        });
        event.map(|a: &Action, meta| {
            meta.consume();
            let layers = self.params.layers();
            match *a {
                Action::Picker => self.picker = !self.picker,
                Action::Focus(i) => {
                    self.route = false;
                    self.focus = i;
                    self.picker = false;
                }
                Action::Add(kind) => {
                    self.route = false;
                    if let Some(i) = layers
                        .iter()
                        .position(|l| l.kind.value() == LayerKindParam::Off)
                    {
                        set(self.gui.as_ref(), &layers[i].kind, kind);
                        self.focus = i;
                    }
                    self.picker = false;
                }
                Action::Remove(i) => {
                    if layers
                        .iter()
                        .filter(|l| l.kind.value() != LayerKindParam::Off)
                        .count()
                        > 1
                    {
                        let l = layers[i];
                        set(self.gui.as_ref(), &l.solo, false);
                        set(self.gui.as_ref(), &l.mute, false);
                        set(self.gui.as_ref(), &l.kind, LayerKindParam::Off);
                    }
                }
                Action::Sync => {
                    if layers[self.focus].kind.value() == LayerKindParam::Off {
                        self.focus = layers
                            .iter()
                            .position(|l| l.kind.value() != LayerKindParam::Off)
                            .unwrap_or(0);
                    }
                    self.layer_tabs_rev += 1;
                }
                Action::Curve(i) => {
                    self.curve = i;
                }
                Action::Snap(i) => self.snap = i,
                Action::Zoom => self.zoom = !self.zoom,
                Action::Copy => {
                    self.clipboard[self.curve] = Some(*mseg_canvas::curve(
                        &mut self.params.mseg_bank.reader.snapshot().layers[self.focus],
                        self.curve,
                    ))
                }
                Action::Paste => {
                    if let Some(c) = self.clipboard[self.curve] {
                        self.params.mseg_bank.edit(|b| {
                            *mseg_canvas::curve(&mut b.layers[self.focus], self.curve) = c
                        });
                    }
                }
                Action::Snapped(v) => self.snapped = v,
                Action::Route => self.route = !self.route,
                Action::Preset(direction) => {
                    let i = presets::NAMES
                        .iter()
                        .position(|n| *n == self.baseline.name)
                        .unwrap_or(0);
                    cx.emit(Action::Factory(
                        (i as i8 + direction).rem_euclid(presets::NAMES.len() as i8) as usize,
                    ));
                }
                Action::Factory(i) => self.select(ShynkickPreset::capture(&presets::factory(i))),
                Action::Load | Action::Save => {
                    let library = self.library.clone();
                    let generation = self.generation;
                    let Some(guard) = library.editor.lock().unwrap().begin(generation) else {
                        return;
                    };
                    let save = matches!(a, Action::Save);
                    let snapshot = save.then(|| ShynkickPreset::capture(&self.params));
                    let name = self.baseline.name.clone();
                    std::thread::spawn(move || {
                        let result = if let Some(mut preset) = snapshot {
                            dialog()
                                .set_file_name(format!("{name}.json"))
                                .save_file()
                                .map(|path| {
                                    if let Some(stem) = path.file_stem() {
                                        preset.name = stem.to_string_lossy().into_owned();
                                    }
                                    let cfg = library.config.lock().unwrap().clone();
                                    preset.save(&path, &cfg).map(|_| preset)
                                })
                        } else {
                            dialog().pick_file().map(|path| ShynkickPreset::load(&path))
                        };
                        match result {
                            Some(Ok(p)) => {
                                if library
                                    .editor
                                    .lock()
                                    .unwrap()
                                    .complete(generation, guard, save, p)
                                {
                                    library.dialog_rev.fetch_add(1, Ordering::Release);
                                }
                            }
                            Some(Err(e)) => report(e),
                            None => {}
                        }
                    });
                }
                Action::DialogReady => {
                    let pending = self.library.editor.lock().unwrap().take(self.generation);
                    if let Some((saved, p)) = pending {
                        if saved {
                            *self.params.preset_name.lock().unwrap() = p.name.clone();
                            self.baseline = p;
                            self.preset_rev += 1;
                        } else {
                            self.select(p);
                        }
                    }
                }
                Action::Settings => {
                    self.browser = false;
                    self.settings = !self.settings;
                }
                Action::Browser => self.browser = !self.browser,
                Action::Search(ref q) => self.search = q.clone(),
                Action::Folder(ref path) => self.folder = path.clone(),
            }
            cx.needs_redraw();
        });
        event.map(|e: &FxRackEvent, meta| {
            use FxOverlayMenuKind::*;
            let (kind, anchor_x, anchor_y) = match *e {
                FxRackEvent::OpenFxPopout(bus, slot) => {
                    self.fx_popout.0 = Some(jishyn_ui::fx_rack::popout::FxPopoutTarget {
                        bus,
                        slot,
                        fx_type: self.params.routing.rack_order()[bus].slots[slot]
                            .fx_type
                            .value()
                            .into(),
                    });
                    meta.consume();
                    return;
                }
                FxRackEvent::CloseFxPopout => {
                    self.fx_popout.0 = Option::None;
                    meta.consume();
                    return;
                }
                FxRackEvent::ShowFxPicker(bus, target, x, y) => (Picker { bus, target }, x, y),
                FxRackEvent::ShowFxUnitMenu(bus, pos, slot, x, y) => {
                    (UnitContext { bus, pos, slot }, x, y)
                }
                FxRackEvent::ShowFxLaneMenu(bus, x, y) => (LaneContext { bus }, x, y),
                FxRackEvent::HideFxOverlayMenu => (None, 0., 0.),
                FxRackEvent::ClearConvIr(b, s) => {
                    fx_rack::convolution_ops::set_ir(
                        self.params.as_ref(),
                        &self.host.bank,
                        b,
                        s,
                        Option::None,
                    );
                    self.fx_val_rev = self.fx_val_rev.wrapping_add(1);
                    meta.consume();
                    return;
                }
                FxRackEvent::SetConvIr(b, s, ref path) => {
                    fx_rack::convolution_ops::set_ir(
                        self.params.as_ref(),
                        &self.host.bank,
                        b,
                        s,
                        Some(path),
                    );
                    self.fx_val_rev = self.fx_val_rev.wrapping_add(1);
                    meta.consume();
                    return;
                }
                _ => return,
            };
            self.fx_menu = FxOverlayMenuState {
                kind,
                anchor_x,
                anchor_y,
                rev: self.fx_menu.rev.wrapping_add(1),
            };
            meta.consume();
        });
    }
}
fn button<'a>(
    cx: &'a mut Context,
    title: impl Into<String>,
    w: f32,
    action: impl Fn(&mut EventContext) + 'static,
) -> Handle<'a, Button> {
    let title = title.into();
    Button::new(cx, action, move |cx| {
        bold_label(cx, title.as_str(), "tab-btn-label")
    })
    .class("tab-btn")
    .width(Pixels(w))
    .height(Pixels(CONTROL_H))
    .opacity(1.)
}
fn mini(cx: &mut Context, title: &'static str) {
    bold_label(cx, title, "mini-label")
        .width(Auto)
        .height(Pixels(CONTROL_H))
        .child_space(Stretch(1.));
}
fn strip(cx: &mut Context, build: impl FnOnce(&mut Context)) {
    HStack::new(cx, build)
        .class("hardware-module")
        .height(Pixels(STANDALONE_FX_HEADER_H))
        .child_left(Pixels(CARD_PAD))
        .child_right(Pixels(CARD_PAD))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.))
        .col_between(Pixels(SPACE_SM));
}

struct Readout<F> {
    pick: F,
    drag: Option<(f32, f32)>,
}
impl<P: Param + 'static, F: Fn(&ShynkickParams) -> &P + 'static> View for Readout<F> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        use nih_plug_vizia::widgets::util::ModifiersExt;
        event.map(|e: &WindowEvent, meta| {
            let params = Ui::params.get(cx);
            let p = (self.pick)(&params);
            let gui = Ui::gui.get(cx);
            let setter = ParamSetter::new(gui.as_ref());
            let y = cx.mouse().cursory;
            match e {
                WindowEvent::MouseDoubleClick(MouseButton::Left) => {
                    self.drag = None;
                    cx.release();
                    setter.begin_set_parameter(p);
                    setter.set_parameter_normalized(p, p.default_normalized_value());
                    setter.end_set_parameter(p);
                    meta.consume();
                }
                WindowEvent::MouseDown(MouseButton::Left) => {
                    self.drag = Some((y, p.unmodulated_normalized_value()));
                    cx.capture();
                    setter.begin_set_parameter(p);
                    meta.consume();
                }
                WindowEvent::MouseMove(..) => {
                    if let Some((start, v)) = self.drag {
                        let scale = if cx.modifiers().shift() { 0.12 } else { 1. };
                        let next =
                            (v + (start - y) * scale / (200. * cx.scale_factor())).clamp(0., 1.);
                        self.drag = Some((y, next));
                        setter.set_parameter_normalized(p, next);
                        meta.consume();
                    }
                }
                WindowEvent::MouseUp(MouseButton::Left) if self.drag.take().is_some() => {
                    setter.end_set_parameter(p);
                    cx.release();
                    meta.consume();
                }
                _ => {}
            }
        });
    }
}
fn readout<P: Param + 'static>(
    cx: &mut Context,
    pick: impl Fn(&ShynkickParams) -> &P + Copy + 'static,
    w: f32,
) {
    Readout { pick, drag: None }
        .build(cx, move |cx| {
            build_param_readout_box(cx, Ui::params, move |p| pick(p))
                .width(Stretch(1.))
                .height(Stretch(1.))
                .hoverable(false);
        })
        .width(Pixels(w))
        .height(Pixels(CONTROL_H))
        .cursor(CursorIcon::NsResize);
}

fn row(cx: &mut Context, build: impl FnOnce(&mut Context)) {
    HStack::new(cx, build)
        .height(Pixels(CONTROL_H * 2.))
        .col_between(Pixels(SPACE_SM))
        .child_top(Stretch(1.))
        .child_bottom(Stretch(1.));
}
pub fn create(plugin: &crate::ShynkickPlugin) -> Option<Box<dyn Editor>> {
    let reference = plugin.reference.clone();
    let wave = plugin.wave.clone();
    let host = Arc::new(ShynkickFxRackHost::new(plugin));
    let params = plugin.params.clone();
    let audition = plugin.audition.clone();
    let library = plugin.library.clone();
    let scale = library.config.lock().unwrap().ui_scale;
    create_standalone_fx_editor(
        nih_plug_vizia::ViziaState::new_with_default_scale_factor(
            || (SHYNKICK_WINDOW_W, SHYNKICK_WINDOW_H),
            scale as f64 / 100.,
        ),
        move |cx, gui, _, _| {
            let config = library.config.lock().unwrap().clone();
            let themes = library.clone();
            let scales = library.clone();
            jishyn_ui::shell::UiShellState::new(
                theme::find_theme_by_name(&config.theme),
                config.ui_scale,
            )
            .with_theme_callback(move |name| themes.update(|c| c.theme = name.into()))
            .with_scale_callback(move |scale| scales.update(|c| c.ui_scale = scale))
            .install(cx);
            let (generation, baseline) = library.editor.lock().unwrap().open();
            let baseline = baseline
                .filter(|c| c.name == *params.preset_name.lock().unwrap())
                .unwrap_or_else(|| ShynkickPreset::capture(&params));
            Ui {
                library: library.clone(),
                generation,
                route: false,
                baseline,
                preset_rev: 0,
                settings: false,
                browser: false,
                search: String::new(),
                folder: None,
                reference: reference.clone(),
                wave: wave.clone(),
                params: params.clone(),
                gui: gui.clone(),
                host: host.clone(),
                audition: audition.clone(),
                layer_tabs_rev: 0,
                fx_ui_rev: 0,
                fx_val_rev: 0,
                fx_menu: Default::default(),
                fx_popout: Default::default(),
                focus: 0,
                curve: 0,
                snap: 0,
                zoom: false,
                picker: false,
                clipboard: [None; 3],
                snapped: false,
            }
            .build(cx);
            jishyn_ui::fx_rack::popout::mount_fx_popout_models(cx);
            Binding::new(
                cx,
                Ui::library.map(|l| l.dialog_rev.load(Ordering::Acquire)),
                |cx, _| cx.emit(Action::DialogReady),
            );
            Binding::new(
                cx,
                Ui::params.map(|p| {
                    p.layers()
                        .iter()
                        .fold(0usize, |key, l| key * 4 + l.kind.value().to_index())
                }),
                |cx, _| cx.emit(Action::Sync),
            );
            ZStack::new(cx, |cx| {
                VStack::new(cx, |cx| {
                    header::top(cx);
                    HStack::new(cx, |cx| {
                        VStack::new(cx, |cx| {
                            VStack::new(cx, |cx| {
                                Binding::new(cx, Ui::layer_tabs_rev, |cx, _| {
                                    Binding::new(cx, Ui::route, |cx, _| layer_tabs::build(cx));
                                });
                                Element::new(cx).class("route-divider").height(Pixels(1.));
                                Binding::new(cx, Ui::route, |cx, l| {
                                    if l.get(cx) {
                                        VStack::new(cx, |cx| {
                                            Binding::new(cx, Ui::layer_tabs_rev, |cx, _| {
                                                routing_tab::build(cx)
                                            });
                                        })
                                        .height(Stretch(1.))
                                        .child_space(Pixels(CARD_PAD));
                                    } else {
                                        VStack::new(cx, |cx| {
                                            mseg_canvas::controls(cx);
                                            ref_bar::build(cx);
                                            mseg_canvas::build(cx);
                                        })
                                        .height(Stretch(1.))
                                        .child_space(Pixels(CARD_PAD))
                                        .row_between(Pixels(SPACE_SM));
                                        Element::new(cx).class("route-divider").height(Pixels(1.));

                                        Binding::new(cx, Ui::layer_tabs_rev, |cx, _| {
                                            Binding::new(cx, Ui::focus, |cx, l| {
                                                source_strip::build(cx, l.get(cx))
                                            });
                                        });
                                    }
                                });
                            })
                            .class("hardware-module")
                            .child_space(Pixels(0.))
                            .row_between(Pixels(0.))
                            .height(Stretch(1.));
                            header::footer(cx);
                        })
                        .width(Stretch(1.))
                        .child_space(Pixels(CARD_PAD))
                        .row_between(Pixels(SPACE_MD));
                        VStack::new(cx, |cx| {
                            fx_rack::build_fx_rack_wing(
                                cx,
                                gui.clone(),
                                host.clone(),
                                FxRackLayoutMode::SingleLaneTabbed,
                            )
                        })
                        .class("hardware-module")
                        .width(Pixels(SHYNKICK_FX_WING_W))
                        .child_space(Pixels(SPACE_SM));
                    });
                });
                jishyn_ui::fx_rack::popout::build_fx_popout_overlay(cx, host.clone(), gui.clone());
                jishyn_ui::build_tooltip_overlay(
                    cx,
                    SHYNKICK_WINDOW_W as f32,
                    SHYNKICK_WINDOW_H as f32,
                );
                fx_rack::picker_menu::build_fx_overlay_menu(cx, host.clone(), gui.clone());
                fx_rack::drag_overlay::FxDragOverlay::new(cx, host.drag.clone());
                settings_modal::mount(cx);
                sample_browser::mount(cx);
            })
            .class("plugin-root");
        },
    )
    .map(|editor| {
        #[cfg(target_os = "linux")]
        let editor =
            Box::new(x11_drop::DropEditor(editor, plugin.reference.clone())) as Box<dyn Editor>;
        #[cfg(target_os = "macos")]
        let editor =
            Box::new(macos_drop::DropEditor(editor, plugin.reference.clone())) as Box<dyn Editor>;
        editor
    })
}
