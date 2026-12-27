#!/usr/bin/env bash
# Runs JISHYN pluginchamber scenarios against BOTH .clap and .vst3 builds
# using isolated temporary HOME directories (and isolated Xvfb displays when parallelized)
# so user configs under ~/.config/jishyn/ and X11 focus/XDND targets never collide.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLUGINCHAMBER_BIN="${PLUGINCHAMBER_BIN:-pluginchamber}"
BUNDLE_DIR="${BUNDLE_DIR:-target/inspect/bundled}"
SUMMARY="${PLUGINCHAMBER_SUMMARY:-0}"
JOBS="${PLUGINCHAMBER_JOBS:-}"

SCENARIOS=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --summary)
            SUMMARY=1
            shift
            ;;
        --verbose)
            SUMMARY=0
            shift
            ;;
        --jobs|-j)
            if [[ $# -lt 2 ]]; then
                echo "Error: $1 requires an integer argument" >&2
                exit 2
            fi
            JOBS="$2"
            shift 2
            ;;
        --jobs=*)
            JOBS="${1#*=}"
            shift
            ;;
        --)
            shift
            while [[ $# -gt 0 ]]; do
                SCENARIOS+=("$1")
                shift
            done
            ;;
        -*)
            echo "Error: unknown option: $1" >&2
            exit 2
            ;;
        *)
            SCENARIOS+=("$1")
            shift
            ;;
    esac
done

if [[ -n "${JOBS}" && ! "${JOBS}" =~ ^[1-9][0-9]*$ ]]; then
    echo "Error: --jobs / PLUGINCHAMBER_JOBS must be a positive integer (got '${JOBS}')" >&2
    exit 2
fi

