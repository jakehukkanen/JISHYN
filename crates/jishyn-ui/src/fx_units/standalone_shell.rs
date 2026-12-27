//! Shared standalone FX plugin shell (`header-bar` with cogwheel button, in-card Settings view,
//! shared `standalone-fx.json` config, and `StandaloneFxUiData`) so each
//! `crates/plugins/j-<fx>/` stays concise and visually consistent.

use std::path::PathBuf;
use std::sync::Arc;

use jishyn_dsp::{CurveFloorDb, FxType};
use nih_plug::prelude::{BoolParam, Editor, GuiContext, IntParam};
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::{ViziaState, ViziaTheming, create_vizia_editor};
use serde::{Deserialize, Serialize};

use crate::controls::{
    GearIcon, bold_label, build_inline_pill_cell, build_theme_picker, build_ui_scale_picker,
};
use crate::shell::{UiKitEvent, UiShellState, build_tooltip_overlay, notify_baseview_resize_macos};
use crate::theme::{self, ThemePalette};
use crate::tokens;
use crate::widgets::LedToggleSwitch;

pub const STANDALONE_FX_CONFIG_FILE: &str = "standalone-fx.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandaloneFxConfig {
    pub theme: String,
    pub ui_scale: u32,
    #[serde(default)]
    pub impulses_dir: Option<String>,
    #[serde(default)]
    pub default_curve_floor_db: CurveFloorDb,
}

impl Default for StandaloneFxConfig {
    fn default() -> Self {
        Self {
            theme: "Studio Amber".to_string(),
            ui_scale: 100,
            impulses_dir: None,
            default_curve_floor_db: CurveFloorDb::Db96,
        }
    }
}

impl StandaloneFxConfig {
    fn config_file_path() -> Option<PathBuf> {
        theme::ecosystem_config_dir().map(|d| d.join(STANDALONE_FX_CONFIG_FILE))
    }

    /// Resolves `impulses_dir` from `standalone-fx.json`, falling back to `JISHYN`'s `config.json`
    /// so users who already configured an Impulses Directory in `JISHYN` share it automatically.
    pub fn effective_impulses_dir(&self) -> Option<String> {
        if let Some(dir) = self.impulses_dir.as_ref().filter(|s| !s.trim().is_empty()) {
            return Some(dir.clone());
        }
        let jishyn_cfg = theme::ecosystem_config_dir()?.join("config.json");
        let raw = std::fs::read_to_string(jishyn_cfg).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        val.get("impulses_dir")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string)
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_file_path() else {
            return Self::default();
        };
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        Self::with_floor_fallback(&raw, || {
            let raw = std::fs::read_to_string(path.with_file_name("config.json")).ok()?;
            let config: serde_json::Value = serde_json::from_str(&raw).ok()?;
            serde_json::from_value(config.get("default_curve_floor_db")?.clone()).ok()
        })
    }

    // Resolve before serde defaults obscure the difference between absent and explicit Db96.
    fn with_floor_fallback(raw: &str, fallback: impl FnOnce() -> Option<CurveFloorDb>) -> Self {
        let value: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        let missing = value.get("default_curve_floor_db").is_none();
        let mut cfg: Self = serde_json::from_value(value).unwrap_or_default();
        if missing {
            cfg.default_curve_floor_db = fallback().unwrap_or_default();
        }
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::config_file_path() else {
            return Err("Could not determine config directory".to_string());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        std::fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
    }
}

pub fn standalone_default_state(fx_type: FxType) -> Arc<ViziaState> {
    let (w, h) = tokens::standalone_fx_window_size(fx_type);
    let cfg = StandaloneFxConfig::load();
    let scale = (cfg.ui_scale.clamp(85, 200) as f64) / 100.0;
    ViziaState::new_with_default_scale_factor(move || (w, h), scale)
}

#[derive(Debug, Clone, Copy)]
pub enum StandaloneShellEvent {
    ToggleSettings,
    SyncInitialScale(f64),
}

