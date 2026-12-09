#!/usr/bin/env bash
# Single entrypoint for Ubuntu 22.04 container-backed JISHYN builds, tests, bundling,
# and isolated parallel-safe pluginchamber CLI/MCP/scenario test runs (Linux Podman & macOS Docker/Podman).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GATE_HELPER="${REPO_ROOT}/.agents/hooks/pluginchamber_pr_gate.pl"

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

usage() {
    cat >&2 <<'EOF'
Usage: ./scripts/dev-container.sh <command> [args...]

Build & test JISHYN inside Ubuntu 22.04 container (jishyn-dev, Podman or Docker):
  build-image               Build the Ubuntu 22.04 JISHYN build image (docker/Containerfile)
  check                     Run workspace clippy (zero warnings) and cargo test --workspace
  dsp-smoke                 Run release rt_no_alloc and smoke_ci DSP suites
  bundle [pkg|--all]         Bundle release VST3/CLAP (default: jishyn; --all for all plugins)
  bundle-inspect [pkg|--all] Bundle dev VST3/CLAP with --features ui-inspector into target/inspect/bundled/
  exec <cmd...>              Run an arbitrary command inside jishyn-dev
  shell                      Open an interactive bash shell inside jishyn-dev

Run isolated, parallel-safe pluginchamber tests (pluginchamber-dev + Xvfb):
  chamber-scenarios         Run full CLAP + VST3 suite (scenarios/run_all.sh) & stamp verification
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

run_jishyn_cmd() {
    local image
    image="$(resolve_image "${JISHYN_IMAGE_EXPLICIT}" "localhost/jishyn-dev:latest" "jishyn-dev:latest")"
    local env_flags=()
    if [[ -n "${JISHYN_CARGO_TARGET_DIR:-}" ]]; then
        env_flags=(-e "CARGO_TARGET_DIR=${JISHYN_CARGO_TARGET_DIR}")
    fi
    "${ENGINE}" run --rm \
        ${env_flags[@]+"${env_flags[@]}"} \
        -v "${REPO_ROOT}:/workspace" \
        -v "${JISHYN_TARGET_VOL}:/workspace/target" \
        -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry" \
        -v "${CARGO_GIT_VOL}:/usr/local/cargo/git" \
        "${image}" "$@"
}

run_jishyn() {
    local image
    image="$(resolve_image "${JISHYN_IMAGE_EXPLICIT}" "localhost/jishyn-dev:latest" "jishyn-dev:latest")"
    local env_flags=()
    if [[ -n "${JISHYN_CARGO_TARGET_DIR:-}" ]]; then
        env_flags=(-e "CARGO_TARGET_DIR=${JISHYN_CARGO_TARGET_DIR}")
    fi
    exec "${ENGINE}" run --rm \
        ${env_flags[@]+"${env_flags[@]}"} \
        -v "${REPO_ROOT}:/workspace" \
        -v "${JISHYN_TARGET_VOL}:/workspace/target" \
        -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry" \
        -v "${CARGO_GIT_VOL}:/usr/local/cargo/git" \
        "${image}" "$@"
}

ensure_pluginchamber_dir() {
    if [[ ! -d "${PLUGINCHAMBER_DIR}" ]]; then
        echo "Error: PLUGINCHAMBER_DIR not found: ${PLUGINCHAMBER_DIR}" >&2
        exit 1
    fi
}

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
        "${image}" bash -c '
            bin="${PLUGINCHAMBER_BIN:-}"
            if [[ -z "${bin}" ]]; then
                if [[ -x ./target/release/pluginchamber ]]; then
                    bin=./target/release/pluginchamber
                elif [[ -x ./target/debug/pluginchamber ]]; then
                    bin=./target/debug/pluginchamber
                else
                    echo "Error: pluginchamber binary not found in /workspace/target/{release,debug}/pluginchamber" >&2
                    exit 127
                fi
            fi
            exec "${bin}" "$@"
        ' -- "$@"
}

run_chamber_scenarios() {
    ensure_pluginchamber_dir
    if command -v perl >/dev/null 2>&1 && [[ -f "${GATE_HELPER}" ]]; then
        perl "${GATE_HELPER}" --check-build-stamp "${REPO_ROOT}" || true
    fi
    local image
    image="$(resolve_image "${PLUGINCHAMBER_IMAGE_EXPLICIT}" "localhost/pluginchamber-dev:latest" "pluginchamber-dev:latest" "pluginchamber-dev")"
    "${ENGINE}" run --rm \
        -e "PLUGINCHAMBER_BIN=${PLUGINCHAMBER_BIN}" \
        -e "BUNDLE_DIR=${BUNDLE_DIR:-/jishyn-target/inspect/bundled}" \
        -v "${PLUGINCHAMBER_DIR}:/workspace:ro" \
        -v "${PLUGINCHAMBER_TARGET_VOL}:/workspace/target:ro" \
        -v "${REPO_ROOT}:/jishyn" \
        -v "${JISHYN_TARGET_VOL}:/jishyn-target:ro" \
        "${image}" bash -c '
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
            export PLUGINCHAMBER_BIN="${bin}"
            exec /jishyn/scenarios/run_all.sh "$@"
        ' -- "$@"

    if command -v perl >/dev/null 2>&1 && [[ -f "${GATE_HELPER}" ]]; then
        perl "${GATE_HELPER}" --write-stamp "${REPO_ROOT}" "chamber-scenarios"
    fi
}

cmd="${1:-}"
shift || true

case "${cmd}" in
    build-image)
        image="${JISHYN_IMAGE_EXPLICIT:-localhost/jishyn-dev:latest}"
        exec "${ENGINE}" build -t "${image}" -f "${REPO_ROOT}/docker/Containerfile" "${REPO_ROOT}"
        ;;
    check)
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
        ;;
    dsp-smoke)
        run_jishyn bash -lc '
            set -euo pipefail
            cargo test --release -p jishyn-dsp --test rt_no_alloc
            cargo test --release -p jishyn-dsp --test smoke_ci
        '
        ;;
    bundle)
        target="${1:-jishyn}"
        shift || true
        if [[ "${target}" == "--all" || "${target}" == "all" ]]; then
            run_jishyn cargo xtask bundle-all --release "$@"
        else
            run_jishyn cargo xtask bundle "${target}" --release "$@"
        fi
        ;;
    bundle-inspect)
        target="${1:-jishyn}"
        shift || true
        JISHYN_CARGO_TARGET_DIR="/workspace/target/inspect"
        if [[ "${target}" == "--all" || "${target}" == "all" ]]; then
            run_jishyn_cmd cargo xtask bundle-all --release --features ui-inspector "$@"
        else
            run_jishyn_cmd cargo xtask bundle "${target}" --release --features ui-inspector "$@"
        fi
        if command -v perl >/dev/null 2>&1 && [[ -f "${GATE_HELPER}" ]]; then
            perl "${GATE_HELPER}" --write-build-stamp "${REPO_ROOT}" "${target}"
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
        run_chamber_scenarios "$@"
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
