#!/bin/sh
# cargo test inside Docker (the host has no MSVC). Usage: oracle/test.sh [extra cargo args]
export MSYS_NO_PATHCONV=1
cd "$(dirname "$0")/.." && docker run --rm -v "$PWD":/w -w /w -v cargo-reg:/usr/local/cargo/registry -e CARGO_TARGET_DIR=/w/out/tgt rust:1 cargo test --release ${PKGS:--p pq_m -p binam} "$@"
