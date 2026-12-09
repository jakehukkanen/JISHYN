---
trigger: glob
globs: "**/crates/jishyn-ui/**, **/crates/jishyn/src/editor/**, **/crates/plugins/**"
description: Vizia GUI, femtovg, theme, token, and ScrollView/overlay conventions for JISHYN and standalone FX UIs.
---

# Vizia GUI, Theme & FX Unit Rules

## Tokens, Controls & Themes

- Reference `jishyn_ui::tokens::*` for layout dimensions, spacing, knob/pill/header sizes, and `fx_unit_scope_height` instead of inline magic pixel literals.
- Use shared helpers: `controls::bold_label`, `controls::build_*_dropdown` / `ScrollDropdown`, `controls::build_param_readout_box`, and `build_directory_tree_items` (inside a bounded `ScrollView` for nested trees).
- Route **all** `femtovg` and CSS colors (`#rrggbb` and `#rrggbbaa`) through `theme::current_palette(cx)` / `ThemePalette::map_hex_token` (zero raw hex literals outside `theme.rs`).

## Vizia & `femtovg` Footguns

- **No `cx.add_timer(...)`:** `vizia_baseview` never calls `process_timers()`. Extend `mount_ui_frame_sync` (`FrameSyncView` + `FrameSyncToken`) in `crates/jishyn/src/editor/mod_bar.rs`.
- **No `.z_index(...)` inside `ScrollView`, `editor/fx_rack/`, or `jishyn-ui/src/fx_units/`:** Vizia hoists `z_index > 0` views above `ScrollView`'s clip rect. Rely on `ZStack` declaration order, and keep top-level `SelfDirected` overlays at `crates/jishyn/src/editor/` root.
- **No `:focus-within` in CSS** (unsupported by Vizia; crashes Ableton Live).
- **No Unicode arrows or child icon views inside `vizia::Button`:** `default_layout.css` pushes narrow buttons off-center. Use `ArrowButton`, `CrossButton`, or `VectorArrow::caret` in `crates/jishyn-ui/src/controls/icon_buttons.rs`.
- **Clickable `ZStack` overlays:** Apply `.hoverable(false)` only to the underlying canvas (`FxSlotVisualizer`, `PitchGroupModOverlay`) and spacers—never to a container wrapping interactive buttons/dropdowns. Declare overlays *after* the canvas with `.position_type(PositionType::SelfDirected)`.
- **Explicit `femtovg` font binding:** `vg::Paint::color(...)` has an empty font list (`NoFontFound`). Always bind via `jishyn_ui::shell::ensure_canvas_bold_font(canvas, &self.bold_font)` before `canvas.fill_text(...)`.
- **Sticky CSS `opacity`:** Removing a class with `opacity < 1.0` does not reliably restore `1.0`. Always set an explicit `opacity: 1;` base CSS rule on toggleable cards/containers and/or drive `.opacity(...)` reactively in Rust.
- **Split structural vs. value lenses:** Emit `UiEvent::ModValChanged` (`mod_val_rev`), never `UiEvent::ModUiChanged` (`mod_ui_rev`), during continuous drags inside `Binding::new(..., UiData::mod_ui_rev, ...)` so captured widgets (`cx.capture()`) aren't destroyed mid-drag.

## Layout Headroom & FX Units

- Give bold uppercase single-line headers `>= 18 px` height or `Auto`; use `tokens::CONTROL_H` (`20 px`) for compact dropdowns and matching step pills.
- Pair `.child_top(Pixels(0.0))` with `.child_bottom(Stretch(1.0))` when sibling heights differ; match `.class("knob-cell")` / `.knob-title` across sibling columns and prefer `build_flex_knob_cell*` where narrow fixed widths clip labels.
- Set `.min_height(Percentage(100.0))` on a `ScrollView`'s inner `VStack` whenever a trailing `Stretch(1.0)` drop/insert zone must fill remaining lane space.
- All 14 FX slots in `JISHYN` render via shared `crates/jishyn-ui/src/fx_units/` views (no legacy rack fallback). Follow `docs/FX_UNIT_SPEC.md` for FX Unit layout/tokens, and wire all continuous knobs across all tabs to `ModDestination::fx_bus_slot_param(bus, slot, 0..16)`.

## Verification

- Any change under these paths requires the containerized `pluginchamber` gate on **both Linux and macOS** (`./scripts/dev-container.sh bundle-inspect --all && ./scripts/dev-container.sh chamber-scenarios`, plus targeted `chamber-mcp` / new `scenarios/*.toml` checks per `.agents/skills/pluginchamber/SKILL.md`).
- macOS CGL `preview.rs` renders are a fast local visual aid only and never satisfy the `pluginchamber` gate; if Docker/Podman or `pluginchamber` is unavailable, stop and ask the user before pushing or opening a PR.
