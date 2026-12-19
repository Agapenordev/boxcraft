#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out="${CARGO_TARGET_DIR:-target}/${1:-debug}"
mkdir -p "$out"
native=crates/host/native
MACOSX_DEPLOYMENT_TARGET=13.0 xcrun swiftc -swift-version 5 -O -framework Virtualization -framework AppKit "$native/main.swift" -o "$out/boxcraft-vz"
codesign --force --sign - --entitlements "$native/apple.entitlements" "$out/boxcraft-vz"
codesign --verify "$out/boxcraft-vz"
