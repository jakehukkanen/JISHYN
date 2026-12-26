---
name: pluginchamber
description: >-
  Run containerized Linux/macOS builds, Tier 1 UI inspector bundles (`bundle-inspect`),
  and `pluginchamber` visual/runtime/layout checks (`chamber-scenarios`, `chamber-run`,
  `chamber-inspect`, `chamber-mcp`) for JISHYN and standalone FX plugins.
  Use whenever visually inspecting GUIs, running `ui_lint_layout`/`ui_dump`/`ui_click`,
  or testing compiled `.clap`/`.vst3` bundles on either Linux or macOS.
---

# `pluginchamber` & Visual Verification Runbook

## Containerized Verification (Linux Podman & macOS Docker/OrbStack/Podman)

`pluginchamber` hosts real compiled Linux `.clap`/`.vst3` bundles inside Ubuntu 22.04 containers with `Xvfb` + Mesa `llvmpipe`. **Both Linux/NixOS and macOS Apple Silicon hosts must use `./scripts/dev-container.sh`** (which auto-detects `podman` or `docker` and resolves both `localhost/<image>:latest` and `<image>:latest`):

- **Build inside `jishyn-dev`:** Use `./scripts/dev-container.sh` (backed by persistent volumes `jishyn-linux-target-2204` and `pluginchamber-cargo-registry`). Never feed NixOS host binaries or macOS Mach-O binaries into `pluginchamber`—the container requires Ubuntu 22.04 ELF bundles built by `dev-container.sh`.
- **Sandbox note:** Podman/Docker require host container runtime access; retry `./scripts/dev-container.sh` with `BypassSandbox: true` if sandboxed execution blocks container calls.
- **Unavailable runtime (fail-closed):** If Docker/Podman or `~/Projects/pluginchamber` is not running/available on a macOS host, **stop and ask the user**—never silently downgrade to `preview.rs` or open a PR claiming verification passed.
- **Parallel-safe `pluginchamber` (`~/Projects/pluginchamber`, `pluginchamber-dev`):** Invoke via `./scripts/dev-container.sh chamber-scenarios`, `chamber-run <args...>`, `chamber-inspect <args...>`, or `chamber-mcp [args...]`. Each invocation runs in a fresh `--rm` container with its own `Xvfb :99` + Mesa `llvmpipe` (`GLX_FRAMEBUFFER_SRGB_CAPABLE_ARB=1`) and mounts:
  - `/workspace` → `pluginchamber` repo (`:ro`), `/workspace/target` → `pluginchamber-cargo-target-2204` (`:ro`)
  - `/jishyn` → JISHYN repo (`:rw`, for temporary captures/scenarios)
  - `/jishyn-target` → `jishyn-linux-target-2204` (`:ro`), exposing:
    - Clean release bundles: `/jishyn-target/bundled/*.{clap,vst3}`
    - Dev UI-inspector bundles: `/jishyn-target/inspect/bundled/*.{clap,vst3}`

### Tier 1 UI Inspector & Scenario Workflow (`bundle-inspect` + `chamber-scenarios`)

1. Build dev-only Linux inspector bundles without touching clean release bundles (same command on Linux and macOS; supports `--summary` and multiple packages in one Cargo invocation):
   ```bash
   ./scripts/dev-container.sh --summary bundle-inspect --all          # or one/more pkgs, e.g. `bundle-inspect j-eq jishyn`
   ```
2. Run the parallelized CLAP + VST3 scenario regression suite (`scenarios/run_all.sh` spawns up to 4 isolated `Xvfb` + `HOME` workers by default, overridable via `--jobs N` / `PLUGINCHAMBER_JOBS`; pass specific `scenarios/*.toml` paths for targeted reruns):
   ```bash
   ./scripts/dev-container.sh --summary chamber-scenarios
   ```
   For single-command targeted verification (rustfmt + clippy/tests + targeted `bundle-inspect` + targeted `chamber-scenarios` with concise summary output and zero shell redirects):
   ```bash
   ./scripts/dev-container.sh verify-fast --fmt <rs...> --pkgs <pkg...> --scenarios <scen.toml...>
   ```
3. For targeted interactive checks, load `/jishyn-target/inspect/bundled/jishyn.clap` (or `j-<fx>.clap`) via `chamber-mcp` / `chamber-run` to run Tier 1 inspector checks (`ui_lint_layout`, `ui_dump`, `ui_find`, `ui_click`), screenshot captures, and finite non-silent audio checks.
4. When adding a new standalone FX plugin or major FX Unit/UI feature, add/update a deterministic `scenarios/*.toml` scenario and register it in `scenarios/run_all.sh`.
5. Keep clean release bundles (`./scripts/dev-container.sh bundle --all` → `/jishyn-target/bundled/`) for release verification, `pluginval --strictness-level 8`, and `clap-validator`.
6. Delete any temporary capture PNGs/JSONs under `/jishyn` before committing.

## macOS CGL Previews (Supplemental Visual Aid Only)

> **Not a substitute for `pluginchamber`:** `preview.rs` renders a single static CGL frame without `ui_lint_layout`, multi-tab/DPI interaction, `scenarios/run_all.sh`, or real CLAP/VST3 host/audio/state loading. Use it only for rapid local layout iteration alongside (never instead of) the containerized `pluginchamber` gate above.

- `crates/jishyn-ui/src/preview.rs` (`preview_jishyn`, `preview_j_<fx>`) is **macOS CGL-only**:
  - `cargo run --offline -p j-<fx> --example preview_j_<fx> -- --out target/previews/j-<fx>-100.png`
  - `cargo run --offline -p jishyn --example preview_jishyn -- --out target/previews/jishyn-<fx>-100.png`
