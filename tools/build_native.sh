#!/bin/sh
# Builds Lumen Native (native/lumen/, docs/plans/native-rewrite.md), and packages it twice: the home screen, then the same program as
# Lumen Overlay (com.samrenfrew.lumen.native.overlay: the Guide, Quick Settings, the screensaver and the Dock; docs/plans/one-overlay.md).
# Prints the two .ipk paths in that order.
# With cargo on the PATH and glibc 2.36 or newer (the SDK's host tools need it), build.sh runs here. Otherwise it runs in the
# lumen-native image (native/lumen/Dockerfile), which has the Rust in native/lumen/rust-toolchain.toml.
# Env: WEBOS_SDK (the SDK folder), LUMEN_PRIVATE=0 (no private font), LUMEN_BUILD_DIR (where the .ipk goes), LUMEN_DEV=0 (no control channel),
# LUMEN_NATIVE_PLUGINS (build a plugin in: the folder of its crate, or 1 for the one native/lumen/plugins links to; src/plugins.rs).
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SDK=${WEBOS_SDK:-$HOME/toolchains/arm-webos-linux-gnueabi_sdk-buildroot}
[ -x "$SDK/bin/arm-webos-linux-gnueabi-gcc" ] || { echo "The webOS SDK is not at $SDK. Unpack openlgtv/buildroot-nc4's arm-webos-linux-gnueabi_sdk-buildroot there and run relocate-sdk.sh, or set WEBOS_SDK." >&2; exit 1; }
OUT=${LUMEN_BUILD_DIR:-$ROOT/native/lumen/build}
PLUGIN_MOUNT=
if [ -n "$LUMEN_NATIVE_PLUGINS" ]; then
  [ "$LUMEN_NATIVE_PLUGINS" = 1 ] && LUMEN_NATIVE_PLUGINS=$ROOT/native/lumen/plugins
  LUMEN_NATIVE_PLUGINS=$(cd "$LUMEN_NATIVE_PLUGINS" 2>/dev/null && pwd -P) || { echo "LUMEN_NATIVE_PLUGINS: no plugin crate there (link native/lumen/plugins to one, or give its folder)" >&2; exit 1; }
  [ -f "$LUMEN_NATIVE_PLUGINS/src/lib.rs" ] || { echo "LUMEN_NATIVE_PLUGINS: $LUMEN_NATIVE_PLUGINS has no src/lib.rs" >&2; exit 1; }
  export LUMEN_NATIVE_PLUGINS
  # the crate is outside the repository: the build container sees it at the same path
  PLUGIN_MOUNT="-v $LUMEN_NATIVE_PLUGINS:$LUMEN_NATIVE_PLUGINS:ro"
fi
HOST_GLIBC=$(ldd --version 2>&1 | head -1 | grep -oE '[0-9]+\.[0-9]+$' || echo 0)
if command -v cargo >/dev/null && [ "$(printf '%s\n2.36\n' "$HOST_GLIBC" | sort -V | head -1)" = 2.36 ]; then
  sh "$ROOT/native/lumen/build.sh" >&2
else
  IMAGE=$(sh "$ROOT/native/lumen/image.sh")
  mkdir -p "$ROOT/native/lumen/build/cargo"
  docker run --rm -v "$SDK:$SDK:ro" -v "$ROOT:/src" -w /src/native/lumen -e HOME="$HOME" -e WEBOS_SDK="$SDK" -e LUMEN_PRIVATE -e LUMEN_RUSTFLAGS -e LUMEN_DEV -e LUMEN_NATIVE_PLUGINS $PLUGIN_MOUNT \
    -e CARGO_HOME=/src/native/lumen/build/cargo -u "$(id -u):$(id -g)" "$IMAGE" sh build.sh >&2
fi
mkdir -p "$OUT"
for ID in native native.saver native.guide native.quick native.overlay; do rm -f "$OUT/com.samrenfrew.lumen.${ID}_"*.ipk; done
# packed by tools/pack_ipk.py, so a machine with no Node (the NAS) builds too
for P in pkg pkg-overlay; do python3 -I "$ROOT/tools/pack_ipk.py" "$ROOT/native/lumen/build/$P" "$OUT" >&2; done
for ID in native native.overlay; do ls "$OUT/com.samrenfrew.lumen.${ID}_"*.ipk; done
