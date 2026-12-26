#!/bin/sh
# Regenerates the Rust-dependency part of THIRD_PARTY_NOTICES.md (run inside binam-winbuild, repo at /w).
# Hand-written sections (every "## " heading and what follows: Icons, DashCraft, ...) are PRESERVED.
# New dependency for file formats: ruzstd (MIT, pure Rust, no dependencies) decodes zstd pages in Parquet.Document; it is picked up by `cargo license` below.
# Local database connectors add no dependency (rusqlite + libsqlite3-sys were already there, ODBC is loaded from Windows at run time): see the "SQLite and ODBC" section, preserved like the others.
# TLS/Brotli (rustls, ring, rustls-webpki, brotli-decompressor, ...) are picked up by `cargo license`; their hand-written section is preserved. Needs cargo-license (cargo install cargo-license --locked).
# Override the repo dir with NOTICES_DIR (used by installer/test_notices.sh).
cd "${NOTICES_DIR:-/w}" || exit 1
OUT=THIRD_PARTY_NOTICES.md
TMP=$(mktemp)
KEEP=$(mktemp)
if [ -f "$OUT" ]; then
  awk '/^## /{p=1} p' "$OUT" > "$KEEP"
fi
{
echo "# Third-party notices / Avisos de terceros"
echo
echo "Binam Data (MIT) embeds only its own JavaScript/CSS (no third-party JS). Rust dependencies of the Windows build (name, version, license, source):"
echo
cargo license --filter-platform x86_64-pc-windows-gnu --avoid-build-deps --avoid-dev-deps -t 2>/dev/null | grep -v '^name' | awk -F'\t' '{printf "- %s %s: %s (%s)\n",$1,$2,$5,$4}'
echo "- WebView2Loader.dll (Microsoft Edge WebView2 SDK loader): BSD-3-Clause, (c) Microsoft Corporation, redistributed unmodified"
if [ -s "$KEEP" ]; then
  echo
  cat "$KEEP"
fi
} > "$TMP"
cat "$TMP" > "$OUT"
rm -f "$TMP" "$KEEP"
