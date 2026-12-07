#!/usr/bin/env bash
# Single entrypoint for Ubuntu 22.04 Podman-backed JISHYN builds, tests, bundling,
# and isolated parallel-safe pluginchamber CLI/MCP test runs.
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

JISHYN_IMAGE="${JISHYN_IMAGE:-localhost/jishyn-dev:latest}"
JISHYN_TARGET_VOL="${JISHYN_TARGET_VOL:-jishyn-linux-target-2204}"
CARGO_REGISTRY_VOL="${CARGO_REGISTRY_VOL:-pluginchamber-cargo-registry}"
CARGO_GIT_VOL="${CARGO_GIT_VOL:-jishyn-cargo-git}"

PLUGINCHAMBER_DIR="${PLUGINCHAMBER_DIR:-${HOME}/Projects/pluginchamber}"
PLUGINCHAMBER_IMAGE="${PLUGINCHAMBER_IMAGE:-localhost/pluginchamber-dev:latest}"
PLUGINCHAMBER_TARGET_VOL="${PLUGINCHAMBER_TARGET_VOL:-pluginchamber-cargo-target-2204}"
PLUGINCHAMBER_BIN="${PLUGINCHAMBER_BIN:-}"

usage() {
    cat >&2 <<'EOF'
Usage: ./scripts/dev-container.sh <command> [args...]

Build & test JISHYN inside Ubuntu 22.04 Podman container (jishyn-dev):
  build-image               Build the Ubuntu 22.04 JISHYN build image (docker/Containerfile)
  check                     Run workspace clippy (zero warnings) and cargo test --workspace
  dsp-smoke                 Run release rt_no_alloc and smoke_ci DSP suites
  bundle [pkg|--all]         Bundle release VST3/CLAP (default: jishyn; --all for all plugins)
  bundle-inspect [pkg|--all] Bundle dev VST3/CLAP with --features ui-inspector into target/inspect/bundled/
  exec <cmd...>              Run an arbitrary command inside jishyn-dev
  shell                      Open an interactive bash shell inside jishyn-dev

Run isolated, parallel-safe pluginchamber tests (pluginchamber-dev + Xvfb):
  chamber-run <args...>     Run `pluginchamber run <args...>` in an isolated Podman container
  chamber-inspect <args...> Run `pluginchamber inspect <args...>` in an isolated Podman container
  chamber-mcp [args...]     Run `pluginchamber mcp [args...]` over stdio (clean stdout)

Inside pluginchamber containers:
  /workspace          -> pluginchamber repo (read-only)
  /workspace/target   -> pluginchamber-cargo-target-2204 volume (read-only)
  /jishyn             -> JISHYN repo (read-write for scenario outputs/screenshots)
  /jishyn-target      -> jishyn-linux-target-2204 volume (read-only; release bundles in /jishyn-target/bundled/, ui-inspector bundles in /jishyn-target/inspect/bundled/)
EOF
    exit 2
}

run_jishyn() {
    local env_flags=()
    if [[ -n "${JISHYN_CARGO_TARGET_DIR:-}" ]]; then
        env_flags=(-e "CARGO_TARGET_DIR=${JISHYN_CARGO_TARGET_DIR}")
    fi
    exec "${ENGINE}" run --rm \
        "${env_flags[@]}" \
        -v "${REPO_ROOT}:/workspace" \
        -v "${JISHYN_TARGET_VOL}:/workspace/target" \
        -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry" \
        -v "${CARGO_GIT_VOL}:/usr/local/cargo/git" \
        "${JISHYN_IMAGE}" "$@"
}

ensure_pluginchamber_dir() {
    if [[ ! -d "${PLUGINCHAMBER_DIR}" ]]; then
        echo "Error: PLUGINCHAMBER_DIR not found: ${PLUGINCHAMBER_DIR}" >&2
        exit 1
    fi
}

run_chamber() {
    local interactive_flag=()
    if [[ "${1}" == "--interactive" ]]; then
        interactive_flag=(-i)
        shift
    fi
    ensure_pluginchamber_dir
    exec "${ENGINE}" run --rm "${interactive_flag[@]}" \
        -e "PLUGINCHAMBER_BIN=${PLUGINCHAMBER_BIN}" \
        -v "${PLUGINCHAMBER_DIR}:/workspace:ro" \
        -v "${PLUGINCHAMBER_TARGET_VOL}:/workspace/target:ro" \
        -v "${REPO_ROOT}:/jishyn" \
        -v "${JISHYN_TARGET_VOL}:/jishyn-target:ro" \
        "${PLUGINCHAMBER_IMAGE}" bash -c '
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

cmd="${1:-}"
shift || true

case "${cmd}" in
    build-image)
        exec "${ENGINE}" build -t "${JISHYN_IMAGE}" -f "${REPO_ROOT}/docker/Containerfile" "${REPO_ROOT}"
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
            run_jishyn cargo xtask bundle-all --release --features ui-inspector "$@"
        else
            run_jishyn cargo xtask bundle "${target}" --release --features ui-inspector "$@"
        fi
        ;;
    exec)
        if [[ $# -eq 0 ]]; then
            usage
        fi
        run_jishyn "$@"
        ;;
    shell)
        exec "${ENGINE}" run --rm -it \
            -v "${REPO_ROOT}:/workspace" \
            -v "${JISHYN_TARGET_VOL}:/workspace/target" \
            -v "${CARGO_REGISTRY_VOL}:/usr/local/cargo/registry" \
            -v "${CARGO_GIT_VOL}:/usr/local/cargo/git" \
            "${JISHYN_IMAGE}" bash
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
