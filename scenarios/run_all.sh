#!/usr/bin/env bash
# Runs all JISHYN pluginchamber scenarios against BOTH .clap and .vst3 builds
# using an isolated temporary HOME so user configs under ~/.config/jishyn/ are untouched.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLUGINCHAMBER_BIN="${PLUGINCHAMBER_BIN:-pluginchamber}"
BUNDLE_DIR="${BUNDLE_DIR:-target/inspect/bundled}"

if [[ $# -gt 0 ]]; then
    SCENARIOS=("$@")
else
    SCENARIOS=(
        "scenarios/daw_automation_dimming.toml"
        "scenarios/mpe_pitch_bend_scope.toml"
        "scenarios/modseq_drag_to_knob.toml"
        "scenarios/ui_lint_scale.toml"
        "scenarios/pr43_custom_wavetable_sync.toml"
        "scenarios/pr43_standalone_scale_sync.toml"
        "scenarios/j_ott_bands_scope.toml"
        "scenarios/j_tuberes_smoke.toml"
        "scenarios/j_freqshift_smoke.toml"
        "scenarios/j_talkwah_smoke.toml"
        "scenarios/j_phaser_smoke.toml"
        "scenarios/j_filter_smoke.toml"
        "scenarios/filter_mix.toml"
        "scenarios/j_convolution_smoke.toml"
        "scenarios/preset_name_dirty.toml"
        "scenarios/preset_rapid_switch_robustness.toml"
        "scenarios/snapping_basic_shapes.toml"
    )
fi

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "${TMP_ROOT}"' EXIT

TMP_HOME="${TMP_ROOT}/home"
WT_DIR="${TMP_ROOT}/wavetables"
IR_DIR="${TMP_ROOT}/impulses"
PRESETS_DIR="${TMP_ROOT}/presets"
mkdir -p "${TMP_HOME}/.config/jishyn" "${WT_DIR}" "${IR_DIR}" "${PRESETS_DIR}"

cat > "${PRESETS_DIR}/Test Preset.json" <<'JSON'
{
  "version": 2,
  "name": "Test Preset"
}
JSON

cat > "${PRESETS_DIR}/Heavy Rack Preset.json" <<JSON
{
  "version": 2,
  "name": "Heavy Rack Preset",
  "enum_names": {
    "wt_select_1": "Custom .WAV",
    "fx_type_1": "OTT",
    "fx_type_2": "Reverb",
    "bus_b_fx_type_1": "Distortion",
    "bus_c_fx_type_1": "Limiter"
  },
  "plain_params": {
    "fx_stack_1": 2.0,
    "fx_stack_2": 2.0,
    "fx_p4_2": 0.35
  },
  "wavetable_paths": ["${WT_DIR}/test_fixture.wav", "", "", ""]
}
JSON

printf '{ corrupt json fixture' > "${PRESETS_DIR}/Corrupt Preset.json"

# Generate a deterministic 2048-sample single-cycle sawtooth WAV fixture (no binary committed to git).
python3 - "${WT_DIR}/test_fixture.wav" "${IR_DIR}/test_ir.wav" <<'PY'
import math, struct, sys, wave

n = 2048
samples = [int(((2.0 * i / n) - 1.0) * 30000.0) for i in range(n)]
with wave.open(sys.argv[1], "wb") as wf:
    wf.setnchannels(1)
    wf.setsampwidth(2)
    wf.setframerate(44100)
    wf.writeframes(struct.pack(f"<{n}h", *samples))

# Deterministic 0.35s stereo exponentially-decaying synthetic impulse response (no binary committed to git).
ir_len = 15435
ir_frames = []
for i in range(ir_len):
    env = math.exp(-6.5 * i / ir_len)
    l = math.sin(i * 0.173) * env * 24000.0
    r = math.cos(i * 0.211) * env * 24000.0
    ir_frames.append(int(max(-32767, min(32767, l))))
    ir_frames.append(int(max(-32767, min(32767, r))))
with wave.open(sys.argv[2], "wb") as wf:
    wf.setnchannels(2)
    wf.setsampwidth(2)
    wf.setframerate(44100)
    wf.writeframes(struct.pack(f"<{len(ir_frames)}h", *ir_frames))
PY

cat > "${TMP_HOME}/.config/jishyn/config.json" <<JSON
{
  "presets_dir": "${PRESETS_DIR}",
  "wavetables_dir": "${WT_DIR}",
  "impulses_dir": "${IR_DIR}",
  "theme": "Studio Amber",
  "ui_scale": 100,
  "gear_radius": 0.32
}
JSON

write_standalone_cfg() {
    local scale="$1"
    cat > "${TMP_HOME}/.config/jishyn/standalone-fx.json" <<JSON
{
  "theme": "Studio Amber",
  "ui_scale": ${scale},
  "impulses_dir": "${IR_DIR}"
}
JSON
}

cd "${REPO_ROOT}"

for fmt in clap vst3; do
    fmt_upper="$(printf '%s' "${fmt}" | tr '[:lower:]' '[:upper:]')"
    echo "=== Running JISHYN pluginchamber scenarios (${fmt_upper}) ==="
    for scen in "${SCENARIOS[@]}"; do
        if [[ "${scen}" == *"pr43_standalone_scale_sync.toml" ]]; then
            write_standalone_cfg 150
        else
            write_standalone_cfg 100
        fi
        target_scen="${TMP_ROOT}/$(basename "${scen}" .toml)_${fmt}.toml"
        if [[ "${fmt}" == "clap" ]]; then
            sed -e "s|target/inspect/bundled|${BUNDLE_DIR}|g" "${scen}" > "${target_scen}"
        else
            sed -e "s|target/inspect/bundled|${BUNDLE_DIR}|g" -e 's/\.clap/.vst3/g' "${scen}" > "${target_scen}"
        fi
        echo "--> [${fmt}] ${scen}"
        HOME="${TMP_HOME}" "${PLUGINCHAMBER_BIN}" run "${target_scen}"
    done
done

echo "All JISHYN CLAP and VST3 scenarios passed!"
