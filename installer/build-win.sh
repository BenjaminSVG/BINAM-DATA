#!/bin/sh
# NOTE: Docker/mingw (target gnu) alternative, run by hand. The default native MSVC path,
# also used by .github/workflows/release.yml, is installer/build-win.ps1.
# Runs INSIDE the binam-winbuild container (see Dockerfile.win / installer/build-win.ps1).
# Repo mounted at /w, cargo target volume at /tgt, output in /w/dist.
set -e
case "$#" in
  0) set -- --features distribucion; SUFIJO= ;;
  1)
    if [ "$1" != "--prueba-local-sin-claves" ] || [ -n "${CI:-}${SIGN_CMD:-}" ]; then
      echo "Solo se admite --prueba-local-sin-claves en pruebas locales sin firma." >&2
      exit 1
    fi
    set --
    SUFIJO=-prueba-local
    ;;
  *) echo "Uso: build-win.sh [--prueba-local-sin-claves]" >&2; exit 1 ;;
esac
cd /w
export CARGO_TARGET_DIR=/tgt/win
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/binam-desktop/Cargo.toml | head -1)
export BINAM_BUILD="$(date -u +%Y%m%d)-gnu"

# Installer graphics (Open Orbit identity): regenerate when python3+Pillow are available;
# otherwise reuse the assets already generated in installer/assets/.
if command -v python3 >/dev/null 2>&1 && python3 -c 'import PIL' >/dev/null 2>&1; then
  python3 installer/generate-installer-art.py --version "$VERSION"
else
  for f in header.bmp welcome.bmp unwelcome.bmp binam.ico uninstall.ico; do
    test -f "installer/assets/$f" || { echo "falta installer/assets/$f y no hay python3+Pillow" >&2; exit 1; }
  done
fi
ART=/w/installer/assets

cargo build --profile dist -p binam-desktop --target x86_64-pc-windows-gnu "$@"
cargo build --profile dist -p binam --bin binam-data-mcp --target x86_64-pc-windows-gnu
cp "$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/dist/binam-data-mcp.exe" /tmp/binam-data-mcp.exe
mkdir -p dist
cp "$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/dist/BinamData.exe" /tmp/BinamData.exe
cp "$(find $CARGO_TARGET_DIR/x86_64-pc-windows-gnu/dist/build -path "*out/x64/WebView2Loader.dll" | head -1)" /tmp/WebView2Loader.dll
# binam-data-convert lives in its own workspace (ext/dashcraft)
(cd ext/dashcraft && CARGO_TARGET_DIR=/tgt/win/dashcraft cargo build --release -p binam-convert --target x86_64-pc-windows-gnu)
cp /tgt/win/dashcraft/x86_64-pc-windows-gnu/release/binam-data-convert.exe /tmp/binam-data-convert.exe
# installer license page: MIT + trademark notice
cat LICENSE > /tmp/license.txt; printf '\n\n----\n\n' >> /tmp/license.txt; cat TRADEMARKS.md >> /tmp/license.txt
# third-party notices shipped with the program
cat THIRD_PARTY_NOTICES.md > /tmp/notices.txt; printf '\n\n----\nDashCraft (binam-data-convert) - NOTICE\n\n' >> /tmp/notices.txt; cat ext/dashcraft/NOTICE >> /tmp/notices.txt; printf '\n----\nDashCraft - MIT License\n\n' >> /tmp/notices.txt; cat ext/dashcraft/LICENSE-MIT >> /tmp/notices.txt
DEFINES="-DVERSION=$VERSION -DEXE=/tmp/BinamData.exe -DDLL=/tmp/WebView2Loader.dll -DCONVERT=/tmp/binam-data-convert.exe -DMCP=/tmp/binam-data-mcp.exe -DNOTICES=/tmp/notices.txt -DLICENSE=/tmp/license.txt -DICON=$ART/binam.ico -DUNICON=$ART/uninstall.ico -DART_HEADER=$ART/header.bmp -DART_WELCOME=$ART/welcome.bmp -DART_UNWELCOME=$ART/unwelcome.bmp"
if [ -f "$ART/banner.bmp" ]; then DEFINES="$DEFINES -DART_BANNER=$ART/banner.bmp"; fi
makensis -V2 $DEFINES "-DOUT=/w/dist/BinamData-Setup$SUFIJO.exe" installer/binam.nsi
makensis -V2 $DEFINES "-DOUT=/w/dist/BinamData-portable$SUFIJO.exe" installer/portable.nsi
cd dist && sha256sum "BinamData-portable$SUFIJO.exe" "BinamData-Setup$SUFIJO.exe" > "SHA256SUMS$SUFIJO.txt" && cat "SHA256SUMS$SUFIJO.txt"