#[derive(Lens)]
pub struct StandaloneFxUiData<Params: Send + Sync + 'static> {
    pub params: Arc<Params>,
    pub ui_rev: u64,
    pub val_rev: u64,
    pub show_settings: bool,
}

impl<Params: Send + Sync + 'static> Model for StandaloneFxUiData<Params> {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|kit_event, meta| match kit_event {
            UiKitEvent::ModUiChanged => {
                self.ui_rev = self.ui_rev.wrapping_add(1);
                meta.consume();
            }
            UiKitEvent::ModValChanged => {
                self.val_rev = self.val_rev.wrapping_add(1);
                meta.consume();
            }
            _ => {}
        });
        event.map(|shell_event, meta| match shell_event {
            StandaloneShellEvent::ToggleSettings => {
                self.show_settings = !self.show_settings;
                meta.consume();
            }
            StandaloneShellEvent::SyncInitialScale(scale) => {
                if (cx.user_scale_factor() - *scale).abs() > 0.005 {
                    cx.set_user_scale_factor(*scale);
                    notify_baseview_resize_macos();
                }
                meta.consume();
            }
        });
    }
}

#[derive(Clone, Copy)]
pub struct StandaloneFxHeaderSpec {
    pub header_title: &'static str,
    pub card_title: &'static str,
    pub fx_type: FxType,
}

#[derive(Lens)]
struct FloorPreference {
    selected: CurveFloorDb,
    persist: bool,
}

impl Model for FloorPreference {
    fn event(&mut self, _: &mut EventContext, event: &mut Event) {
        event.map(|floor: &CurveFloorDb, meta| {
            self.selected = *floor;
            if self.persist {
                let mut config = StandaloneFxConfig::load();
                config.default_curve_floor_db = *floor;
                let _ = config.save();
            }
            meta.consume();
        });
    }
}

