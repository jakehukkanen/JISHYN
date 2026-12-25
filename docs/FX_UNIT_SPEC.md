# JISHYN FX Unit & Standalone Plugin Blueprint

Reference checklist for extracting or redesigning any `JISHYN` FX Unit in `crates/jishyn-ui/src/fx_units/<fx>.rs` and `crates/plugins/j-<fx>/`.

---

## 1. Dimensions & Design Tokens (`crates/jishyn-ui/src/tokens.rs`)
- **Card Width:** `FX_UNIT_W = 200.0 px` (`188.0 px` inner width after `CARD_PAD = 6.0` on left/right).
- **Standalone Window Width:** `standalone_fx_card_width(fx_type) + STANDALONE_FX_PAD * 2.0` = **`224 px`** (`200 + 24`).
- **Card Header (`JISHYN` & Standalone):**
  - `FX_UNIT_HEADER_H = 20.0 px` (matches `CONTROL_H` so dropdown labels never clip).
  - `FX_UNIT_ARROW_H = 18.0 px` (`LedToggleSwitch` and `ArrowButton`s centered with `.top(Stretch(1.0)).bottom(Stretch(1.0))`).
- **Standalone Header Bar (`224 px` window, `6 px` horizontal padding):**
  - Left: `[Brand Pill]` + `bold_label(cx, "J-<FX>", "header-title").font_size(11.5)` (fits full names like `J-DISPERSION` cleanly).
  - Right: `22 × 22 px` cogwheel button (`GearIcon`) toggling an in-card **Settings** view (`THEME` + `UI SCALE` backed by shared `standalone-fx.json`, synced on window reopen).
- **Scope Height (`fx_unit_scope_height`):**
  - Scopeless (`Utility`, `Chorus`, `Delay`, `Reverb`): `0.0 px`
  - Medium (`OTT` [2-tab `MAIN | BANDS`, `224 × 334 px` standalone], `Flanger`, `Phaser`): `FX_UNIT_SCOPE_H = 64.0 px` (`2.94:1`)
  - Tall (`Color`, `JSatClipper`, `Limiter`, `Filter`, `MultibandDist`, `Distortion`, `TubeResonator`, `Diopser`): `FX_UNIT_SCOPE_TALL_H = 80.0 px` (`2.35:1`)

---

### Expanded Standalone

Workstations outside the rack use `ExpandedStandaloneHeaderSpec` and `build_expanded_standalone_shell` to supply a title, logical window size, extra header controls and a custom body. HENSHYN uses 720 × 452 px. J-MBDist uses 720 × 520 px for the draggable crossover scope, three simultaneous band cards and a crossover/master strip. J-COLOR uses 480 × 532 px for its 186 px spectrum, 146 px pitch-class keyboard and 126 px deck. MAIN and SCULPT each have five 42 px knobs. The SCALE menu saves three-state voicings relative to C in the ecosystem config file `j-color-scales.json`. All three use a 34 px header and 12 px chassis padding. The gear opens a centered 260 × 148 px Settings card. Live editors pass `persist_settings = true`. PNG previews pass `false` to skip settings writes and initial scale synchronization. Initialize with `expanded_standalone_default_state(width, height)` and use `create_standalone_fx_editor` for inspector support and theme and scale synchronization through `standalone-fx.json` on reopen. Compact FX Units continue to use the 224 px shell.

### Shared FX pop-out

Mount `build_fx_popout_overlay` at the editor root, outside the lane scroll views. The shell centers a workspace with a 34 px header, slot badge, title, enabled switch, optional effect controls and close button. Escape, a click on the scrim or a slot type change closes it. Hosts can supply draggable modulation sources below the workspace.

The **Color** FX Unit in **SPECTRAL** uses an 80 px interactive spectrum, three 20 px strips and a single 46 px PULL, SNAP and MIX row. EDIT opens the shared 480 × 532 J-COLOR workstation. The rack stores active and suppressed notes as separate masks. Both editors use the same scale library.

## 2. Scope Overlays & `ScrollView` Clipping
- **Never place visible controls/pills on top of scopes:** Only transparent direct-manipulation overlays (such as `MultibandXoverDragOverlay`) may sit in a `ZStack` over `FxSlotVisualizer`. Place all toggle buttons, enable/solo pills, and mode selectors in dedicated `CONTROL_H` (`20.0 px`) strips below the scope or tab bar.
- Place `FxSlotVisualizer` first inside any `ZStack` with `.hoverable(false)`, and declare transparent drag overlays **after** the visualizer with `.position_type(PositionType::SelfDirected)`.
- **NEVER use `.z_index(...)` inside a `ScrollView`:** Vizia hoists `z_index > 0` elements into a global bucket above `ScrollView`'s clip rect, causing scrolled-out buttons to float over `BUS A/B/C` headers. `ZStack` declaration order already handles drawing and hit-testing.

---

