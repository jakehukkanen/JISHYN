#!/usr/bin/env bash
# Single entrypoint for Ubuntu 22.04 container-backed JISHYN builds, tests, bundling,
# and isolated parallel-safe pluginchamber CLI/MCP/scenario test runs (Linux Podman & macOS Docker/Podman).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ -n "${CONTAINER_ENGINE:-}" ]]; then
    ENGINE="${CONTAINER_ENGINE}"
elif command -v podman >/dev/null 2>&1; then
    ENGINE="podman"
elif command -v docker >/dev/null 2>&1; then
    ENGINE="docker"
else
    echo "Error: neither podman nor docker found in PATH" >&2
    exit 1
fi

JISHYN_IMAGE_EXPLICIT="${JISHYN_IMAGE:-}"
JISHYN_TARGET_VOL="${JISHYN_TARGET_VOL:-jishyn-linux-target-2204}"
CARGO_REGISTRY_VOL="${CARGO_REGISTRY_VOL:-pluginchamber-cargo-registry}"
CARGO_GIT_VOL="${CARGO_GIT_VOL:-jishyn-cargo-git}"

PLUGINCHAMBER_DIR="${PLUGINCHAMBER_DIR:-${HOME}/Projects/pluginchamber}"
PLUGINCHAMBER_IMAGE_EXPLICIT="${PLUGINCHAMBER_IMAGE:-}"
PLUGINCHAMBER_TARGET_VOL="${PLUGINCHAMBER_TARGET_VOL:-pluginchamber-cargo-target-2204}"
PLUGINCHAMBER_BIN="${PLUGINCHAMBER_BIN:-}"

SUMMARY=0
SUMMARY_EXPLICIT=0

usage() {
    cat >&2 <<'EOF'
Usage: ./scripts/dev-container.sh [--summary] <command> [args...]

Build & test JISHYN inside Ubuntu 22.04 container (jishyn-dev, Podman or Docker):
  build-image               Build the Ubuntu 22.04 JISHYN build image (docker/Containerfile)
  check [--summary]         Run workspace clippy (zero warnings) and cargo test --workspace
  dsp-smoke                 Run release rt_no_alloc and smoke_ci DSP suites
  bundle [--summary] [pkg...|--all] [-- extra-args...]
                            Bundle release VST3/CLAP (default: jishyn; --all for all plugins)
  bundle-inspect [--summary] [pkg...|--all] [-- extra-args...]
                            Bundle dev VST3/CLAP with --features ui-inspector into target/inspect/bundled/
  verify-fast [--summary|--verbose] [--fmt f1.rs ...] [--pkgs p1 ...] [--scenarios s1.toml ...] [--jobs N]
                            Run rustfmt + check + targeted bundle-inspect + targeted chamber-scenarios in one call
  exec <cmd...>             Run an arbitrary command inside jishyn-dev
  shell                     Open an interactive bash shell inside jishyn-dev

Run isolated, parallel-safe pluginchamber tests (pluginchamber-dev + Xvfb):
  chamber-scenarios [--summary] [--jobs N] [s...]
                            Run CLAP + VST3 suite (scenarios/run_all.sh, or specific scenarios)
  chamber-run <args...>     Run `pluginchamber run <args...>` in an isolated container
  chamber-inspect <args...> Run `pluginchamber inspect <args...>` in an isolated container
  chamber-mcp [args...]     Run `pluginchamber mcp [args...]` over stdio (clean stdout)

Inside pluginchamber containers:
  /workspace          -> pluginchamber repo (read-only)
  /workspace/target   -> pluginchamber-cargo-target-2204 volume (read-only)
  /jishyn             -> JISHYN repo (read-write for scenario outputs/screenshots)
  /jishyn-target      -> jishyn-linux-target-2204 volume (read-only; release bundles in /jishyn-target/bundled/, ui-inspector bundles in /jishyn-target/inspect/bundled/)
EOF
    exit 2
}