fn build_settings_card_body(cx: &mut Context, persist: bool) {
    VStack::new(cx, |cx| {
        FloorPreference {
            selected: StandaloneFxConfig::load().default_curve_floor_db,
            persist,
        }
        .build(cx);
        // Card header strip
        HStack::new(cx, |cx| {
            bold_label(cx, "SETTINGS", "module-title")
                .width(Stretch(1.0))
                .height(Stretch(1.0))
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0));
        })
        .col_between(Pixels(tokens::SPACE_MD))
        .height(Pixels(tokens::FX_UNIT_HEADER_H))
        .width(Stretch(1.0));

        // Settings controls
        VStack::new(cx, |cx| {
            VStack::new(cx, |cx| {
                bold_label(cx, "THEME", "mini-label")
                    .width(Stretch(1.0))
                    .height(Pixels(14.0));
                build_theme_picker(cx)
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
            })
            .row_between(Pixels(tokens::SPACE_XS))
            .width(Stretch(1.0))
            .height(Auto);

            VStack::new(cx, |cx| {
                bold_label(cx, "UI SCALE", "mini-label")
                    .width(Stretch(1.0))
                    .height(Pixels(14.0));
                build_ui_scale_picker(cx)
                    .id("standalone-ui-scale-picker")
                    .width(Stretch(1.0))
                    .height(Pixels(tokens::CONTROL_H));
            })
            .row_between(Pixels(tokens::SPACE_XS))
            .width(Stretch(1.0))
            .height(Auto);

            VStack::new(cx, |cx| {
                bold_label(cx, "DEFAULT CURVE FLOOR", "mini-label")
                    .width(Stretch(1.0))
                    .height(Pixels(14.0));
                crate::widgets::build_curve_floor_picker(
                    cx,
                    FloorPreference::selected,
                    |cx, floor| cx.emit(floor),
                );
            })
            .row_between(Pixels(tokens::SPACE_XS))
            .width(Stretch(1.0))
            .height(Auto);
        })
        .row_between(Pixels(tokens::SPACE_LG))
        .top(Pixels(tokens::SPACE_MD))
        .bottom(Pixels(tokens::SPACE_MD))
        .width(Stretch(1.0))
        .height(Stretch(1.0));
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

// Match the synth's transport guard. Vizia also synthesizes button presses from
// keyboard events, so filtering the Space key alone can still activate a button.
fn install_transport_guard(cx: &mut Context) {
    cx.add_listener(|_view: &mut VStack, cx, event| {
        event.map(|window_event, meta| match window_event {
            WindowEvent::KeyDown(Code::Space, _) | WindowEvent::KeyUp(Code::Space, _)
                if cx.resolve_entity_identifier("standalone-text-input") != Some(cx.focused()) =>
            {
                meta.consume();
            }
            WindowEvent::Press { mouse: false } | WindowEvent::PressDown { mouse: false } => {
                meta.consume()
            }
            _ => {}
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn build_standalone_fx_shell<Params, FEnabled, FBody>(
    cx: &mut Context,
    spec: StandaloneFxHeaderSpec,
    params: Arc<Params>,
    pick_enabled: FEnabled,
    pick_stack: Option<fn(&Arc<Params>) -> &IntParam>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
    build_body: FBody,
) where
    Params: Send + Sync + 'static,
    FEnabled: Fn(&Arc<Params>) -> &BoolParam + Copy + Send + Sync + 'static,
    FBody: Fn(&mut Context) + Send + Sync + 'static,
{
    let (win_w, win_h) = tokens::standalone_fx_window_size(spec.fx_type);

    install_shell(cx, initial_theme, initial_scale_pct, persist_settings);

    StandaloneFxUiData {
        params: params.clone(),
        ui_rev: 0,
        val_rev: 0,
        show_settings: false,
    }
    .build(cx);

    let p_root = params;
    let body_fn = Arc::new(build_body);

    VStack::new(cx, move |cx| {
        install_transport_guard(cx);

        // Defer shared UI scale sync to the first event pass so `vizia_baseview`'s
        // `ApplicationRunner::new` captures the initial window scale first and triggers
        // `window.resize(...)` cleanly when another standalone FX changed `standalone-fx.json`.
        let target_scale = (initial_scale_pct as f64) / 100.0;
        if persist_settings && (cx.user_scale_factor() - target_scale).abs() > 0.005 {
            cx.emit(StandaloneShellEvent::SyncInitialScale(target_scale));
        }

        // Compact standalone header bar: [Brand Pill] [J-<FX>] ... [⚙]
        HStack::new(cx, move |cx| {
            HStack::new(cx, |cx| {
                Element::new(cx)
                    .class("brand-pill")
                    .top(Stretch(1.0))
                    .bottom(Stretch(1.0));
                bold_label(cx, spec.header_title, "header-title")
                    .font_size(11.5)
                    .width(Auto)
                    .height(Auto)
                    .top(Stretch(1.0))
                    .bottom(Stretch(1.0));
            })
            .col_between(Pixels(tokens::SPACE_SM))
            .width(Auto)
            .height(Stretch(1.0));

            Element::new(cx).width(Stretch(1.0));

            Button::new(
                cx,
                |cx| cx.emit(StandaloneShellEvent::ToggleSettings),
                |cx| {
                    GearIcon::new(cx)
                        .width(Pixels(14.0))
                        .height(Pixels(14.0))
                        .child_space(Stretch(1.0))
                },
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                StandaloneFxUiData::<Params>::show_settings,
            )
            .width(Pixels(22.0))
            .height(Pixels(22.0))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));
        })
        .class("header-bar")
        .col_between(Pixels(tokens::SPACE_SM))
        .child_left(Pixels(tokens::SPACE_MD))
        .child_right(Pixels(tokens::SPACE_MD))
        .height(Pixels(tokens::STANDALONE_FX_HEADER_H))
        .width(Stretch(1.0));

        // Main FX Unit Card (or in-card Settings view when cogwheel is active)
        let body_arc = body_fn.clone();
        VStack::new(cx, move |cx| {
            let body_inner = body_arc.clone();
            Binding::new(
                cx,
                StandaloneFxUiData::<Params>::show_settings,
                move |cx, settings_lens| {
                    let show_settings = settings_lens.get(cx);
                    if show_settings {
                        VStack::new(cx, |cx| {
                            build_settings_card_body(cx, persist_settings);
                        })
                        .class("hardware-module")
                        .class("fx-full-card")
                        .width(Stretch(1.0))
                        .height(Stretch(1.0));
                    } else {
                        let body_card = body_inner.clone();
                        VStack::new(cx, move |cx| {
                            HStack::new(cx, move |cx| {
                                LedToggleSwitch::new(
                                    cx,
                                    StandaloneFxUiData::<Params>::params,
                                    pick_enabled,
                                    "",
                                    "",
                                )
                                .width(Pixels(tokens::FX_UNIT_LED_W))
                                .height(Pixels(tokens::FX_UNIT_ARROW_H))
                                .top(Stretch(1.0))
                                .bottom(Stretch(1.0));

                                bold_label(cx, spec.card_title, "module-title")
                                    .width(Stretch(1.0))
                                    .height(Stretch(1.0))
                                    .child_top(Stretch(1.0))
                                    .child_bottom(Stretch(1.0));

                                if let Some(pick_stk) = pick_stack {
                                    HStack::new(cx, move |cx| {
                                        build_inline_pill_cell(
                                            cx,
                                            StandaloneFxUiData::<Params>::params,
                                            pick_stk,
                                            "STK",
                                            4,
                                            1.0,
                                        )
                                        .class("stk-pill");
                                    })
                                    .width(Pixels(tokens::FX_UNIT_STACK_W))
                                    .height(Pixels(tokens::FX_UNIT_HEADER_H));
                                }
                            })
                            .col_between(Pixels(tokens::SPACE_MD))
                            .height(Pixels(tokens::FX_UNIT_HEADER_H))
                            .width(Stretch(1.0));

                            body_card(cx);
                        })
                        .class("hardware-module")
                        .class("fx-full-card")
                        .toggle_class(
                            "module-disabled",
                            StandaloneFxUiData::<Params>::params
                                .map(move |p| !pick_enabled(p).value()),
                        )
                        .width(Stretch(1.0))
                        .height(Auto)
                        .row_between(Pixels(tokens::SPACE_SM));
                    }
                },
            );
        })
        .class("main-chassis")
        .child_space(Pixels(tokens::STANDALONE_FX_PAD))
        .width(Stretch(1.0))
        .height(Stretch(1.0));

        build_tooltip_overlay(cx, win_w as f32, win_h as f32);
    })
    .class("plugin-root")
    .toggle_class(
        "plugin-root-unused",
        StandaloneFxUiData::<Params>::val_rev.map(move |_| {
            let _ = &p_root;
            false
        }),
    )
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

#[cfg(feature = "ui-inspector")]
#[derive(Lens)]
struct StandaloneInspectorModel {
    client: Arc<std::sync::Mutex<crate::inspector::InspectorClient>>,
}

#[cfg(feature = "ui-inspector")]
impl Model for StandaloneInspectorModel {}

/// Creates a standalone FX `Vizia` editor that always syncs to the shared `standalone-fx.json`
/// theme & UI scale when the plugin window is opened.
pub fn create_standalone_fx_editor<F>(
    editor_state: Arc<ViziaState>,
    build_ui: F,
) -> Option<Box<dyn Editor>>
where
    F: Fn(&mut Context, Arc<dyn GuiContext>, ThemePalette, u32) + Send + Sync + 'static,
{
    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let parent_window_id = Arc::new(std::sync::atomic::AtomicU32::new(0));
    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let parent_window_id_ui = parent_window_id.clone();

    let editor = create_vizia_editor(
        editor_state,
        ViziaTheming::Builtin,
        move |cx, gui_context| {
            #[cfg(target_os = "linux")]
            crate::editor_window::install_cursor(cx, &parent_window_id_ui);
            let cfg = StandaloneFxConfig::load();
            let initial_scale_pct = cfg.ui_scale.clamp(85, 200);
            let initial_theme = theme::find_theme_by_name(&cfg.theme);
            build_ui(cx, gui_context, initial_theme, initial_scale_pct);

            #[cfg(feature = "ui-inspector")]
            {
                let client = Arc::new(std::sync::Mutex::new(
                    crate::inspector::InspectorClient::new(
                        "com.jakehukkanen.jishyn.standalone-fx",
                        parent_window_id_ui.clone(),
                    ),
                ));
                StandaloneInspectorModel {
                    client: client.clone(),
                }
                .build(cx);
                let client_bind = client;
                Binding::new(
                    cx,
                    StandaloneInspectorModel::client
                        .map(|c| c.lock().map(|mut insp| insp.poll_requests()).unwrap_or(0)),
                    move |cx, _| {
                        let (reqs, win_id) = match client_bind.lock() {
                            Ok(mut insp) => (insp.take_pending_requests(), insp.parent_window_id()),
                            Err(_) => return,
                        };
                        if reqs.is_empty() {
                            return;
                        }
                        let empty_params = std::collections::HashMap::new();
                        let snap = crate::inspector::dump_vizia_tree(
                            cx,
                            "com.jakehukkanen.jishyn.standalone-fx",
                            win_id,
                            &empty_params,
                            &|_, _| None,
                            Vec::new(),
                        );
                        if let Ok(mut insp) = client_bind.lock() {
                            for req_id in reqs {
                                insp.send_snapshot(req_id, snap.clone());
                            }
                        }
                    },
                );
            }
        },
    );

    #[cfg(any(target_os = "linux", feature = "ui-inspector"))]
    let editor = crate::editor_window::wrap_editor(editor, parent_window_id);

    editor
}

#[derive(Clone, Copy)]
pub struct ExpandedStandaloneHeaderSpec {
    pub header_title: &'static str,
    pub width: u32,
    pub height: u32,
}

pub fn expanded_standalone_default_state(w: u32, h: u32) -> Arc<ViziaState> {
    let scale = StandaloneFxConfig::load().ui_scale.clamp(85, 200) as f64 / 100.0;
    ViziaState::new_with_default_scale_factor(move || (w, h), scale)
}

fn install_shell(
    cx: &mut Context,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
) {
    let mut shell = UiShellState::new(initial_theme, initial_scale_pct);
    if persist_settings {
        shell = shell
            .with_theme_callback(|name| {
                let mut cfg = StandaloneFxConfig::load();
                cfg.theme = name.to_string();
                let _ = cfg.save();
            })
            .with_scale_callback(|pct| {
                let mut cfg = StandaloneFxConfig::load();
                cfg.ui_scale = pct;
                let _ = cfg.save();
            });
    }
    shell.install(cx);
}

/// Workstations own their header controls and body independently of the rack.
pub fn build_expanded_standalone_shell<Params: Send + Sync + 'static>(
    cx: &mut Context,
    spec: ExpandedStandaloneHeaderSpec,
    params: Arc<Params>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
    build_header_extra: impl FnOnce(&mut Context),
    build_body: impl Fn(&mut Context) + 'static,
) {
    build_workstation_shell(
        cx,
        spec,
        params,
        initial_theme,
        initial_scale_pct,
        persist_settings,
        |_| {},
        build_header_extra,
        build_body,
    )
}

/// Allow a workstation to place controls immediately beside the title.
pub fn build_workstation_shell<Params: Send + Sync + 'static>(
    cx: &mut Context,
    spec: ExpandedStandaloneHeaderSpec,
    params: Arc<Params>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    persist_settings: bool,
    beside_title: impl FnOnce(&mut Context),
    build_header_extra: impl FnOnce(&mut Context),
    build_body: impl Fn(&mut Context) + 'static,
) {
    install_shell(cx, initial_theme, initial_scale_pct, persist_settings);
    StandaloneFxUiData {
        params,
        ui_rev: 0,
        val_rev: 0,
        show_settings: false,
    }
    .build(cx);
    VStack::new(cx, move |cx| {
        install_transport_guard(cx);

        let scale = initial_scale_pct as f64 / 100.0;
        if persist_settings && (cx.user_scale_factor() - scale).abs() > 0.005 {
            cx.emit(StandaloneShellEvent::SyncInitialScale(scale));
        }
        HStack::new(cx, move |cx| {
            HStack::new(cx, |cx| {
                Element::new(cx)
                    .class("brand-pill")
                    .top(Stretch(1.0))
                    .bottom(Stretch(1.0));
                bold_label(cx, spec.header_title, "header-title")
                    .font_size(12.0)
                    .width(Auto)
                    .height(Auto)
                    .top(Stretch(1.0))
                    .bottom(Stretch(1.0));
            })
            .col_between(Pixels(tokens::SPACE_SM))
            .width(Auto)
            .height(Stretch(1.0));

            beside_title(cx);
            Element::new(cx).width(Stretch(1.0));

            build_header_extra(cx);
            Button::new(
                cx,
                |cx| cx.emit(StandaloneShellEvent::ToggleSettings),
                |cx| {
                    GearIcon::new(cx)
                        .width(Pixels(14.0))
                        .height(Pixels(14.0))
                        .child_space(Stretch(1.0))
                },
            )
            .id("standalone-settings-btn")
            .name("standalone-settings-btn")
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                StandaloneFxUiData::<Params>::show_settings,
            )
            .width(Pixels(22.0))
            .height(Pixels(22.0))
            .top(Stretch(1.0))
            .bottom(Stretch(1.0));
        })
        .class("header-bar")
        .col_between(Pixels(tokens::SPACE_SM))
        .child_left(Pixels(tokens::SPACE_MD))
        .child_right(Pixels(tokens::SPACE_MD))
        .height(Pixels(tokens::STANDALONE_FX_HEADER_H))
        .width(Stretch(1.0));

        VStack::new(cx, move |cx| {
            Binding::new(
                cx,
                StandaloneFxUiData::<Params>::show_settings,
                move |cx, settings| {
                    if settings.get(cx) {
                        VStack::new(cx, |cx| build_settings_card_body(cx, persist_settings))
                            .class("hardware-module")
                            .class("fx-full-card")
                            .width(Pixels(tokens::EXPANDED_SETTINGS_CARD_W))
                            .height(Pixels(200.0))
                            .space(Stretch(1.0));
                    } else {
                        build_body(cx);
                    }
                },
            );
        })
        .class("main-chassis")
        .child_space(Pixels(tokens::STANDALONE_FX_PAD))
        .width(Stretch(1.0))
        .height(Stretch(1.0));
        build_tooltip_overlay(cx, spec.width as f32, spec.height as f32);
    })
    .class("plugin-root")
    .width(Stretch(1.0))
    .height(Stretch(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_floor_defaults_and_explicit_choice_wins() {
        let old = r#"{"theme":"Studio Amber","ui_scale":150}"#;
        let cfg: StandaloneFxConfig = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.default_curve_floor_db, CurveFloorDb::Db96);
        assert_eq!(cfg.ui_scale, 150);
        let fallback = || Some(CurveFloorDb::Db60);
        assert_eq!(
            StandaloneFxConfig::with_floor_fallback(old, fallback).default_curve_floor_db,
            CurveFloorDb::Db60
        );
        let saved = serde_json::to_string(&cfg).unwrap();
        assert_eq!(
            StandaloneFxConfig::with_floor_fallback(&saved, fallback),
            cfg
        );
    }
}
