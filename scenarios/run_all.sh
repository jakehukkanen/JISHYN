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
        "scenarios/insert_drive_mod_arc.toml"
        "scenarios/global_coarse_matrix.toml"
        "scenarios/matrix_cascading_dropdowns.toml"
        "scenarios/matrix_depth_tooltip.toml"
        "scenarios/lfo_sync_mode.toml"
        "scenarios/ui_lint_scale.toml"
        "scenarios/settings_view.toml"
        "scenarios/noise_osc_audio_mod.toml"
        "scenarios/pr43_custom_wavetable_sync.toml"
        "scenarios/pr43_standalone_scale_sync.toml"
        "scenarios/j_ott_bands_scope.toml"
        "scenarios/j_tuberes_smoke.toml"
        "scenarios/j_freqshift_smoke.toml"
        "scenarios/j_talkwah_smoke.toml"
        "scenarios/henshyn_smoke.toml"
        "scenarios/j_color_smoke.toml"
        "scenarios/j_eq_smoke.toml"
        "scenarios/jishyn_color_fx_unit.toml"
        "scenarios/jishyn_eq_fx_unit.toml"
        "scenarios/fx_popout_slot_and_top_seam.toml"
        "scenarios/shynkick_smoke.toml"
        "scenarios/j_limiter_smoke.toml"
        "scenarios/j_phaser_smoke.toml"
        "scenarios/j_mbdist_smoke.toml"
        "scenarios/j_filter_smoke.toml"
        "scenarios/filter_mix.toml"
        "scenarios/gate_and_routing.toml"
        "scenarios/synth_layout.toml"
        "scenarios/mod_curve_presets.toml"
        "scenarios/j_convolution_smoke.toml"
        "scenarios/preset_name_dirty.toml"
        "scenarios/preset_rapid_switch_robustness.toml"
        "scenarios/snapping_basic_shapes.toml"
        "scenarios/j_meter_smoke.toml"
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
  "ui_scale": 100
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
        # Isolate persisted settings and saved presets per format from the shared fixtures.
        scenario_home="${TMP_HOME}"
        if [[ "${scen}" == *"j_eq_smoke.toml" || "${scen}" == *"shynkick_smoke.toml" || "${scen}" == *"settings_view.toml" || "${scen}" == *"henshyn_smoke.toml" || "${scen}" == *"j_color_smoke.toml" ]]; then
            scenario_home="${TMP_ROOT}/$(basename "${scen}")-${fmt}"
            mkdir -p "${scenario_home}"
        fi
        if [[ "${scen}" == *"henshyn_smoke.toml" || "${scen}" == *"j_color_smoke.toml" ]]; then
            bank="${scenario_home}/Documents/JISHYN/Presets/HENSHYN"
            if [[ "${scen}" == *"j_color_smoke.toml" ]]; then
                bank="${scenario_home}/Documents/JISHYN/Presets/J-COLOR"
                # The same 32% threshold drag reads as normalized in CLAP and plain dB in VST3.
                if [[ "${fmt}" == "vst3" ]]; then
                    sed -i '/^param_id = "1273040956"$/!b;n;s/^expected = 0.32$/expected = -48.96/' "${target_scen}"
                fi
            fi
            mkdir -p "${bank}"
            printf '{}\n' > "${bank}/invalid.json"
        fi
        if [[ "${scen}" == *"mod_curve_presets.toml" ]]; then
            scenario_home="${TMP_ROOT}/mod-curves-${fmt}"
            mkdir -p "${scenario_home}/.config/jishyn"
            cp "${TMP_HOME}/.config/jishyn/config.json" "${scenario_home}/.config/jishyn/"
            library="${scenario_home}/Documents/JISHYN"
            mkdir -p "${library}/ModSeq" "${library}/LFO"
            printf '%s\n' '{"kind":"modseq","name":"Sequence One","steps":[{"start_level":0.23}]}' > "${library}/ModSeq/Sequence File.json"
            printf '%s\n' '{"kind":"lfo","name":"Curve One","curve":{"num_nodes":2,"nodes":[{"level_y":1},{"time_x":1}]}}' > "${library}/LFO/Curve File.json"
        fi
        if [[ "${scen}" == *"shynkick_smoke.toml" ]]; then
            samples="${scenario_home}/Documents/JISHYN/Samples"
            mkdir -p "${samples}/Drums"
            cp "${IR_DIR}/test_ir.wav" "${samples}/Drums/kick.wav"
            cp "${IR_DIR}/test_ir.wav" "${samples}/preview.wav"
            python3 scenarios/drop_reference.py "${IR_DIR}/test_ir.wav" &
            drop_pid=$!
        fi
        HOME="${scenario_home}" "${PLUGINCHAMBER_BIN}" run "${target_scen}"
        if [[ "${scen}" == *"shynkick_smoke.toml" ]]; then
            wait "${drop_pid}"
        fi
        if [[ "${scen}" == *"settings_view.toml" ]]; then
            python3 - "${scenario_home}" <<'PYTHON'
import json
from pathlib import Path
import sys

home = Path(sys.argv[1])
cfg = json.loads((home / ".config/jishyn/config.json").read_text())
assert cfg["folders_initialized"] is True
assert cfg["show_osc_wt_tab"] is True
assert cfg["show_header_osc_scopes"] is True
assert cfg["filter_drive_db"] is False
assert cfg["osc_warp_drive_db"] is True
for folder in ("Presets", "Wavetables", "Impulses"):
    path = home / "Documents/JISHYN" / folder
    assert path.is_dir() and cfg[folder.lower() + "_dir"] == str(path), folder
PYTHON
        fi
    done
done

echo "All JISHYN CLAP and VST3 scenarios passed!"
