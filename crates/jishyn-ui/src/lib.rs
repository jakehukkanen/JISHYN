//! Shared Vizia / `femtovg` UI kit, design tokens, themes, scopes, FX Unit views,
//! and headless PNG preview renderer for the `JISHYN` plugin ecosystem.

pub mod controls;
#[cfg(any(target_os = "linux", feature = "ui-inspector"))]
pub mod editor_window;
pub mod fx_rack;
pub mod fx_units;
#[cfg(feature = "ui-inspector")]
pub mod inspector;
pub mod preview;
pub mod scopes;
pub mod shell;
pub mod theme;
pub mod tokens;
pub mod widgets;

pub use shell::{
    ModUiHost, NoopGuiContext, TooltipState, UiKitEvent, UiShellState, build_tooltip_overlay,
    notify_baseview_resize_macos, register_fonts,
};
pub use theme::ThemePalette;
