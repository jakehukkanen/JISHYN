---
trigger: glob
globs: "**/crates/jishyn-dsp/**, **/crates/jishyn/src/lib.rs, **/crates/jishyn/src/params/**, **/crates/jishyn/src/presets/**"
description: Real-time audio safety, wait-free FX provisioning, parameter hygiene, and preset migration rules.
---

# DSP, RT-Safety, Parameters & Preset Rules

## Real-Time Audio Thread Safety

- **Zero alloc AND zero drop in `process()`:** Never allocate (`Vec`, `Box`, `String`, `format!`, `.collect()`, `Arc::new`), deallocate/drop heap-owned state (e.g. `ActiveFxEngine`), lock blocking mutexes, or do I/O on the audio thread.
- **Wait-free lazy FX provisioning:** Swap lazily provisioned engines via `FxEngineSwapQueue` and retire displaced engines to its garbage ring drained off-thread by the plugin-owned `FxProvisionWorker` (for headless DAW automation / `pluginval` fuzzing). Never call `context.execute_background(...)` from `process()`.
- **Numerical & rate invariance:** Flush denormals (`flush_denormal`), preserve idle sleep recovery (`track_idle`), guard feedback and resonant filters against NaN/Inf, smooth discontinuous parameter jumps, and derive coefficients/delay lengths/rates from `sample_rate` for block-size invariance.
- **Self-contained FX DSP:** Keep `crates/jishyn-dsp/src/fx/` behavior self-contained on `FxSlotParams` (never read global synth flags like `hq_mode`/`EngineMode`) so standalone plugins in `crates/plugins/*` and `JISHYN` rack slots stay 1:1.

## Parameters & CLAP/VST3 Hygiene

- `jishyn-dsp` must keep **zero `nih_plug` dependency**. House shared `nih_plug::Enum` parameter types and paired formatter helpers (`fx_slot_float_param`, `assert_all_params_text_roundtrip`) in `crates/jishyn-ui/src/fx_units/{params,formatters}.rs`, and re-export enums in `crates/jishyn/src/params/`.
- Prefer `EnumParam` over custom-formatted `IntParam` for non-linear discrete musical sets for automatic CLAP `param-conversions` roundtrips and readable preset JSON.
- Every parameter with a custom `with_value_to_string` must pair a matching `with_string_to_value`.
- Report PDC in `initialize()` and seed `PdcDebouncer` there. In `process()` report only after 250 ms of stable latency. The patched `nih-plug` CLAP wrapper uses `is_activated` to request a host restart.

## Preset Stability & Migrations

- Never rename existing `#[id = "..."]` strings or remove/reorder `#[derive(Enum)]` variants without backward-compatibility aliases or migrations in `crates/jishyn/src/presets/migrate.rs`.
- Whenever expanding an `EnumParam` variant count or `IntParam` range, or changing defaults, add a versioned migration rule in `presets/migrate.rs` and cover it with a legacy-patch regression test in `crates/jishyn/tests/preset_and_hygiene.rs`.
