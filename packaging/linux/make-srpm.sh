#!/usr/bin/env bash
# Gera o .src.rpm do KeyPause para o COPR, em target/srpm.
# Baixa o tarball da tag v<versão> do GitHub; se target/srpm/keypause-<versão>.tar.gz já
# existir, usa esse (para testar antes de publicar a tag).
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
out=$PWD/target/srpm
mkdir -p "$out"

if ! cargo vendor-filterer --version >/dev/null 2>&1; then
    echo "Falta o cargo-vendor-filterer: sudo dnf install cargo-vendor-filterer (ou cargo install cargo-vendor-filterer)" >&2
    exit 1
fi
# Só as dependências do Linux (sem o crate windows), na pasta vendor/ que o %cargo_prep espera.
rm -rf "$out/vendor"
cargo vendor-filterer --platform=x86_64-unknown-linux-gnu "$out/vendor" >/dev/null
tar -C "$out" -cJf "$out/keypause-$version-vendor.tar.xz" vendor
rm -rf "$out/vendor"

tarball=$out/keypause-$version.tar.gz
if [ ! -f "$tarball" ]; then
    curl -fL -o "$tarball" "https://github.com/coisadedev-apps/keypause/archive/v$version/keypause-$version.tar.gz"
fi

rpmbuild -bs packaging/linux/keypause.spec --define "_sourcedir $out" --define "_srcrpmdir $out" | sed -n 's/^Wrote: //p'
