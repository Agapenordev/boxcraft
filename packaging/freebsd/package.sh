#!/usr/bin/env bash
# Build and package BoxCraft for FreeBSD (<arch> is x86_64 or aarch64):
#
#   $DIST/boxcraft-<version>-freebsd-<arch>.tar.gz   a /usr/local-style tree:
#       boxcraft-<version>-freebsd-<arch>/{bin, lib/boxcraft, share/applications, share/icons,
#       share/metainfo, share/doc/boxcraft}
#
# Install by copying the tree's contents into /usr/local:
#   tar -xzf boxcraft-<version>-freebsd-<arch>.tar.gz --strip-components 1 -C /usr/local
#
# As on Linux, boxcraft, boxcraft-cli and boxcraft-server sit together in lib/boxcraft with the
# pinned osinfo-db snapshot beside them, where crates/io looks for it, and bin/ holds relative
# links to them. The shared release workflow turns the tarball into a pkg(8) package.
#
# BoxCraft has no FreeBSD hypervisor provider yet (docs/FEATURES.md HOST05), so the package carries
# no QEMU, no VirtIO drivers and no dependency on either: the host panel says what is missing and
# guests do not start. Installing QEMU from ports or packages (pkg install qemu) does not change that.
#
# Cross-compiling: set CARGO_BUILD_TARGET to aarch64-unknown-freebsd or x86_64-unknown-freebsd (the
# shared workflow builds aarch64 that way in an x86_64 guest); the archive is named after the target.
#
# A local or patched build: set BOXCRAFT_BUILD_LABEL as for packaging/linux/package.sh, and file
# names carry -<label>.
#
# Usage: packaging/freebsd/package.sh [--skip-build] [--dry-run]
#   --dry-run   stage the tree from stub binaries and list it, without building (works on any OS)
#
# Needs: bash, cargo and the build packages installed by craft-common-actions' freebsd.yml.
# FreeBSD's install(1) has no -D, so directories are created first.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
LINUX="$ROOT/packaging/linux"
APP_ID=ai.storyteller.boxcraft
PROGRAMS=(boxcraft boxcraft-cli boxcraft-server)

SKIP_BUILD=0
DRY_RUN=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --dry-run) DRY_RUN=1; SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,29p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

# FreeBSD's uname says amd64; release file names use x86_64 like the Linux and Windows ones.
MACHINE="$(uname -m)"
case "$MACHINE" in
  amd64 | x86_64) HOST_ARCH=x86_64 ;;
  arm64 | aarch64) HOST_ARCH=aarch64 ;;
  *) echo "unsupported architecture $MACHINE" >&2; exit 2 ;;
esac
ARCH="$HOST_ARCH"
if [[ -n "${CARGO_BUILD_TARGET:-}" ]]; then
  case "$CARGO_BUILD_TARGET" in
    aarch64-unknown-freebsd) ARCH=aarch64 ;;
    x86_64-unknown-freebsd) ARCH=x86_64 ;;
    *) echo "unsupported FreeBSD target $CARGO_BUILD_TARGET" >&2; exit 2 ;;
  esac
fi
LABEL_SUFFIX="${BOXCRAFT_BUILD_LABEL:+-$BOXCRAFT_BUILD_LABEL}"
BASENAME="boxcraft-$VERSION$LABEL_SUFFIX-freebsd-$ARCH"

echo "==> BoxCraft $VERSION$LABEL_SUFFIX for FreeBSD $ARCH"

if [[ "$SKIP_BUILD" = 0 ]]; then
  # The release VM has 12 GB; full parallelism on the biggest crates can run it out of memory.
  export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
  (cd "$ROOT" && cargo build --release --locked -p boxcraft -p boxcraft-cli -p boxcraft-server)
fi
WORK="$CARGO_TARGET_DIR/freebsd-package"
STAGE="$WORK/$BASENAME"
rm -rf "$WORK"
mkdir -p "$WORK"

