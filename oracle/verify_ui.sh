#!/usr/bin/env bash
# NOTA: Docker es OPCIONAL. En Windows sin Docker usa el script nativo:
#   powershell -NoProfile -Command "& ([scriptblock]::Create((Get-Content oracle/verify_native.ps1 -Raw))) -Only js_dups"  (desde la raiz del repo, sin tocar la politica de ejecucion)
# (une C:/w al repo, fija RUST_MIN_STACK, corre cargo test y las suites de UI). Este script sigue sirviendo con Docker.
# Builds binam (release) in Docker, serves it on :8795 and runs every UI suite from the host.
# Usage: oracle/verify_ui.sh   (needs Docker running and node with playwright reachable via PW_FROM)
set -u
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
: "${PW_FROM:?Define PW_FROM con la ruta del package.json con Playwright}"
export PW_FROM
export NODE_OPTIONS="--max-old-space-size=2048"
docker rm -f binam-verify >/dev/null 2>&1
docker run --rm -v "$PWD":/w -w /w -v cargo-reg:/usr/local/cargo/registry -e CARGO_TARGET_DIR=/w/out/tgt \
  rust:1 cargo test --release -p binam 2>&1 | grep -E "^(test result|error)|FAILED|panicked"
docker run -d --name binam-verify -p 8795:8787 -v "$PWD":/w -w /w -v cargo-reg:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/w/out/tgt rust:1 sh -c 'cargo run --release -p binam -- --host 0.0.0.0 --port 8787' >/dev/null
for i in $(seq 1 60); do curl -sf http://127.0.0.1:8795/ >/dev/null && break; sleep 3; done
echo "== js_dups"; node crates/binam/tests/js_dups.mjs
echo "== fmt_corpus"; node crates/binam/tests/fmt_corpus.mjs | tail -3
for t in ui_smoke ui_pq ui_m5 ui_interact ui_interact2 ui_interact3 ui_chrome ui_visuals2; do
  echo "== $t"; node crates/binam/tests/$t.mjs http://127.0.0.1:8795 out/shots 2>&1 | grep -E "^(PASS|FAIL)|passed|failed|FAIL|Error|Timeout|waiting for|at file" | grep -vE "^PASS" | tail -15
done
docker rm -f binam-verify >/dev/null 2>&1
