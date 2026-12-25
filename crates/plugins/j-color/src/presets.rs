//! The workstation bank is local to this editor. No filesystem access on the audio thread.
use crate::{
    ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam, JColorParams,
    PitchClassStateParam, scales,
};
use jishyn_ui::{
    controls::{ArrowButton, ArrowDir, bold_label, build_dropdown_trigger_labels},
    tokens::*,
};
use nih_plug::prelude::{GuiContext, Param, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

// Keep capture, Init and automation gestures on the same list of typed, plain values.
macro_rules! preset_fields {
    ($($(#[$attr:meta])* $field:ident: $ty:ty),+ $(,)?) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        struct Preset {
            $($(#[$attr])* $field: $ty,)+
        }

        impl Preset {
            fn capture(p: &JColorParams) -> Self {
                Self { $($field: p.$field.unmodulated_plain_value(),)+ }
            }

            fn init(p: &JColorParams) -> Self {
                Self { $($field: p.$field.default_plain_value(),)+ }
            }

            fn apply(&self, p: &JColorParams, gui: &dyn GuiContext) {
                let setter = ParamSetter::new(gui);
                $(
                    if p.$field.unmodulated_plain_value() != self.$field {
                        setter.begin_set_parameter(&p.$field);
                        setter.set_parameter(&p.$field, self.$field);
                        setter.end_set_parameter(&p.$field);
                    }
                )+
            }
        }
    };
}

preset_fields! {
    enabled: bool,
    mode: ColorModeParam,
    resolution: ColorResParam,
    midi_mode: ColorMidiModeParam,
    root_key: ColorRootKeyParam,
    note_c: PitchClassStateParam,
    note_cs: PitchClassStateParam,
    note_d: PitchClassStateParam,
    note_ds: PitchClassStateParam,
    note_e: PitchClassStateParam,
    note_f: PitchClassStateParam,
    note_fs: PitchClassStateParam,
    note_g: PitchClassStateParam,
    note_gs: PitchClassStateParam,
    note_a: PitchClassStateParam,
    note_as: PitchClassStateParam,
    note_b: PitchClassStateParam,
    pull: f32,
    #[serde(alias = "purify")]
    focus: f32,
    glide: f32,
    shift: f32,
    formant: f32,
    formant_snap: bool,
    bloom: f32,
    tilt: f32,
    thresh: f32,
    gate_mute: bool,
    lo_split: f32,
    hi_split: f32,
    #[serde(alias="trans")] snap: f32,
    mix: f32,
    out_gain: f32,
}

fn folder() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|p| !p.is_empty())
        .ok_or("Home folder unavailable")?;
    let dir = PathBuf::from(home).join("Documents/JISHYN/Presets/J-COLOR");
    fs::create_dir_all(&dir).map_err(|_| "Cannot create preset folder")?;
    Ok(dir)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.eq_ignore_ascii_case("Init")
        && name.chars().count() <= 48
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn scan(dir: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for file in fs::read_dir(dir)
        .map_err(|_| "Cannot read preset folder")?
        .flatten()
    {
        let path = file.path();
        if path.extension().is_some_and(|s| s == "json")
            && file.file_type().is_ok_and(|t| t.is_file())
            && let Some(name) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| valid_name(s))
        {
            files.push(name.to_owned());
        }
    }
    files.sort_unstable();
    files.insert(0, "Init".into());
    Ok(files)
}

fn save(dir: &Path, name: &str, preset: &Preset) -> Result<(), String> {
    if !valid_name(name) {
        return Err("Use a valid name (1–48 characters) other than Init".into());
    }
    let json = serde_json::to_string_pretty(preset).map_err(|_| "Cannot encode preset")?;
    let path = dir.join(format!("{name}.json"));
    let tmp = path.with_extension("tmp");
    use std::io::Write;
    let mut file = fs::File::create_new(&tmp).map_err(|_| "Cannot create preset file")?;
    let result = file
        .write_all(json.as_bytes())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|_| "Cannot save preset".into())
}

fn load(dir: &Path, name: &str) -> Result<Preset, String> {
    if !valid_name(name) {
        return Err("Invalid preset name".into());
    }
    let data = fs::read(dir.join(format!("{name}.json"))).map_err(|_| "Cannot open preset")?;
    let p: Preset = serde_json::from_slice(&data).map_err(|_| "Invalid J-COLOR preset")?;
    if ![
        p.pull, p.focus, p.glide, p.bloom, p.lo_split, p.hi_split, p.snap, p.mix,
    ]
    .iter()
    .all(|v| (0.0..=1.).contains(v))
        || !(-1.0..=1.).contains(&p.tilt)
        || !(-12.0..=12.).contains(&p.shift)
        || !(-72.0..=0.).contains(&p.thresh)
        || ![p.formant, p.out_gain]
            .iter()
            .all(|v| (-24.0..=24.).contains(v))
    {
        return Err("Preset value out of range".into());
    }
    Ok(p)
}

#[derive(Lens)]
struct Browser {
    params: Arc<JColorParams>,
    gui: Arc<dyn GuiContext>,
    names: Vec<String>,
    loaded: Arc<(String, Preset)>,
    editing: bool,
    scale: bool,
    user: Arc<Vec<scales::Scale>>,
    draft: String,
    error: String,
}

enum Action {
    Load(String),
    Step(isize),
    Open(bool),
    Edit(String),
    Save,
    Cancel,
}

impl Browser {
    fn select(&mut self, name: String) -> Result<(), String> {
        let preset = if name == "Init" {
            Preset::init(&self.params)
        } else {
            load(&folder()?, &name)?
        };
        preset.apply(&self.params, self.gui.as_ref());
        self.loaded = Arc::new((name, preset));
        Ok(())
    }
    fn save(&mut self) -> Result<(), String> {
        if self.scale {
            self.user = Arc::new(scales::save(&self.draft, &self.params)?);
            self.editing = false;
            return Ok(());
        }
        let dir = folder()?;
        let name = self.draft.trim().to_owned();
        let preset = Preset::capture(&self.params);
        save(&dir, &name, &preset)?;
        self.names = scan(&dir)?;
        self.loaded = Arc::new((name, preset));
        self.editing = false;
        Ok(())
    }
}

impl Model for Browser {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|action, meta| {
            self.error.clear();
            let result = match action {
                Action::Load(name) => self.select(name.clone()),
                Action::Step(delta) => {
                    let index = self
                        .names
                        .iter()
                        .position(|s| s == &self.loaded.0)
                        .unwrap_or(0);
                    let next =
                        (index as isize + delta).rem_euclid(self.names.len() as isize) as usize;
                    self.select(self.names[next].clone())
                }
                Action::Open(scale) => {
                    self.scale = *scale;
                    self.draft = if self.scale || self.loaded.0 == "Init" {
                        String::new()
                    } else {
                        self.loaded.0.clone()
                    };
                    self.editing = true;
                    Ok(())
                }
                Action::Edit(name) => {
                    self.draft = name.clone();
                    Ok(())
                }
                Action::Save => self.save(),
                Action::Cancel => {
                    self.editing = false;
                    Ok(())
                }
            };
            if let Err(message) = result {
                self.error = message;
            }
            cx.needs_redraw();
            meta.consume();
        });
    }
}