# cargo puts a build for an explicit target under target/<triple>/release.
BIN="$CARGO_TARGET_DIR/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}release"
OUT_DIR="$DIST"
if [[ "$DRY_RUN" = 1 ]]; then
  # Stub binaries, and the tarball stays in the work dir so dist/ only ever holds real builds.
  BIN="$WORK/stub-bin"
  OUT_DIR="$WORK"
  mkdir -p "$BIN"
  for exe in "${PROGRAMS[@]}"; do
    printf '#!/bin/sh\necho "%s %s (dry-run stub)"\n' "$exe" "$VERSION" >"$BIN/$exe"
    chmod 755 "$BIN/$exe"
  done
fi

# ---- stage a /usr/local-style tree --------------------------------------------------------------
OSINFO="$ROOT/crates/io/assets/osinfo-db"
mkdir -p "$STAGE/bin" "$STAGE/lib/boxcraft/osinfo-db" "$STAGE/share/applications" \
  "$STAGE/share/metainfo" "$STAGE/share/icons" "$STAGE/share/doc/boxcraft"
for exe in "${PROGRAMS[@]}"; do
  install -m 755 "$BIN/$exe" "$STAGE/lib/boxcraft/$exe"
  if [[ "$DRY_RUN" = 0 ]]; then strip "$STAGE/lib/boxcraft/$exe" 2>/dev/null || true; fi
  ln -s "../lib/boxcraft/$exe" "$STAGE/bin/$exe"
done
install -m 644 "$OSINFO"/*.tar.xz "$STAGE/lib/boxcraft/osinfo-db/"
# The desktop entry, metainfo and icons are the freedesktop files the Linux packages use.
install -m 644 "$LINUX/$APP_ID.desktop" "$STAGE/share/applications/$APP_ID.desktop"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@DATE@/$BOXCRAFT_BUILD_DATE/g" \
  "$LINUX/$APP_ID.metainfo.xml.in" >"$STAGE/share/metainfo/$APP_ID.metainfo.xml"
cp -R "$ROOT/assets/app-icon/hicolor" "$STAGE/share/icons/"
copy_docs "$STAGE/share/doc/boxcraft"

for f in bin/boxcraft bin/boxcraft-cli bin/boxcraft-server lib/boxcraft/boxcraft lib/boxcraft/boxcraft-cli \
  lib/boxcraft/boxcraft-server "share/applications/$APP_ID.desktop" "share/metainfo/$APP_ID.metainfo.xml" \
  "share/icons/hicolor/256x256/apps/$APP_ID.png" share/doc/boxcraft/LICENSE-MIT share/doc/boxcraft/LICENSE-APACHE; do
  if [[ ! -e "$STAGE/$f" ]]; then echo "error: $f is missing from the package" >&2; exit 1; fi
done
if ! compgen -G "$STAGE/lib/boxcraft/osinfo-db/*.tar.xz" >/dev/null; then
  echo "error: the osinfo-db snapshot is missing from the package" >&2
  exit 1
fi

# ---- .tar.gz ------------------------------------------------------------------------------------
mkdir -p "$OUT_DIR"
tar -C "$WORK" -czf "$OUT_DIR/$BASENAME.tar.gz" "$BASENAME"
echo "wrote $OUT_DIR/$BASENAME.tar.gz"

# A target binary can only be smoke-tested on a matching FreeBSD host (or as a stub).
if [[ "$DRY_RUN" = 1 || ("$(uname -s)" == FreeBSD && "$ARCH" == "$HOST_ARCH") ]]; then
  "$STAGE/bin/boxcraft-cli" --version
else
  echo "skipping boxcraft-cli --version: FreeBSD $ARCH binaries do not run on this $(uname -s) $HOST_ARCH host"
fi
if [[ "$DRY_RUN" = 1 ]]; then
  echo "==> dry run: tarball contents"
  tar -tzvf "$OUT_DIR/$BASENAME.tar.gz"
fi
echo "==> done"
