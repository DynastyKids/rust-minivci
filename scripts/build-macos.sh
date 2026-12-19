#!/usr/bin/env bash
# Universal (arm64 + x86_64) macOS build. Run on a Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add $t >/dev/null
  cargo build --release --target $t -p mvci-j2534 -p mvci-server -p mvci-config
done
d=dist/MiniVCI-RS-macos-universal
mkdir -p $d
lipo -create -output $d/libmvci_j2534.dylib target/{aarch64,x86_64}-apple-darwin/release/libmvci_j2534.dylib
for b in mvci-server mvci-config; do
  lipo -create -output $d/$b target/{aarch64,x86_64}-apple-darwin/release/$b
done
cp README.md README.zh.md docs/*.md $d/
(cd dist && zip -qry MiniVCI-RS-macos-universal.zip MiniVCI-RS-macos-universal)
echo "built $d"