## 3. Tab Bars, Context Strips & Constant Height
- **Tab Bar (if tabbed)** uses `build_segmented_tab_bar` at `tokens::PILL_H` (18 px). Equal-width segments share a rounded border and 1 px dividers. Keep independent parameter toggles in a separate strip.
- **Context / Mode Strip:** Fixed `height(Pixels(tokens::CONTROL_H))` (`20.0 px`) across **all** tabs so card and standalone window heights never jump when switching tabs (e.g., live parameter readout on the main tab, `[● ON/OFF] [Mode ▼]` on sub-tabs).

---

## 4. Equidistant `2×2` Knob Grid (and `2×1` Rows)
- Use `KNOB_FX_UNIT_2X2 = 46.0 px` knobs (`FX_UNIT_KNOB_ROW_2X2_H = 64.0 px` per row).
- Add `.class("fx-unit-2x2")` to the knob grid container so `.fx-full-card .fx-unit-2x2 .knob-title` renders at `9.5 pt` inside `height(Pixels(tokens::KNOB_TITLE_H))` (`15.0 px`) with `.row_between(Pixels(tokens::SPACE_XS))` (`2.0 px`).
- On each 2-knob `HStack` row:
  - `.col_between(Pixels(0.0))`
  - `.child_left(Pixels(tokens::FX_UNIT_2X2_INSET_X))` (`27.0 px`)
  - `.child_right(Pixels(tokens::FX_UNIT_2X2_INSET_X))` (`27.0 px`)
  - Knob centers land at `66.5 px` and `133.5 px` inside the `200 px` card (**equidistant `66.5 / 67.0 / 66.5 px`**).
- On the `2×2` `VStack`:
  - `.row_between(Pixels(tokens::SPACE_MD))` (`6.0 px`)
  - `.top(Pixels(tokens::FX_UNIT_2X2_TOP_PAD))` (`10.0 px`)
  - `.bottom(Pixels(tokens::FX_UNIT_2X2_BOTTOM_PAD))` (`6.0 px`)
  - Enforces visual vertical equidistance (`~17 px` each) between the bottom of the scope/tab/dropdown and Row 1 labels, between Row 1 knobs and Row 2 labels, and between Row 2 knobs and the bottom of the FX card.
- **5-Knob `3-over-2` Layout (e.g. `Filter`):** Row 1 uses 3 `46 px` knobs with `.child_left(Pixels(tokens::SPACE_SM)).child_right(Pixels(tokens::SPACE_SM))`, and Row 2 uses 2 `46 px` knobs with `FX_UNIT_2X2_INSET_X`. Dim mode-specific knobs (like `FREQ 2`) via `.enabled_by(...)` so layout height and modulation drop rects stay stable across mode switches.

---

## 5. Modulation Wiring
- **Continuous knobs across all tabs must be modulatable** in `JISHYN` via `ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 0..16)`. Exclude OTT and Limiter `LOOK` from the modulation matrix, knob drop targets, and scope offsets so the DSP delay matches host PDC. Both controls support host automation.
- `RotaryKnob::drop` automatically calls `ModUiHost::unregister_drop_rect` on unmount so tab/sub-tab switches never leave stale drop rects.
- Ensure `slot_scope_snapshot` in `crates/jishyn-ui/src/scopes/fx_scopes/` and `FxBusState::process` in `jishyn-dsp/src/fx/mod.rs` both apply modulation offsets for all active tab parameters.

---

## 6. Shared `nih_plug::Enum` Parameters (`crates/jishyn-ui/src/fx_units/params.rs`)
- `jishyn-dsp` intentionally has **zero `nih_plug` dependency**, while `jishyn-ui` depends on `nih_plug` and is shared by both `crates/jishyn/` and `crates/plugins/j-*/`.
- Consolidate all shared `nih_plug::Enum` parameter types, DSP `From` conversions, and dropdown item tables (`DistortionModeParam`, `DiopserStagesParam`, `FilterModeParam`, `FxFilterSlopeParam`) in `crates/jishyn-ui/src/fx_units/params.rs` (re-exported via `jishyn_ui::fx_units::*`).
- `crates/jishyn/src/params/` re-exports these enums verbatim so `JISHYN` presets remain 100% binary/JSON compatible while sharing a single source of truth with standalone FX plugins.

---

## 7. Verification Gate
1. **Visual & Runtime Verification (zero clipping, alignment, constant tab height):** Pass the containerized `pluginchamber` gate on **both Linux and macOS** per `.agents/skills/pluginchamber/SKILL.md` (`./scripts/dev-container.sh bundle-inspect --all` + `chamber-scenarios` + `chamber-mcp` on every tab, plus a `scenarios/*.toml` smoke test for new plugins; macOS CGL `preview_j_<fx>`/`preview_jishyn` is a quick local visual aid only, never a substitute).
2. `./scripts/dev-container.sh check` (Linux/NixOS) or `cargo test --offline --workspace` (macOS), zero project warnings.
3. `./scripts/dev-container.sh bundle --all` (Linux/NixOS) or `cargo xtask bundle-all --release --offline` (macOS), zero project warnings.