if [[ ${#SCENARIOS[@]} -eq 0 ]]; then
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
        "scenarios/j_comp_smoke.toml"
        "scenarios/j_mbcomp_smoke.toml"
        "scenarios/jishyn_comp_fx_unit.toml"
        "scenarios/jishyn_mbcomp_fx_unit.toml"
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

cd "${REPO_ROOT}"

for scen in "${SCENARIOS[@]}"; do
    if [[ ! -f "${scen}" ]]; then
        echo "Error: scenario file not found: ${scen}" >&2
        exit 1
    fi
done

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "${TMP_ROOT}"' EXIT

WT_DIR="${TMP_ROOT}/wavetables"
IR_DIR="${TMP_ROOT}/impulses"
mkdir -p "${WT_DIR}" "${IR_DIR}"

# Generate deterministic WAV fixtures once (read-only across all workers; no binaries in git).
python3 - "${WT_DIR}/test_fixture.wav" "${IR_DIR}/test_ir.wav" <<'PY'
import math, struct, sys, wave

n = 2048
samples = [int(((2.0 * i / n) - 1.0) * 30000.0) for i in range(n)]
with wave.open(sys.argv[1], "wb") as wf:
    wf.setnchannels(1)
    wf.setsampwidth(2)
    wf.setframerate(44100)
    wf.writeframes(struct.pack(f"<{n}h", *samples))

# Deterministic 0.35s stereo exponentially-decaying synthetic impulse response.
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

exec python3 - "${TMP_ROOT}" "${WT_DIR}" "${IR_DIR}" "${PLUGINCHAMBER_BIN}" "${BUNDLE_DIR}" "${SUMMARY}" "${JOBS}" "${SCENARIOS[@]}" <<'PY'
import json
import os
import queue
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import traceback
from pathlib import Path

tmp_root = Path(sys.argv[1])
wt_dir = Path(sys.argv[2])
ir_dir = Path(sys.argv[3])
pluginchamber_bin = sys.argv[4]
bundle_dir = sys.argv[5]
summary_mode = sys.argv[6] == "1"
jobs_arg = sys.argv[7]
scenarios = sys.argv[8:]

BARE_HOME_SCENARIOS = {
    "j_eq_smoke.toml",
    "shynkick_smoke.toml",
    "settings_view.toml",
    "henshyn_smoke.toml",
    "j_color_smoke.toml",
}


def estimate_ms(scen_path: Path) -> float:
    try:
        text = scen_path.read_text(encoding="utf-8")
    except OSError:
        return 0.0
    return sum(float(m) for m in re.findall(r"^\s*ms\s*=\s*([0-9]+(?:\.[0-9]+)?)", text, re.M))


def populate_presets(presets_dir: Path) -> None:
    presets_dir.mkdir(parents=True, exist_ok=True)
    (presets_dir / "Test Preset.json").write_text(
        json.dumps({"version": 2, "name": "Test Preset"}, indent=2) + "\n",
        encoding="utf-8",
    )
    (presets_dir / "Heavy Rack Preset.json").write_text(
        json.dumps(
            {
                "version": 2,
                "name": "Heavy Rack Preset",
                "enum_names": {
                    "wt_select_1": "Custom .WAV",
                    "fx_type_1": "OTT",
                    "fx_type_2": "Reverb",
                    "bus_b_fx_type_1": "Distortion",
                    "bus_c_fx_type_1": "Limiter",
                },
                "plain_params": {
                    "fx_stack_1": 2.0,
                    "fx_stack_2": 2.0,
                    "fx_p4_2": 0.35,
                },
                "wavetable_paths": [str(wt_dir / "test_fixture.wav"), "", "", ""],
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    (presets_dir / "Corrupt Preset.json").write_text("{ corrupt json fixture", encoding="utf-8")


def write_configs(cfg_dir: Path, presets_dir: Path, standalone_scale: int) -> None:
    cfg_dir.mkdir(parents=True, exist_ok=True)
    (cfg_dir / "config.json").write_text(
        json.dumps(
            {
                "presets_dir": str(presets_dir),
                "wavetables_dir": str(wt_dir),
                "impulses_dir": str(ir_dir),
                "theme": "Studio Amber",
                "ui_scale": 100,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    (cfg_dir / "standalone-fx.json").write_text(
        json.dumps(
            {
                "theme": "Studio Amber",
                "ui_scale": standalone_scale,
                "impulses_dir": str(ir_dir),
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )


def rewrite_scenario(src: Path, dst: Path, fmt: str) -> None:
    text = src.read_text(encoding="utf-8").replace("target/inspect/bundled", bundle_dir)
    if fmt == "vst3":
        text = text.replace(".clap", ".vst3")
        if src.name == "j_color_smoke.toml":
            # The same 32% threshold drag reads as normalized in CLAP and plain dB in VST3.
            text = re.sub(
                r'(^param_id = "1273040956"\n)expected = 0\.32$',
                r"\1expected = -48.96",
                text,
                flags=re.M,
            )
    dst.write_text(text, encoding="utf-8")


def assert_settings_view(home: Path) -> None:
    cfg = json.loads((home / ".config/jishyn/config.json").read_text(encoding="utf-8"))
    assert cfg["folders_initialized"] is True, "folders_initialized != True"
    assert cfg["show_osc_wt_tab"] is True, "show_osc_wt_tab != True"
    assert cfg["show_header_osc_scopes"] is True, "show_header_osc_scopes != True"
    assert cfg["filter_drive_db"] is False, "filter_drive_db != False"
    assert cfg["osc_warp_drive_db"] is True, "osc_warp_drive_db != True"
    for folder in ("Presets", "Wavetables", "Impulses"):
        path = home / "Documents/JISHYN" / folder
        assert path.is_dir() and cfg[folder.lower() + "_dir"] == str(path), folder


def run_job(job_id: int, fmt: str, scen: str, display: str, lp_threads: str | None):
    t0 = time.monotonic()
    scen_path = Path(scen)
    base = scen_path.name
    job_dir = tmp_root / "jobs" / f"{job_id:03d}_{fmt}_{scen_path.stem}"
    job_home = job_dir / "home"
    job_home.mkdir(parents=True, exist_ok=True)
    target_scen = job_dir / "scenario.toml"
    rewrite_scenario(scen_path, target_scen, fmt)

    if base not in BARE_HOME_SCENARIOS:
        job_presets = job_dir / "presets"
        populate_presets(job_presets)
        scale = 150 if base == "pr43_standalone_scale_sync.toml" else 100
        write_configs(job_home / ".config/jishyn", job_presets, scale)

    if base in ("henshyn_smoke.toml", "j_color_smoke.toml"):
        bank_name = "HENSHYN" if base == "henshyn_smoke.toml" else "J-COLOR"
        bank = job_home / "Documents/JISHYN/Presets" / bank_name
        bank.mkdir(parents=True, exist_ok=True)
        (bank / "invalid.json").write_text("{}\n", encoding="utf-8")

    if base == "mod_curve_presets.toml":
        library = job_home / "Documents/JISHYN"
        (library / "ModSeq").mkdir(parents=True, exist_ok=True)
        (library / "LFO").mkdir(parents=True, exist_ok=True)
        (library / "ModSeq/Sequence File.json").write_text(
            '{"kind":"modseq","name":"Sequence One","steps":[{"start_level":0.23}]}\n',
            encoding="utf-8",
        )
        (library / "LFO/Curve File.json").write_text(
            '{"kind":"lfo","name":"Curve One","curve":{"num_nodes":2,"nodes":[{"level_y":1},{"time_x":1}]}}\n',
            encoding="utf-8",
        )

    env = os.environ.copy()
    env["HOME"] = str(job_home)
    if display:
        env["DISPLAY"] = display
    if lp_threads is not None:
        env["LP_NUM_THREADS"] = lp_threads

    drop_proc = None
    if base == "shynkick_smoke.toml":
        samples = job_home / "Documents/JISHYN/Samples"
        (samples / "Drums").mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ir_dir / "test_ir.wav", samples / "Drums/kick.wav")
        shutil.copyfile(ir_dir / "test_ir.wav", samples / "preview.wav")
        drop_proc = subprocess.Popen(
            ["python3", "scenarios/drop_reference.py", str(ir_dir / "test_ir.wav")],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )

    proc = subprocess.run(
        [pluginchamber_bin, "run", str(target_scen)],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    output = proc.stdout or ""
    rc = proc.returncode

    if drop_proc is not None:
        if rc != 0 and drop_proc.poll() is None:
            drop_proc.terminate()
        try:
            drop_out, _ = drop_proc.communicate(timeout=10)
        except subprocess.TimeoutExpired:
            drop_proc.kill()
            drop_out, _ = drop_proc.communicate()
        if drop_out:
            output += "\n[drop_reference.py]\n" + drop_out
        if rc == 0 and drop_proc.returncode != 0:
            rc = drop_proc.returncode

    if rc == 0 and base == "settings_view.toml":
        try:
            assert_settings_view(job_home)
        except Exception as exc:
            rc = 1
            output += f"\n[settings_view assertion failed] {exc}\n"

    elapsed = time.monotonic() - t0
    return {
        "fmt": fmt,
        "scen": scen,
        "rc": rc,
        "elapsed": elapsed,
        "output": output,
    }


def start_xvfb(display_num: int) -> subprocess.Popen:
    geom = os.environ.get("PLUGINCHAMBER_SCREEN_GEOMETRY", "3840x2160x24")
    for stale in (f"/tmp/.X{display_num}-lock", f"/tmp/.X11-unix/X{display_num}"):
        try:
            os.unlink(stale)
        except FileNotFoundError:
            pass
    proc = subprocess.Popen(
        [
            "Xvfb",
            f":{display_num}",
            "-screen",
            "0",
            geom,
            "-ac",
            "+extension",
            "GLX",
            "+extension",
            "XTEST",
            "+render",
            "-noreset",
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    sock = Path(f"/tmp/.X11-unix/X{display_num}")
    for _ in range(50):
        if sock.exists():
            return proc
        if proc.poll() is not None:
            raise RuntimeError(f"Xvfb :{display_num} exited early with code {proc.returncode}")
        time.sleep(0.1)
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=2)
    for stale in (f"/tmp/.X{display_num}-lock", f"/tmp/.X11-unix/X{display_num}"):
        try:
            os.unlink(stale)
        except FileNotFoundError:
            pass
    raise RuntimeError(f"Timed out waiting for Xvfb socket {sock}")


missing = [s for s in scenarios if not Path(s).is_file()]
if missing:
    print(f"Error: scenario file(s) not found: {', '.join(missing)}", file=sys.stderr)
    shutil.rmtree(tmp_root, ignore_errors=True)
    sys.exit(1)

# Build job list and sort longest-first (LPT) so slow scenarios start immediately.
raw_jobs = [(fmt, scen) for fmt in ("clap", "vst3") for scen in scenarios]
if len(raw_jobs) > 1:
    weights = {s: estimate_ms(Path(s)) for s in scenarios}
    raw_jobs.sort(key=lambda item: (-weights.get(item[1], 0.0), item[1], item[0]))

cpu_count = os.cpu_count() or 1
has_xvfb = shutil.which("Xvfb") is not None
if jobs_arg:
    requested_jobs = max(1, int(jobs_arg))
else:
    requested_jobs = min(4, max(1, cpu_count // 3)) if has_xvfb else 1

workers = max(1, min(requested_jobs, len(raw_jobs)))
if workers > 1 and not has_xvfb:
    workers = 1

# Divide host cores evenly across workers so full-synth llvmpipe frames stay snappy without oversubscribing.
lp_threads = os.environ.get("LP_NUM_THREADS")
if lp_threads is None and workers > 1:
    lp_threads = os.environ.get("PLUGINCHAMBER_LP_THREADS", str(max(2, cpu_count // workers)))

xvfb_procs: list[tuple[int, subprocess.Popen]] = []
cleaned_up = False


def cleanup() -> None:
    global cleaned_up
    if cleaned_up:
        return
    cleaned_up = True
    for dnum, proc in xvfb_procs:
        if proc.poll() is None:
            proc.terminate()
    for dnum, proc in xvfb_procs:
        try:
            proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            proc.kill()
        for stale in (f"/tmp/.X{dnum}-lock", f"/tmp/.X11-unix/X{dnum}"):
            try:
                os.unlink(stale)
            except FileNotFoundError:
                pass
    shutil.rmtree(tmp_root, ignore_errors=True)


def handle_sig(signum, _frame):
    sys.exit(128 + signum)


signal.signal(signal.SIGTERM, handle_sig)
signal.signal(signal.SIGINT, handle_sig)

t_start = time.monotonic()
results = []
try:
    if workers == 1:
        displays = [os.environ.get("DISPLAY", "")]
    else:
        base_disp = int(os.environ.get("PLUGINCHAMBER_DISPLAY_BASE", "100"))
        displays = []
        for idx in range(workers):
            dnum = base_disp + idx
            xvfb_procs.append((dnum, start_xvfb(dnum)))
            displays.append(f":{dnum}")

    if not summary_mode:
        print(
            f"=== Running {len(raw_jobs)} JISHYN pluginchamber scenarios (CLAP + VST3, {workers} worker{'s' if workers != 1 else ''}) ===",
            flush=True,
        )

    job_q: queue.Queue = queue.Queue()
    for idx, (fmt, scen) in enumerate(raw_jobs):
        job_q.put((idx, fmt, scen))

    print_lock = threading.Lock()

    def worker_loop(display: str) -> None:
        while True:
            try:
                idx, fmt, scen = job_q.get_nowait()
            except queue.Empty:
                return
            try:
                res = run_job(idx, fmt, scen, display, lp_threads)
            except Exception:
                res = {
                    "fmt": fmt,
                    "scen": scen,
                    "rc": 1,
                    "elapsed": 0.0,
                    "output": traceback.format_exc(),
                }
            finally:
                job_q.task_done()
            with print_lock:
                results.append(res)
                if res["rc"] != 0:
                    print(
                        f"FAIL [{res['fmt']}] {res['scen']} ({res['elapsed']:.1f}s, exit {res['rc']})",
                        flush=True,
                    )
                    if res["output"].strip():
                        print(res["output"].rstrip(), flush=True)
                elif not summary_mode:
                    print(f"--> [{res['fmt']}] {res['scen']} ({res['elapsed']:.1f}s)", flush=True)
                    if res["output"].strip():
                        print(res["output"].rstrip(), flush=True)

    threads = [threading.Thread(target=worker_loop, args=(d,), daemon=True) for d in displays]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
finally:
    cleanup()

total_elapsed = time.monotonic() - t_start
if len(results) != len(raw_jobs):
    print(
        f"[scenarios] FAIL: incomplete run ({len(results)}/{len(raw_jobs)} jobs reported) in {total_elapsed:.1f}s",
        file=sys.stderr,
    )
    sys.exit(1)

failures = [r for r in results if r["rc"] != 0]
passed = len(results) - len(failures)

if failures:
    failed_list = ", ".join(f"[{r['fmt']}] {r['scen']}" for r in failures)
    print(
        f"[scenarios] FAIL: {passed}/{len(results)} passed, {len(failures)} failed in {total_elapsed:.1f}s ({workers} workers): {failed_list}",
        file=sys.stderr,
    )
    sys.exit(1)

if summary_mode:
    slowest = sorted(results, key=lambda r: -r["elapsed"])[:3]
    slow_str = ", ".join(f"{Path(r['scen']).stem}({r['fmt']}) {r['elapsed']:.1f}s" for r in slowest)
    print(
        f"[scenarios] PASS: {passed}/{len(results)} (CLAP+VST3) in {total_elapsed:.1f}s [{workers} worker{'s' if workers != 1 else ''}] (slowest: {slow_str})"
    )
else:
    print(f"All {passed} JISHYN CLAP and VST3 scenarios passed in {total_elapsed:.1f}s ({workers} workers)!")
PY
