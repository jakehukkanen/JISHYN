{
  description = "JISHYN — Polyphonic wavetable synthesizer & standalone FX ecosystem";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";

    clap-wrapper = {
      url = "github:free-audio/clap-wrapper/c3a2531a5e66572b4246fc64271e2103d0de37bb";
      flake = false;
    };
    clap-sdk = {
      url = "github:free-audio/clap/1.2.10";
      flake = false;
    };
    audiounit-sdk = {
      url = "github:apple/AudioUnitSDK/AudioUnitSDK-1.1.0";
      flake = false;
    };
  };

  outputs = { self, nixpkgs, flake-utils, clap-wrapper, clap-sdk, audiounit-sdk }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };
        isDarwin = pkgs.stdenv.hostPlatform.isDarwin;

        buildAuv2Script = pkgs.writeShellApplication {
          name = "jishyn-build-auv2";
          runtimeInputs = with pkgs; [
            cmake
            ninja
            gnused
          ];
          text = ''
            set -euo pipefail

            if [ "$(uname -s)" != "Darwin" ]; then
              echo "error: jishyn-build-auv2 must be run on macOS (Darwin)." >&2
              exit 1
            fi

            UNIVERSAL=0
            RUN_AUVAL=0
            for arg in "$@"; do
              case "$arg" in
                --universal) UNIVERSAL=1 ;;
                --auval) RUN_AUVAL=1 ;;
                -h|--help)
                  echo "Usage: jishyn-build-auv2 [--universal] [--auval]"
                  exit 0
                  ;;
                *)
                  echo "Unknown argument: $arg" >&2
                  exit 1
                  ;;
              esac
            done

            ROOT_DIR="$(pwd)"
            if [ ! -f "$ROOT_DIR/Cargo.toml" ] || [ ! -f "$ROOT_DIR/nix/auv2/CMakeLists.txt" ]; then
              echo "error: run jishyn-build-auv2 from the JISHYN repository root." >&2
              exit 1
            fi

            FULL_VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n1)"
            BUNDLE_VERSION="''${FULL_VERSION%%-*}"
            BUNDLE_VERSION="''${BUNDLE_VERSION%%+*}"
            if ! [[ "$BUNDLE_VERSION" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]]; then
              echo "error: cannot derive a numeric bundle version from '$FULL_VERSION'" >&2
              exit 1
            fi

            if [ "$UNIVERSAL" -eq 1 ]; then
              cargo xtask bundle-all-universal --release
              OSX_ARCHES="arm64;x86_64"
            else
              cargo xtask bundle-all --release
              OSX_ARCHES="$(uname -m)"
            fi

            BUILD_DIR="$ROOT_DIR/target/auv2-build"
            OUT_DIR="$ROOT_DIR/target/bundled-auv2"
            rm -rf "$BUILD_DIR" "$OUT_DIR"
            mkdir -p "$OUT_DIR"

            cmake -S "$ROOT_DIR/nix/auv2" -B "$BUILD_DIR" -G Ninja \
              -DCMAKE_BUILD_TYPE=Release \
              -DCMAKE_OSX_ARCHITECTURES="$OSX_ARCHES" \
              -DCLAP_WRAPPER_DIR="${clap-wrapper}" \
              -DCLAP_SDK_ROOT="${clap-sdk}" \
              -DAUDIOUNIT_SDK_ROOT="${audiounit-sdk}" \
              -DJISHYN_CLAP_DIR="$ROOT_DIR/target/bundled" \
              -DJISHYN_BUNDLE_VERSION="$BUNDLE_VERSION"

            cmake --build "$BUILD_DIR" --parallel "$(sysctl -n hw.ncpu)"

            find "$BUILD_DIR" -maxdepth 4 -name "*.component" -type d | while read -r comp; do
              name="$(basename "$comp")"
              rm -rf "$OUT_DIR/$name"
              cp -R "$comp" "$OUT_DIR/$name"
              plutil -lint "$OUT_DIR/$name/Contents/Info.plist"
              codesign --force --deep --sign - "$OUT_DIR/$name"
            done

            echo "AUv2 components written to $OUT_DIR:"
            ls -1 "$OUT_DIR"

            if [ "$RUN_AUVAL" -eq 1 ]; then
              mkdir -p "$HOME/Library/Audio/Plug-Ins/Components"
              for comp in "$OUT_DIR"/*.component; do
                name="$(basename "$comp")"
                rm -rf "$HOME/Library/Audio/Plug-Ins/Components/$name"
                cp -R "$comp" "$HOME/Library/Audio/Plug-Ins/Components/$name"
              done
              killall -9 AudioComponentRegistrar 2>/dev/null || true
              sleep 3
              auval -a >/dev/null || true
              sleep 2
              auval -v aumu jshn JSHN
              for sub in jchr jclp jdly jdsp jdst jflt jflg jlmt jmbd jott jphs jrvb jtbr jutl; do
                auval -v aufx "$sub" JSHN
              done
            fi
          '';
        };
      in
      {
        packages = pkgs.lib.optionalAttrs isDarwin {
          build-auv2 = buildAuv2Script;
        };

        apps = pkgs.lib.optionalAttrs isDarwin {
          build-auv2 = flake-utils.lib.mkApp {
            drv = buildAuv2Script;
          };
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            rustc
            cargo
            rustfmt
            clippy
            pkg-config
            python3
            cmake
            ninja
          ] ++ pkgs.lib.optionals isDarwin [
            buildAuv2Script
          ];

          buildInputs = with pkgs; pkgs.lib.optionals stdenv.hostPlatform.isLinux [
            alsa-lib
            libjack2
            gtk3
            glib
            dbus
            wayland
            libxkbcommon
            libGL
            libglvnd
            mesa
            fontconfig
            freetype
            expat
            libx11
            libxcursor
            libxext
            libxi
            libxinerama
            libxrandr
            libxrender
            libxtst
            libxcb
            libxcb-wm
          ];
        };
      });
}
