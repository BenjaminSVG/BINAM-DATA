#!/bin/sh
# Test: notices.sh must keep the hand-written "## " sections (Icons, DashCraft) and be idempotent.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
D=$(mktemp -d); B=$(mktemp -d)
cp "$HERE/../THIRD_PARTY_NOTICES.md" "$D/"
# stub cargo: emits one fake dependency line in `cargo license -t` format
cat > "$B/cargo" <<'S'
#!/bin/sh
printf 'name\tversion\tauthors\trepository\tlicense\n'
printf 'fakecrate\t9.9.9\tx\thttps://example.test/fake\tMIT\n'
S
chmod +x "$B/cargo"
export NOTICES_DIR="$D"
PATH="$B:$PATH" sh "$HERE/notices.sh"
cp "$D/THIRD_PARTY_NOTICES.md" "$D/first.md"
PATH="$B:$PATH" sh "$HERE/notices.sh"
fail() { echo "FAIL: $1"; exit 1; }
grep -q '^## DashCraft crates' "$D/THIRD_PARTY_NOTICES.md" || fail "DashCraft section lost"
grep -q '^## Icons' "$D/THIRD_PARTY_NOTICES.md" || fail "Icons/Fluent section lost"
grep -q 'fakecrate 9.9.9: MIT' "$D/THIRD_PARTY_NOTICES.md" || fail "deps not regenerated"
cmp -s "$D/first.md" "$D/THIRD_PARTY_NOTICES.md" || fail "not idempotent"
# the committed notices must list the dependencies added for file formats (zstd pages of Parquet files, MIT, no native code)
grep -q '^- ruzstd .*: MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "ruzstd missing from THIRD_PARTY_NOTICES.md"
# the local database connectors: SQLite bindings stay listed and the hand-written SQLite/ODBC section survives regeneration
grep -q '^- rusqlite .*: MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "rusqlite missing from THIRD_PARTY_NOTICES.md"
grep -q '^- libsqlite3-sys .*: MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "libsqlite3-sys missing from THIRD_PARTY_NOTICES.md"
grep -q '^## SQLite and ODBC' "$D/THIRD_PARTY_NOTICES.md" || fail "SQLite/ODBC section lost"
# the TLS/Brotli dependencies are listed and their hand-written section survives regeneration
for c in rustls rustls-native-certs rustls-webpki ring brotli-decompressor alloc-no-stdlib alloc-stdlib httparse url getrandom; do
  grep -q "^- $c [0-9][^:]*: " "$HERE/../THIRD_PARTY_NOTICES.md" || fail "$c missing from THIRD_PARTY_NOTICES.md"
done
grep -q '^- ring .*: Apache-2.0 AND ISC' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "ring license wrong"
grep -q '^- rcgen ' "$HERE/../THIRD_PARTY_NOTICES.md" && fail "rcgen (tests only) must not be listed"
grep -q '^## TLS, Brotli and system certificates' "$D/THIRD_PARTY_NOTICES.md" || fail "TLS/Brotli section lost"
# SSPI of SQL Server (windows-sys / windows-link), zeroize and the own crate binam_ai (MIT) must be listed
for c in windows-sys windows-link zeroize; do
  grep -q "^- $c [0-9][^:]*: " "$HERE/../THIRD_PARTY_NOTICES.md" || fail "$c missing from THIRD_PARTY_NOTICES.md"
done
grep -q '^- windows-sys 0\.61\.2: Apache-2.0 OR MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "windows-sys 0.61.2 missing or license wrong"
grep -q '^- windows-link 0\.2\.1: Apache-2.0 OR MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "windows-link 0.2.1 missing or license wrong"
grep -q '^- binam_ai 0\.1\.0: MIT' "$HERE/../THIRD_PARTY_NOTICES.md" || fail "binam_ai missing from THIRD_PARTY_NOTICES.md"
echo "OK notices preserve"
rm -rf "$D" "$B"