pub(super) fn install(cx: &mut Context, params: Arc<JColorParams>, gui: Arc<dyn GuiContext>) {
    let names = folder()
        .and_then(|d| scan(&d))
        .unwrap_or_else(|_| vec!["Init".into()]);
    let loaded = Arc::new(("Init".into(), Preset::init(&params)));
    Browser {
        params,
        gui,
        names,
        loaded,
        editing: false,
        scale: false,
        user: Arc::new(scales::load()),
        draft: String::new(),
        error: String::new(),
    }
    .build(cx);
}

fn step(cx: &mut Context, dir: ArrowDir, delta: isize) {
    ArrowButton::new(cx, move |cx| cx.emit(Action::Step(delta)), dir)
        .class("fx-mb-side-btn")
        .width(Pixels(CONTROL_H))
        .height(Pixels(CONTROL_H));
}

pub(super) fn header(cx: &mut Context, params: Arc<JColorParams>) {
    HStack::new(cx, move |cx| {
        step(cx, ArrowDir::Left, -1);
        Dropdown::new(
            cx,
            move |cx| {
                let params = params.clone();
                let display = Browser::loaded.map(move |loaded| {
                    let star = if loaded.1 != Preset::capture(&params) {
                        " *"
                    } else {
                        ""
                    };
                    let name = &loaded.0;
                    let short = if name.chars().count() > 8 {
                        format!("{}…", name.chars().take(7).collect::<String>())
                    } else {
                        name.clone()
                    };
                    format!("{short}{star}")
                });
                HStack::new(cx, |cx| build_dropdown_trigger_labels(cx, display))
                    .overflow(Overflow::Hidden)
            },
            |cx| {
                let names = Browser::names.get(cx);
                ScrollView::new(cx, 0., 0., false, true, move |cx| {
                    VStack::new(cx, move |cx| {
                        for name in names {
                            bold_label(cx, name.as_str(), "dropdown-item").on_press(move |cx| {
                                cx.emit(Action::Load(name.clone()));
                                cx.emit(PopupEvent::Close);
                            });
                        }
                    })
                    .class("dropdown-scroll-content");
                })
                .class("dropdown-scroll-compact");
            },
        )
        .id("j-color-presets")
        .width(Pixels(88.))
        .height(Pixels(CONTROL_H));
        step(cx, ArrowDir::Right, 1);
        Button::new(
            cx,
            |cx| cx.emit(Action::Open(false)),
            |cx| bold_label(cx, "SAVE", "mini-label").hoverable(false),
        )
        .class("fx-mb-side-btn")
        .width(Pixels(40.))
        .height(Pixels(CONTROL_H));
    })
    .width(Auto)
    .height(Pixels(CONTROL_H))
    .col_between(Pixels(SPACE_SM))
    .top(Stretch(1.))
    .bottom(Stretch(1.));
}

