#!/usr/bin/env bash
# Build every artifact that can be produced from a Linux host and stage
# them under dist/<platform>/.  macOS and Windows-MSVC/ARM64 builds are done
# natively by the Jenkinsfile stages (scripts/build-windows.ps1 /
# scripts/build-macos.sh on those machines).
#
# Prerequisites (Ubuntu/Debian):
#   sudo apt install mingw-w64 gcc-aarch64-linux-gnu gcc-arm-linux-gnueabihf gcc-i686-linux-gnu
#   rustup target add i686-pc-windows-gnu x86_64-pc-windows-gnu \
#       x86_64-unknown-linux-gnu i686-unknown-linux-gnu aarch64-unknown-linux-gnu armv7-unknown-linux-gnueabihf
set -euo pipefail
cd "$(dirname "$0")/.."
TARGETS=${TARGETS:-"i686-pc-windows-gnu x86_64-pc-windows-gnu x86_64-unknown-linux-gnu i686-unknown-linux-gnu aarch64-unknown-linux-gnu armv7-unknown-linux-gnueabihf"}
rm -rf dist && mkdir -p dist

for t in $TARGETS; do
  echo "==> $t"
  cargo build --release --target "$t" -p mvci-j2534 -p mvci-server -p mvci-config
  out=target/$t/release
  case $t in
    i686-pc-windows-gnu)   d=dist/windows-x86;  arch=x86 ;;
    x86_64-pc-windows-gnu) d=dist/windows-x64;  arch=x64 ;;
    *-linux-*)             d=dist/linux-${t%%-*} ;;
  esac
  mkdir -p "$d"
  if [[ $t == *windows* ]]; then
    cp "$out/mvci_j2534.dll" "$d/mvci_j2534_${arch}.dll"
    cp "$out/mvci-server.exe" "$out/mvci-config.exe" "$d/"
    cp packaging/windows/*.ps1 packaging/windows/*.cmd "$d/" 2>/dev/null || true
  else
    cp "$out/libmvci_j2534.so" "$out/mvci-server" "$out/mvci-config" "$d/"
    cp packaging/linux/* "$d/"
  fi
done

# Techstream (and most J2534 apps) are 32-bit: the x64 Windows package also
# carries the 32-bit DLL so one folder serves both.
if [[ -d dist/windows-x64 && -d dist/windows-x86 ]]; then
  cp dist/windows-x86/mvci_j2534_x86.dll dist/windows-x64/
fi
for d in dist/*/; do cp README.md README.zh.md docs/*.md "$d"; done
(cd dist && for d in */; do zip -qr "MiniVCI-RS-${d%/}.zip" "$d"; done)
ls -la dist