# Resolve local image tag across Podman (localhost/<name>:latest) and Docker (<name>:latest).
resolve_image() {
    local explicit="$1"
    shift
    if [[ -n "${explicit}" ]]; then
        printf '%s\n' "${explicit}"
        return 0
    fi
    local candidate
    for candidate in "$@"; do
        if "${ENGINE}" image inspect "${candidate}" >/dev/null 2>&1; then
            printf '%s\n' "${candidate}"
            return 0
        fi
    done
    printf '%s\n' "$1"
}

run_jishyn_impl() {
    local use_exec="$1"
    shift
    local image
    image="$(resolve_image "${JISHYN_IMAGE_EXPLICIT}" "localhost/jishyn-dev:latest" "jishyn-dev:latest")"
    local env_flags=()
    if [[ -n "${JISHYN_CARGO_TARGET_DIR:-}" ]]; then
        env_flags=(-e "CARGO_TARGET_DIR=${JISHYN_CARGO_TARGET_DIR}")
    fi
    local args=(
        "${ENGINE}" run --rm
        ${env_flags[@]+"${env_flags[@]}"}
        -v "${REPO_ROOT}:/workspace"
        -v "${JISHYN_TARGET_VOL}:/workspace/target"
        -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry"
        -v "${CARGO_GIT_VOL}:/usr/local/cargo/git"
        "${image}" "$@"
    )
    if [[ "${use_exec}" == "1" ]]; then
        exec "${args[@]}"
    else
        "${args[@]}"
    fi
}

run_jishyn_cmd() {
    run_jishyn_impl 0 "$@"
}

run_jishyn() {
    run_jishyn_impl 1 "$@"
}

ensure_pluginchamber_dir() {
    if [[ ! -d "${PLUGINCHAMBER_DIR}" ]]; then
        echo "Error: PLUGINCHAMBER_DIR not found: ${PLUGINCHAMBER_DIR}" >&2
        exit 1
    fi
}

CHAMBER_RESOLVE_BIN='
bin="${PLUGINCHAMBER_BIN:-}"
if [[ -z "${bin}" ]]; then
    if [[ -x /workspace/target/release/pluginchamber ]]; then
        bin=/workspace/target/release/pluginchamber
    elif [[ -x /workspace/target/debug/pluginchamber ]]; then
        bin=/workspace/target/debug/pluginchamber
    else
        echo "Error: pluginchamber binary not found in /workspace/target/{release,debug}/pluginchamber" >&2
        exit 127
    fi
fi
'

run_chamber() {
    local interactive_flag=()
    if [[ "${1:-}" == "--interactive" ]]; then
        interactive_flag=(-i)
        shift
    fi
    ensure_pluginchamber_dir
    local image
    image="$(resolve_image "${PLUGINCHAMBER_IMAGE_EXPLICIT}" "localhost/pluginchamber-dev:latest" "pluginchamber-dev:latest" "pluginchamber-dev")"
    exec "${ENGINE}" run --rm ${interactive_flag[@]+"${interactive_flag[@]}"} \
        -e "PLUGINCHAMBER_BIN=${PLUGINCHAMBER_BIN}" \
        -v "${PLUGINCHAMBER_DIR}:/workspace:ro" \
        -v "${PLUGINCHAMBER_TARGET_VOL}:/workspace/target:ro" \
        -v "${REPO_ROOT}:/jishyn" \
        -v "${JISHYN_TARGET_VOL}:/jishyn-target:ro" \
        "${image}" bash -c "${CHAMBER_RESOLVE_BIN}"'exec "${bin}" "$@"' -- "$@"
}

