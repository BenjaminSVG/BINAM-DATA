# Banco de ida y vuelta semantico (notes/61). Uso (desde la raiz del repo, sin -File):
#   $env:BINAM_RT_DIR = 'D:\obi-build\xp9\samples;D:\obi-build\rea2\corpus;D:\obi-build\pbixray\src\data'
#   $env:BINAM_CONVERT = 'D:\obi-build\snap_ext\release\binam-data-convert.exe'
#   & ([scriptblock]::Create((Get-Content oracle/roundtrip/run.ps1 -Raw)))        # medir y aplicar el ratchet
#   $env:OBI_RT_UPDATE = '1'  # tras BAJAR diferencias: baja el ratchet (nunca sube)
# Salida: $env:OBI_RT_OUT\informe.json + informe.md (por omision D:\obi-build\rea2). Sin BINAM_RT_DIR el test se salta.
$env:RUST_MIN_STACK = '268435456'
if (-not $env:OBI_RT_MAX_MB) { $env:OBI_RT_MAX_MB = '50' }
cargo test --release -p binam --test roundtrip_semantic -- --nocapture
