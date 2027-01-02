#!/usr/bin/env bash
# CI gate: i18n coverage for all user-facing binaries.
#
# Equivalent of the GitHub Actions step described in locales/README.md.
# lumina-i18nc is explicitly exempt (build-time tool, analogous to msgfmt).
#
# Usage: scripts/check-i18n-coverage.sh [release|debug]

set -euo pipefail

profile="${1:-release}"
if [ "$profile" = "release" ]; then
    bin_dir="target/release"
else
    bin_dir="target/debug"
fi

cd "$(dirname "$0")/.."

echo "== lumina-i18nc check (all locales) =="
cargo run -q -p lumina-i18nc -- check

echo "== lumina-i18nc build (verify blob) =="
cargo run -q -p lumina-i18nc -- build --output "target/i18n_blob.bin"

echo "== .i18n section embedded in user-facing binaries =="
# Package name -> binary name:
#   lumina-cli       -> lumina
#   lumina-lsp       -> lumina-lsp
#   lumina-packager  -> luminapack
#   lumina-bootstrap -> luminabase
for bin in lumina lumina-lsp luminapack luminabase; do
    exe="$bin_dir/$bin.exe"
    if [ "$(uname -s)" != "MINGW"* ] && [ "$(uname -s)" != "CYGWIN"* ]; then
        exe="$bin_dir/$bin"
    fi
    if [ ! -f "$exe" ]; then
        echo "::error::$exe not found — build it first (cargo build -p lumina-cli -p lumina-lsp -p lumina-packager -p lumina-bootstrap)"
        exit 1
    fi
    if ! grep -qa "LI18N" "$exe"; then
        echo "::error::$bin missing .i18n section"
        exit 1
    fi
    echo "ok: $bin embeds the .i18n section"
done

echo "i18n coverage gate passed"
