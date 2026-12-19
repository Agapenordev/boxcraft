#!/usr/bin/env bash
# Run on Linux x86-64 with KVM. The driver only runs inside this new display.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# -gt 1 || (${1:-} != "" && $1 != --download) ]]; then
    echo "usage: $0 [--download]" >&2
    exit 2
fi
python3 -c 'import Xlib.ext.xtest, PIL.ImageGrab'
cargo build --locked -p boxcraft -p boxcraft-cli
bin=$(realpath "${CARGO_TARGET_DIR:-target}/debug")
"$bin/boxcraft-cli" check
mkdir -p target/screenshot-media
if [[ ${1:-} == --download ]]; then
    for image in debian freedos; do
        "$bin/boxcraft-cli" download "$image" target/screenshot-media
    done
fi
unset WAYLAND_DISPLAY
if [[ -d /usr/share/X11/locale ]]; then export XLOCALEDIR=/usr/share/X11/locale; fi
export GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 WGPU_BACKEND=gl
xvfb-run -a -s '-screen 0 1000x700x24 -nolisten tcp' python3 -B scripts/capture_screenshots.py "$bin"
