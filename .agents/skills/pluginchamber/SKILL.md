---
name: pluginchamber
description: >-
  Run containerized Linux/NixOS builds, Tier 1 UI inspector bundles (`bundle-inspect`),
  and `pluginchamber` visual/runtime/layout checks (`chamber-run`, `chamber-inspect`,
  `chamber-mcp`), plus macOS `preview.rs` visual verification for JISHYN and standalone FX plugins.
  Use whenever visually inspecting GUIs, running `ui_lint_layout`/`ui_dump`/`ui_click`,
  or testing compiled `.clap`/`.vst3` bundles.
---

# `pluginchamber` & Visual Verification Runbook

## Linux / NixOS (Ubuntu 22.04 Podman Containers)

- **Always build inside Podman (`localhost/jishyn-dev:latest`):** Use `./scripts/dev-container.sh` (backed by persistent volumes `jishyn-linux-target-2204` and `pluginchamber-cargo-registry`). Never compile `.clap`/`.vst3` bundles in a NixOS host shell for `pluginchamber` (`/nix/store`-linked binaries cannot `dlopen` inside Ubuntu 22.04).
- **Sandbox note:** Podman requires host user-namespace/storage access; retry `./scripts/dev-container.sh` commands with `BypassSandbox: true` if sandboxed execution blocks Podman.
- **Parallel-safe `pluginchamber` (`~/Projects/pluginchamber`, `localhost/pluginchamber-dev:latest`):** Always invoke via `./scripts/dev-container.sh chamber-run <args...>`, `chamber-inspect <args...>`, or `chamber-mcp [args...]`. Each invocation runs in a fresh `podman run --rm` container with its own `Xvfb :99` + Mesa `llvmpipe` (`GLX_FRAMEBUFFER_SRGB_CAPABLE_ARB=1`) and read-only mounts:
  - `/workspace` → `pluginchamber` repo (`:ro`), `/workspace/target` → `pluginchamber-cargo-target-2204` (`:ro`)
  - `/jishyn` → JISHYN repo (`:rw`, for temporary captures/scenarios)
  - `/jishyn-target` → `jishyn-linux-target-2204` (`:ro`), exposing:
    - Clean release bundles: `/jishyn-target/bundled/*.{clap,vst3}`
    - Dev UI-inspector bundles: `/jishyn-target/inspect/bundled/*.{clap,vst3}`

### Tier 1 UI Inspector Workflow (`bundle-inspect`)

1. Build dev-only inspector bundles without touching clean release bundles:
   ```bash
   ./scripts/dev-container.sh bundle-inspect [pkg|--all]   # default: jishyn
   ```
   *(macOS equivalent: `CARGO_TARGET_DIR=target/inspect cargo xtask bundle jishyn --release --features ui-inspector`.)*
2. Load `/jishyn-target/inspect/bundled/jishyn.clap` (or `j-<fx>.clap`) via `chamber-mcp` / `chamber-run` to run Tier 1 inspector checks (`ui_lint_layout`, `ui_dump`, `ui_find`, `ui_click`), screenshot captures, and finite non-silent audio checks.
3. Keep clean release bundles (`./scripts/dev-container.sh bundle --all` → `/jishyn-target/bundled/`) for release verification, `pluginval --strictness-level 8`, and `clap-validator`.
4. Delete any temporary capture PNGs/JSONs under `/jishyn` before committing.

## macOS (CGL Headless Previews)

- `crates/jishyn-ui/src/preview.rs` (`preview_jishyn`, `preview_j_<fx>`) is **macOS CGL-only**:
  - `cargo run --offline -p j-<fx> --example preview_j_<fx> -- --out target/previews/j-<fx>-100.png`
  - `cargo run --offline -p jishyn --example preview_jishyn -- --out target/previews/jishyn-<fx>-100.png`