run_chamber_scenarios_cmd() {
    ensure_pluginchamber_dir
    local image
    image="$(resolve_image "${PLUGINCHAMBER_IMAGE_EXPLICIT}" "localhost/pluginchamber-dev:latest" "pluginchamber-dev:latest" "pluginchamber-dev")"
    local extra_env=()
    if [[ "${SUMMARY}" == "1" ]]; then
        extra_env+=(-e "PLUGINCHAMBER_SUMMARY=1")
    fi
    if [[ -n "${PLUGINCHAMBER_JOBS:-}" ]]; then
        extra_env+=(-e "PLUGINCHAMBER_JOBS=${PLUGINCHAMBER_JOBS}")
    fi
    if [[ -n "${PLUGINCHAMBER_LP_THREADS:-}" ]]; then
        extra_env+=(-e "PLUGINCHAMBER_LP_THREADS=${PLUGINCHAMBER_LP_THREADS}")
    fi
    "${ENGINE}" run --rm \
        -e "PLUGINCHAMBER_BIN=${PLUGINCHAMBER_BIN}" \
        -e "BUNDLE_DIR=${BUNDLE_DIR:-/jishyn-target/inspect/bundled}" \
        ${extra_env[@]+"${extra_env[@]}"} \
        -v "${PLUGINCHAMBER_DIR}:/workspace:ro" \
        -v "${PLUGINCHAMBER_TARGET_VOL}:/workspace/target:ro" \
        -v "${REPO_ROOT}:/jishyn" \
        -v "${JISHYN_TARGET_VOL}:/jishyn-target:ro" \
        "${image}" bash -c "${CHAMBER_RESOLVE_BIN}"'export PLUGINCHAMBER_BIN="${bin}"; exec /jishyn/scenarios/run_all.sh "$@"' -- "$@"
}

# Python helper run INSIDE jishyn-dev to summarize cargo clippy/test/bundle logs cleanly.
CONTAINER_SUMMARY_PY='
import re, subprocess, sys, time

mode = sys.argv[1]
cmd = sys.argv[2:]
t0 = time.monotonic()
proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
elapsed = time.monotonic() - t0
out = proc.stdout or ""
lines = out.splitlines()

def extract_project_warnings(text_lines):
    kept = []
    i = 0
    while i < len(text_lines):
        ln = text_lines[i]
        if ln.startswith("warning:"):
            # Skip noisy third-party future-incompat notices and nih_export_* macro semicolon notices.
            if "future version of Rust" in ln or "trailing semicolon in macro used in expression position" in ln:
                i += 1
                continue
            block = [ln]
            j = i + 1
            while j < len(text_lines) and (
                text_lines[j].startswith(" ")
                or re.match(r"^(?:\d+\s*\||\.\.\.)", text_lines[j])
            ):
                block.append(text_lines[j])
                j += 1
            joined = "\n".join(block)
            if "--> crates/" in joined or "--> xtask/" in joined:
                kept.append(joined)
            i = j
        else:
            i += 1
    return kept

if proc.returncode != 0:
    print(f"[{mode}] FAIL (exit {proc.returncode}, {elapsed:.1f}s)", file=sys.stderr)
    # Surface concise errors/failures first, then tail for full context.
    important = [
        ln for ln in lines
        if re.search(r"(^error(\[|:)|FAILED|panicked at|assertion|Diff in )", ln)
    ]
    if important:
        print("\n".join(important[:80]), file=sys.stderr)
        print("--- tail ---", file=sys.stderr)
    print("\n".join(lines[-80:]), file=sys.stderr)
    sys.exit(proc.returncode)

if mode == "clippy":
    print(f"[clippy] PASS (0 warnings, {elapsed:.1f}s)")
elif mode == "test":
    passed = ignored = suites = 0
    for ln in lines:
        m = re.search(r"test result: ok\. (\d+) passed; \d+ failed; (\d+) ignored;", ln)
        if m:
            passed += int(m.group(1))
            ignored += int(m.group(2))
            suites += 1
    print(f"[test] PASS ({passed} passed, {ignored} ignored across {suites} suites, {elapsed:.1f}s)")
elif mode in ("bundle", "bundle-inspect"):
    created = [ln.strip() for ln in lines if ln.strip().startswith("Created ")]
    proj_warns = extract_project_warnings(lines)
    print(f"[{mode}] PASS ({len(created)} artifacts, {len(proj_warns)} project warnings, {elapsed:.1f}s)")
    for w in proj_warns:
        print(w, file=sys.stderr)
    if len(created) <= 8:
        for c in created:
            print(f"  {c}")
