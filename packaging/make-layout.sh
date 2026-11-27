#!/usr/bin/env bash
# Monta a pasta do pacote MSIX (target/msix-layout/) e um .zip dela na pasta
# servida para a VM (target/x86_64-pc-windows-gnu/debug/keypause-layout.zip).
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --target x86_64-pc-windows-gnu

layout=target/msix-layout
zip_out="$PWD/target/x86_64-pc-windows-gnu/debug/keypause-layout.zip"

rm -rf "$layout" "$zip_out"
mkdir -p "$layout" "$(dirname "$zip_out")"
cp target/x86_64-pc-windows-gnu/release/keypause.exe packaging/AppxManifest.xml "$layout/"
cp -r packaging/Assets "$layout/"

(cd "$layout" && zip -qr "$zip_out" .)
echo "Layout: $layout"
echo "Zip:    $zip_out"