pub(super) fn overlay(cx: &mut Context) {
    Binding::new(
        cx,
        Browser::editing.or(Browser::error.map(|e| !e.is_empty())),
        |cx, show| {
            if !show.get(cx) {
                return;
            }
            let editing = Browser::editing.get(cx);
            VStack::new(cx, move |cx| {
                cx.add_listener(|_: &mut VStack, cx, event| {
                    event.map(|e, meta| {
                        if let WindowEvent::KeyDown(Code::Escape, _) = e {
                            cx.emit(Action::Cancel);
                            meta.consume();
                        }
                    });
                });
                VStack::new(cx, move |cx| {
                    bold_label(
                        cx,
                        if editing {
                            if Browser::scale.get(cx) {
                                "SAVE SCALE"
                            } else {
                                "SAVE PRESET"
                            }
                        } else {
                            "PRESET ERROR"
                        },
                        "module-title",
                    )
                    .height(Pixels(CONTROL_H));
                    if editing {
                        Textbox::new(cx, Browser::draft)
                            .id("standalone-text-input")
                            .on_edit(|cx, value| cx.emit(Action::Edit(value)))
                            .on_submit(|cx, value, enter| {
                                if enter {
                                    cx.emit(Action::Edit(value));
                                    cx.emit(Action::Save);
                                }
                            })
                            .class("macro-name-input")
                            .width(Stretch(1.))
                            .height(Pixels(26.))
                            .on_build(|cx| cx.focus());
                    }
                    bold_label(cx, Browser::error, "mini-label").height(Pixels(PILL_H));
                    HStack::new(cx, move |cx| {
                        Button::new(
                            cx,
                            |cx| cx.emit(Action::Cancel),
                            |cx| bold_label(cx, "Cancel", "mini-label").hoverable(false),
                        )
                        .class("fx-mb-side-btn")
                        .width(Pixels(76.))
                        .on_build(move |cx| {
                            if !editing {
                                cx.focus();
                            }
                        });
                        if editing {
                            Button::new(
                                cx,
                                |cx| cx.emit(Action::Save),
                                |cx| bold_label(cx, "Save", "mini-label").hoverable(false),
                            )
                            .class("fx-mb-side-btn")
                            .width(Pixels(76.));
                        }
                    })
                    .height(Pixels(24.))
                    .child_left(Stretch(1.))
                    .col_between(Pixels(SPACE_MD));
                })
                .class("hardware-module")
                .width(Pixels(320.))
                .height(Auto)
                .child_space(Pixels(12.))
                .row_between(Pixels(SPACE_MD));
            })
            .position_type(PositionType::SelfDirected)
            .size(Percentage(100.))
            .child_space(Stretch(1.))
            .background_color(Color::rgba(0, 0, 0, 128));
        },
    );
}

pub fn open_scale(cx: &mut EventContext) {
    cx.emit(Action::Open(true));
}
pub fn scale_trigger(cx: &mut Context, params: Arc<JColorParams>) {
    build_dropdown_trigger_labels(
        cx,
        Browser::user.map(move |user| scales::display(&params, user)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_json_roundtrip() {
        let params = JColorParams::default();
        let mut p = Preset::init(&params);
        assert_eq!(p, Preset::capture(&params));
        let legacy = serde_json::to_string(&p)
            .unwrap()
            .replace("2048", "512")
            .replace("\"focus\"", "\"purify\"")
            .replace("\"snap\"", "\"trans\"");
        let restored: Preset = serde_json::from_str(&legacy).unwrap();
        assert_eq!(restored.resolution, ColorResParam::Standard);
        assert_eq!(restored.snap, p.snap);
        assert_eq!(restored.focus, p.focus);
        p.resolution = ColorResParam::ChordHq;
        p.formant_snap = true;
        p.lo_split = 0.37;
        p.note_cs = PitchClassStateParam::Suppress;
        let dir = std::env::temp_dir().join(format!("j-color-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for bad in ["", "Init", "../escape", "a/b", "a\\b"] {
            assert!(save(&dir, bad, &p).is_err());
        }
        save(&dir, "Glass Choir", &p).unwrap();
        assert_eq!(scan(&dir).unwrap(), ["Init", "Glass Choir"]);
        assert_eq!(load(&dir, "Glass Choir").unwrap(), p);
        p.thresh = 1.;
        save(&dir, "Glass Choir", &p).unwrap();
        assert!(load(&dir, "Glass Choir").is_err());
        fs::write(dir.join("Glass Choir.json"), "{").unwrap();
        assert!(load(&dir, "Glass Choir").is_err());
        fs::remove_file(dir.join("Glass Choir.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