else:
    print(f"[{mode}] PASS ({elapsed:.1f}s)")
'

build_bundle_xtask_args() {
    local mode="$1" # "bundle" or "bundle-inspect"
    shift
    local all_flag=0
    local pkgs=()
    local extra=()
    local passthrough=0
    while [[ $# -gt 0 ]]; do
        if [[ "${passthrough}" == "1" ]]; then
            extra+=("$1")
            shift
            continue
        fi
        case "$1" in
            --summary)
                SUMMARY=1
                shift
                ;;
            --verbose)
                SUMMARY=0
                shift
                ;;
            --all|all)
                all_flag=1
                shift
                ;;
            --)
                passthrough=1
                shift
                ;;
            -*)
                passthrough=1
                extra+=("$1")
                shift
                ;;
            *)
                pkgs+=("$1")
                shift
                ;;
        esac
    done

    XTASK_ARGS=(cargo xtask)
    if [[ "${all_flag}" == "1" ]]; then
        XTASK_ARGS+=(bundle-all --release)
    else
        if [[ ${#pkgs[@]} -eq 0 ]]; then
            pkgs=(jishyn)
        fi
        XTASK_ARGS+=(bundle)
        if [[ ${#pkgs[@]} -eq 1 ]]; then
            XTASK_ARGS+=("${pkgs[0]}")
        else
            local p
            for p in "${pkgs[@]}"; do
                XTASK_ARGS+=(-p "${p}")
            done
        fi
        XTASK_ARGS+=(--release)
    fi
    if [[ "${mode}" == "bundle-inspect" ]]; then
        XTASK_ARGS+=(--features ui-inspector)
    fi
    if [[ ${#extra[@]} -gt 0 ]]; then
        XTASK_ARGS+=("${extra[@]}")
    fi
}

# Parse global leading flags (e.g. ./scripts/dev-container.sh --summary check)
while [[ $# -gt 0 ]]; do
    case "$1" in
        --summary)
            SUMMARY=1
            SUMMARY_EXPLICIT=1
            shift
            ;;
        --verbose)
            SUMMARY=0
            SUMMARY_EXPLICIT=1
            shift
            ;;
        *)
            break
            ;;
    esac
done

cmd="${1:-}"
shift || true

case "${cmd}" in
    build-image)
        image="${JISHYN_IMAGE_EXPLICIT:-localhost/jishyn-dev:latest}"
        exec "${ENGINE}" build -t "${image}" -f "${REPO_ROOT}/docker/Containerfile" "${REPO_ROOT}"
        ;;
    check)
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --summary) SUMMARY=1; shift ;;
                --verbose) SUMMARY=0; shift ;;
                *) echo "Unknown check flag: $1" >&2; usage ;;
            esac
        done
        if [[ "${SUMMARY}" == "1" ]]; then
            run_jishyn bash -c '
                set -euo pipefail
                python3 -c "$1" clippy \
                    cargo clippy --workspace --all-targets -- \
                    -D warnings \
                    -A semicolon_in_expressions_from_macros \
                    -A semicolon_in_expressions_from_non_local_macros \
                    -A clippy::collapsible_if \
                    -A clippy::collapsible_match \
                    -A clippy::clone_on_copy \
                    -A clippy::field_reassign_with_default \
                    -A clippy::too_many_arguments \
                    -A clippy::type_complexity
                python3 -c "$1" test cargo test --workspace
            ' -- "${CONTAINER_SUMMARY_PY}"
        else
            run_jishyn bash -lc '
                set -euo pipefail
                cargo clippy --workspace --all-targets -- \
                    -D warnings \
                    -A semicolon_in_expressions_from_macros \
                    -A semicolon_in_expressions_from_non_local_macros \
                    -A clippy::collapsible_if \
                    -A clippy::collapsible_match \
                    -A clippy::clone_on_copy \
                    -A clippy::field_reassign_with_default \
                    -A clippy::too_many_arguments \
                    -A clippy::type_complexity
                cargo test --workspace
            '
        fi
        ;;
    dsp-smoke)
        run_jishyn bash -lc '
            set -euo pipefail
            cargo test --release -p jishyn-dsp --test rt_no_alloc
            cargo test --release -p jishyn-dsp --test smoke_ci
        '
        ;;
    bundle)
        build_bundle_xtask_args bundle "$@"
        if [[ "${SUMMARY}" == "1" ]]; then
            run_jishyn python3 -c "${CONTAINER_SUMMARY_PY}" bundle "${XTASK_ARGS[@]}"
        else
            run_jishyn "${XTASK_ARGS[@]}"
        fi
        ;;
    bundle-inspect)
        build_bundle_xtask_args bundle-inspect "$@"
        JISHYN_CARGO_TARGET_DIR="/workspace/target/inspect"
        if [[ "${SUMMARY}" == "1" ]]; then
            run_jishyn python3 -c "${CONTAINER_SUMMARY_PY}" bundle-inspect "${XTASK_ARGS[@]}"
        else
            run_jishyn "${XTASK_ARGS[@]}"
        fi
        ;;
    verify-fast)
        # Combined single-command verification for agents (zero redirects, matches default.rules).
        # Defaults to --summary unless --summary/--verbose was explicitly passed.
        if [[ "${SUMMARY_EXPLICIT}" == "0" ]]; then
            SUMMARY=1
        fi
        fmt_files=()
        vf_pkgs=()
        vf_scenarios=()
        vf_jobs=""
        vf_mode=""
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --summary) SUMMARY=1; vf_mode=""; shift ;;
                --verbose) SUMMARY=0; vf_mode=""; shift ;;
                --fmt) vf_mode="fmt"; shift ;;
                --pkgs|--pkg) vf_mode="pkgs"; shift ;;
                --scenarios|--scenario) vf_mode="scenarios"; shift ;;
                --all)
                    if [[ "${vf_mode}" == "pkgs" ]]; then
                        vf_pkgs+=(--all)
                        shift
                    else
                        echo "Unknown verify-fast flag: $1" >&2
                        usage
                    fi
                    ;;
                --jobs|-j)
                    [[ $# -ge 2 ]] || usage
                    vf_jobs="$2"
                    vf_mode=""
                    shift 2
                    ;;
                --jobs=*)
                    vf_jobs="${1#*=}"
                    vf_mode=""
                    shift
                    ;;
                -*)
                    echo "Unknown verify-fast flag: $1" >&2
                    usage
                    ;;
                *)
                    # Accept comma-separated or space-separated lists after --fmt / --pkgs / --scenarios.
                    IFS=',' read -r -a parts <<< "$1"
                    case "${vf_mode}" in
                        fmt) fmt_files+=("${parts[@]}") ;;
                        pkgs) vf_pkgs+=("${parts[@]}") ;;
                        scenarios) vf_scenarios+=("${parts[@]}") ;;
                        *) echo "Unexpected positional arg in verify-fast: $1" >&2; usage ;;
                    esac
                    shift
                    ;;
            esac
        done

        if [[ -n "${vf_jobs}" && ! "${vf_jobs}" =~ ^[1-9][0-9]*$ ]]; then
            echo "Error: --jobs must be a positive integer (got '${vf_jobs}')" >&2
            exit 2
        fi

        # Run rustfmt + check + optional bundle-inspect in ONE jishyn-dev container boot.
        pkg_bundle_args=()
        if [[ ${#vf_pkgs[@]} -gt 0 ]]; then
            build_bundle_xtask_args bundle-inspect "${vf_pkgs[@]}"
            pkg_bundle_args=("${XTASK_ARGS[@]}")
        fi

        # Pass arrays safely via positional length-prefixed argument slices: <summary_py> <summary_flag> <n_fmt> <fmt...> <n_bundle> <bundle...>
        run_jishyn_cmd bash -c '
            set -euo pipefail
            summary_py="$1"; shift
            summary="$1"; shift
            n_fmt="$1"; shift
            fmt_args=()
            for ((i=0; i<n_fmt; i++)); do fmt_args+=("$1"); shift; done
            n_bundle="$1"; shift
            bundle_args=()
            for ((i=0; i<n_bundle; i++)); do bundle_args+=("$1"); shift; done

            if [[ ${#fmt_args[@]} -gt 0 ]]; then
                if [[ "${summary}" == "1" ]]; then
                    python3 -c "${summary_py}" rustfmt rustfmt --edition 2024 --check --config skip_children=true "${fmt_args[@]}"
                else
                    rustfmt --edition 2024 --check --config skip_children=true "${fmt_args[@]}"
                fi
            fi

            if [[ "${summary}" == "1" ]]; then
                python3 -c "${summary_py}" clippy \
                    cargo clippy --workspace --all-targets -- \
                    -D warnings \
                    -A semicolon_in_expressions_from_macros \
                    -A semicolon_in_expressions_from_non_local_macros \
                    -A clippy::collapsible_if \
                    -A clippy::collapsible_match \
                    -A clippy::clone_on_copy \
                    -A clippy::field_reassign_with_default \
                    -A clippy::too_many_arguments \
                    -A clippy::type_complexity
                python3 -c "${summary_py}" test cargo test --workspace
            else
                cargo clippy --workspace --all-targets -- \
                    -D warnings \
                    -A semicolon_in_expressions_from_macros \
                    -A semicolon_in_expressions_from_non_local_macros \
                    -A clippy::collapsible_if \
                    -A clippy::collapsible_match \
                    -A clippy::clone_on_copy \
                    -A clippy::field_reassign_with_default \
                    -A clippy::too_many_arguments \
                    -A clippy::type_complexity
                cargo test --workspace
            fi

            if [[ ${#bundle_args[@]} -gt 0 ]]; then
                export CARGO_TARGET_DIR="/workspace/target/inspect"
                if [[ "${summary}" == "1" ]]; then
                    python3 -c "${summary_py}" bundle-inspect "${bundle_args[@]}"
                else
                    "${bundle_args[@]}"
                fi
            fi
        ' -- "${CONTAINER_SUMMARY_PY}" "${SUMMARY}" \
            "${#fmt_files[@]}" ${fmt_files[@]+"${fmt_files[@]}"} \
            "${#pkg_bundle_args[@]}" ${pkg_bundle_args[@]+"${pkg_bundle_args[@]}"}

        if [[ ${#vf_scenarios[@]} -gt 0 ]]; then
            if [[ -n "${vf_jobs}" ]]; then
                PLUGINCHAMBER_JOBS="${vf_jobs}" run_chamber_scenarios_cmd "${vf_scenarios[@]}"
            else
                run_chamber_scenarios_cmd "${vf_scenarios[@]}"
            fi
        fi
        ;;
    exec)
        if [[ $# -eq 0 ]]; then
            usage
        fi
        run_jishyn "$@"
        ;;
    shell)
        image="$(resolve_image "${JISHYN_IMAGE_EXPLICIT}" "localhost/jishyn-dev:latest" "jishyn-dev:latest")"
        exec "${ENGINE}" run --rm -it \
            -v "${REPO_ROOT}:/workspace" \
            -v "${JISHYN_TARGET_VOL}:/workspace/target" \
            -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry" \
            -v "${CARGO_GIT_VOL}:/usr/local/cargo/git" \
            "${image}" bash
        ;;
    chamber-scenarios)
        scen_args=()
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --summary) SUMMARY=1; shift ;;
                --verbose) SUMMARY=0; shift ;;
                *) scen_args+=("$1"); shift ;;
            esac
        done
        run_chamber_scenarios_cmd ${scen_args[@]+"${scen_args[@]}"}
        ;;
    chamber-run)
        if [[ $# -eq 0 ]]; then
            usage
        fi
        run_chamber run "$@"
        ;;
    chamber-inspect)
        if [[ $# -eq 0 ]]; then
            usage
        fi
        run_chamber inspect "$@"
        ;;
    chamber-mcp)
        run_chamber --interactive mcp "$@"
        ;;
    *)
        usage
        ;;
esac
