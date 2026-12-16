# JISHYN — Agent Guide

## Workspace Map

- `crates/jishyn-dsp/`: Pure Rust RT audio engine (**zero `nih_plug` dependency**). Core synth (`engine.rs`, `voice/`, `oscillator.rs`, `filter/`, `insert.rs`), 3-lane FX rack (`fx/`), 256-slot mod matrix (`mod_matrix/`), 8-slot `MODSEQ`/`MSEG` (`modseq/`).
- `crates/jishyn-ui/`: Shared Vizia/`femtovg` UI kit (`tokens.rs`, `theme.css`, `theme.rs`, `widgets/`, `controls/`, `scopes/`), shared `200 px` FX Unit views (`fx_units/`), shared `nih_plug::Enum` params & formatters (`fx_units/{params,formatters}.rs`), standalone shell (`fx_units/standalone_shell.rs`), and macOS-only CGL preview (`preview.rs`).
- `crates/jishyn/`: Main VST3/CLAP synth (`src/lib.rs`, `src/params/`, `src/presets/{mod,config,migrate}.rs`, `src/editor/` with `fx_rack/`, `modseq/`, `mod_bar.rs`, and top-level overlays at `editor/` root).
- `crates/plugins/j-*/`: 14 standalone FX VST3/CLAP plugins sharing `jishyn-dsp` + `jishyn-ui` FX Units.
- `docs/FX_UNIT_SPEC.md`, `docs/USER_GUIDE.md`, `scripts/dev-container.sh`.

## Universal Invariants

- **RT Audio Safety:** Zero heap allocations *and* zero drops/deallocs in audio-thread `process()`. Keep `fx/` DSP self-contained on `FxSlotParams` (never couple to global synth flags like `hq_mode`). Report PDC in `initialize()` and via `PdcDebouncer` in `process()` (patched CLAP `is_activated`).
- **Preset & Param Stability:** Never rename `#[id = "..."]` strings or reorder/remove `Enum` variants without a migration in `crates/jishyn/src/presets/migrate.rs`. Pair every custom `with_value_to_string` with `with_string_to_value`.
- **Terminology:** Always name slot effect cards **`FX Unit`** (`fx_unit` / `FX_UNIT_*`), never `snapin`. Do not reference third-party synth/plugin brand names in code, comments, commits, PRs, or docs.
- **Feature Lifecycle:** `/spec-milestone-item` → `/implement-issue #<n>` → `/code-review` → `/merge`.

## Build & Verification

- **Linux / NixOS (standard):** Always build, test, and bundle inside the Ubuntu 22.04 Podman container via `./scripts/dev-container.sh` (never build NixOS host `.clap`/`.vst3` bundles for `pluginchamber`; use `BypassSandbox: true` if sandboxed execution blocks Podman):
  - `./scripts/dev-container.sh exec rustfmt --edition 2024 --check <new-rs-files>`
  - `./scripts/dev-container.sh check` (workspace clippy `-D warnings` + all tests)
  - `./scripts/dev-container.sh bundle --all` (zero project compiler warnings)
- **macOS:**
  - `rustfmt --edition 2024 --check <new-rs-files>`
  - `cargo clippy --offline --workspace --all-targets -- -D warnings -A semicolon_in_expressions_from_macros -A semicolon_in_expressions_from_non_local_macros -A clippy::collapsible_if -A clippy::collapsible_match -A clippy::clone_on_copy -A clippy::field_reassign_with_default -A clippy::too_many_arguments -A clippy::type_complexity`
  - `cargo test --offline --workspace`, `cargo xtask bundle-all --release --offline`
- **`pluginchamber` Gate (Linux Podman & macOS Docker/OrbStack/Podman):** Required whenever UI or plugin runtime behavior changes: `./scripts/dev-container.sh bundle-inspect --all && ./scripts/dev-container.sh chamber-scenarios` (plus targeted `chamber-mcp`/scenario checks per `.agents/skills/pluginchamber/SKILL.md`). macOS `preview.rs` is a quick local visual aid only—never a substitute.

## Scoped Rules & On-Demand Docs

> **Non-Antigravity agents (e.g. Codex):** `.agents/rules/*.md` globs are not auto-loaded—read `git-workflow.md` always, `vizia-ui.md` before UI edits, and `dsp-rt.md` before DSP/param/preset edits.

- **Git, PRs & GitHub security (always-on):** `.agents/rules/git-workflow.md`
- **Editing Vizia UI / themes / widgets:** `.agents/rules/vizia-ui.md`
- **Editing DSP / params / presets:** `.agents/rules/dsp-rt.md`
- **Redesigning or extracting an FX Unit:** Read `docs/FX_UNIT_SPEC.md` (and use the `standalone-fx` skill)
- **Visual / runtime verification (`pluginchamber`, `bundle-inspect`, `chamber-scenarios`):** Use the `pluginchamber` skill (`.agents/skills/pluginchamber/SKILL.md`)
