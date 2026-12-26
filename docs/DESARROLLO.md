# Binam Data: guía de desarrollo

Estado: 2026-11-27. Complementa a `docs/HANDOFF.md` (contexto y pendientes), `CONTRIBUTING.md` y `docs/DESKTOP.md`. Las rutas son relativas a `pbi-rs/`. No se ha ejecutado nada de esto al escribir el documento; los comandos están tomados de los scripts del repositorio.

## 1. Estructura del workspace

`Cargo.toml` raíz: `members = ["crates/*"]`.

| Crate | Qué es |
|---|---|
| `crates/dax_parser` | analizador DAX |
| `crates/dax_eval` | motor DAX (`scalar.rs`, `tables.rs`, `time.rs`, `window.rs`, `fin.rs`, `stats.rs`, `mathx.rs`, `format.rs`, `info.rs`/`info_cols.rs`, `extra.rs`, `m10.rs`, `more.rs`, `api.rs`) |
| `crates/pq_m` | motor Binam Queries M: parser, evaluador perezoso, bibliotecas `lib_*.rs` (listas, tablas, texto, fechas, tipos, conectores `lib_conn.rs`, ODBC, Parquet, xls, HTML, XML, difuso, cobertura `lib_cov.rs`), culturas y codificaciones |
| `crates/pbi_formats` | lectura/escritura de contenedores `.pbix`/`.pbit`, PBIR, TOM |
| `crates/binam` | servidor `tiny_http` + interfaz web (`web/*.js`, `style.css`, `pq.css`) + API + pruebas (`tests/*.rs`, `tests/*.mjs`) |
| `crates/binam-desktop` | ventana nativa (tao + wry/WebView2 + rfd), solo Windows |
| `oracle/` | scripts para medir contra Power BI Desktop y generar corpus |
| `installer/` | NSIS (`binam.nsi`, `portable.nsi`), `build-win.ps1`, `build-win.sh`, `notices.sh` |
| `notes/` | notas de medición y decisiones (01 a 32 en esta fecha; no existen 33 ni 34) |
| `corpus/`, `private/` | respuestas del motor real y capturas de Desktop. **No se versionan ni se publican** (no son redistribuibles) |

### `ext/dashcraft`: workspace separado, y por qué

Contiene copias sin modificar de cuatro crates MIT/Apache de DashCraft (`pbi-model`, `pbi-tmdl`, `pbi-tmsl`, `pbi-pbir`, commit `e66bf87`) más `binam-data-convert`, código propio de Binam Data. Es un workspace aparte porque esos crates exigen `serde_json` con `preserve_order` y `arbitrary_precision` (ida y vuelta exacta byte a byte); Cargo unifica características dentro de un workspace y activarlas en el de Binam Data cambiaría el comportamiento JSON de `dax_eval`, `pq_m` y `binam`. `binam-data-convert` se ejecuta como proceso aparte (sin shell, 60 s, 64 MiB de salida): `binam` lo busca en `BINAM_CONVERT`, junto a su `.exe` o bajo `ext/dashcraft/target`. Detalle completo en `ext/dashcraft/README.md`. Prueba del puente en Binam Data: `crates/binam/tests/convert_shape.rs` y `convert_load.rs`.

```powershell
cd ext/dashcraft
$env:CARGO_TARGET_DIR='C:\w\out\tgt_ext'; $env:RUST_MIN_STACK='268435456'
cargo test --release
```

## 2. Compilar y probar

Requisitos: Windows 10/11, Rust estable con MSVC (más Visual Studio Build Tools), Node 22+, Microsoft Edge (Playwright con `channel: "msedge"`). Para el oráculo, Power BI Desktop instalado. Para empaquetar, NSIS (`makensis`). Hay alternativa con Docker (`oracle/test.sh`, `installer/build-win.sh`, `Dockerfile.win`).

Trampas medidas (de `docs/HANDOFF.md`):
- Los tests Rust leen el corpus en la ruta fija `/w/corpus/...`. En Windows solo resuelve si existe la unión `C:\w` -> repo (`mklink /J C:\w <repo>`). **Sin ella los tests con corpus se saltan en silencio y pasan sin probar nada.** `verify_native.ps1` crea la unión y falla si detecta saltos (`edge_cases.json` figura como excepción conocida; hoy existe en `corpus/eval`).
- `pq_m/tests/oracle.rs` necesita `RUST_MIN_STACK=268435456`.
- Las suites de UI necesitan `PW_FROM` (un `package.json` desde el que resolver Playwright; por defecto `../powerbi-to-powerpoint/tools/cv/package.json`) y `NODE_OPTIONS=--max-old-space-size=2048`.
- Scripts web con un único ámbito global: un `const`/`function` repetido rompe toda la UI; `node crates/binam/tests/js_dups.mjs` lo detecta.
- No usar `-ExecutionPolicy Bypass`: ejecutar los `.ps1` como bloque de script desde la raíz del repo.

Verificación completa o parcial (desde la raíz):

```powershell
powershell -NoProfile -Command "& ([scriptblock]::Create((Get-Content oracle/verify_native.ps1 -Raw))) -Port 8795"
powershell -NoProfile -Command "& ([scriptblock]::Create((Get-Content oracle/verify_native.ps1 -Raw))) -Port 8795 -Only js_dups,ui_smoke"
```

El script: crea `C:\w`, fija `RUST_MIN_STACK`, compila `binam-data-convert` (ext/dashcraft), ejecuta `cargo test --workspace --release --exclude binam-desktop`, compila `binam.exe` y lanza **cada suite UI con un servidor nuevo** (estado limpio), una detrás de otra. Sin `-Only` corre todo (42 entradas en `$AllSuites` más `cargo`).

### Resultados registrados (no reejecutados al escribir esto)

Fuente: logs en `out/` (no versionados).
- Última ejecución completa, `out/verify_final3.log` (2026-11-27 10:42): `cargo test` 130 pasados / 0 fallados; todas las suites UI pasan **salvo `ui_roles`: 40 pasados, 2 fallados** («el editor DAX muestra la regla: [Pais] ==» y «texto de ayuda bajo el editor DAX»; sin diagnosticar en esta revisión). Resultado global: FALLO. Esa ejecución no incluía aún `ui_fmtpane`, `ui_condfmt`, `ui_report2` ni `ui_security`.
- `out/verify_final4.log` (2026-11-27 15:02): ejecución incompleta (el log termina al empezar `ui_visuals2`): `cargo test` 146 pasados / 0 fallados y las suites hasta `ui_chrome` sin fallos (`ui_smoke` 142, `ui_pq` 122, `ui_pqdlg` 44, `ui_m5` 64, `ui_interact` 63, `ui_interact2` 41, `ui_interact3` 10, `ui_interact4` 24, `ui_chrome` 35).
- No hay un registro completo reciente de `ui_fmtpane`, `ui_condfmt`, `ui_report2` ni `ui_security` en `out/`; sus resultados se reportaron en los commits correspondientes, no en un log que se pueda releer. Antes de dar una versión por buena hay que volver a correr la verificación completa.

## 3. El oráculo (Power BI Desktop)

`notes/07-oraculo-uso.md` explica el uso. En resumen:
- **DAX**: ADOMD contra el `msmdsrv` del Desktop abierto (puerto en `%LOCALAPPDATA%\Microsoft\Power BI Desktop\AnalysisServicesWorkspaces\*\Data\msmdsrv.port.txt`; puede quedar obsoleto, relee). Los generadores son `oracle/scalar_cases*.py`, `model_cases*.py`, `query_cases.py`, `format_cases*.py`, `info_cases.py`, `edge_cases.py`.
- **M**: `oracle/m_probe.ps1` usa la API `Microsoft.Data.Mashup` de Desktop. `oracle/m_cases.py` genera `corpus/eval/*.json`: sin argumento (`oracle/m/*.txt`), `tipos`, `examples`, `conn`, `formats`, `odbc`, `cov`.
- **Interfaz**: `oracle/shot.ps1` (capturas), `oracle/uia_click.ps1` (UI Automation), `oracle/mouse.ps1` (SendInput). Nota de método (`PARITY.md`): hay que usar coordenadas físicas (script con DPI) en pantallas con escala. Un solo agente a la vez puede usar la pantalla. Trabajar siempre sobre una **copia temporal** de un `.pbix` (nunca guardar, publicar ni aplicar cambios sobre archivos del usuario) y cerrar con «No guardar».
- Sin Desktop abierto no se puede medir nada nuevo: solo se corre contra los corpus ya guardados (así se hizo la tanda de DAX del 27-nov, que quedó «sin cambios»).

## 4. Método de igualdad con Desktop

1. **Medir antes de implementar.** Se escribe el caso, se ejecuta contra el motor real y se guarda la respuesta; solo entonces se implementa. Lo que Desktop hace distinto de lo esperado se anota en `notes/`.
2. **Clean-room.** No se copia código, binarios, iconos ni textos largos de Microsoft; no se reimplementa código descompilado. Se observa comportamiento (caja negra). Iconos: Fluent UI System Icons (MIT) o dibujos propios. Los corpus derivados de informes de ejemplo de Microsoft no se redistribuyen.
3. **Ratchets.** Cada test contra corpus tiene un máximo de diferencias (`MAX_BAD`) que solo puede bajar. Valores en el código al 2026-11-27: `dax_eval` (cases, dax_queries, edge, format, scalar) 0; `pq_m` connectors 0, odbc 0, formats 2 (Parquet con brotli), cov 4 (opciones no medidas de tres conectores). `m_cases`, `m_examples`, `m_tipos` figuran en `notes/23` con 5, 5 y 59 (no se ha releído el valor en el código).
4. **Una fila pasa a ✅ en `PARITY.md` solo con una prueba contra Desktop.** Lo que se hizo «de memoria» o sin medir se rotula así.
5. Cuando el oráculo no puede dar un valor (valores de acción no serializables, cálculos visuales fuera de un visual…), se documenta y no se inventa.
6. Todo cambio con prueba; commits pequeños con el trailer `Co-Authored-By` que indique el entorno; `git add` por rutas. No publicar en GitHub sin autorización expresa del usuario.

## 5. Añadir una función DAX

1. Casos en `oracle/scalar_cases*.py` (escalares), `model_cases*.py` (modelo) o `query_cases.py` (tablas), ejecutados contra Desktop abierto; el resultado real queda en `corpus/eval/`.
2. Implementar en `crates/dax_eval/src/` hasta que `cargo test -p dax_eval` pase (los tests recorren el corpus con `MAX_BAD = 0`).
3. Contar cobertura: `oracle/coverage.py` (universo `corpus/eval/engine_functions.json`, 470 funciones). Ojo: el recuento de `notes/06` busca el nombre como literal `"NOMBRE"` en `crates/dax_eval/src/*.rs`; no prueba corrección.
4. Anotar diferencias en `notes/03-dax.md` y actualizar `PARITY.md`.

## 6. Añadir una función M

1. Añadir expresiones a `oracle/m/*.txt` (o a `oracle/m_conn.txt`, `m_formats.txt`, `m_odbc.txt`, `m_cov.txt`) y regenerar con `python oracle/m_cases.py <modo>` (necesita Desktop).
2. Implementar en `crates/pq_m/src/lib_*.rs` y registrar el nombre en el despachador (las listas `NAMES` de cada módulo; p. ej. `lib_conn.rs`).
3. `cargo test -p pq_m` (tests `oracle.rs`, `cov.rs`, `connectors.rs`, `formats.rs`, `odbc.rs`, `security.rs`…). Con la unión `C:\w` y `RUST_MIN_STACK`.
4. Recuento: `oracle/m_coverage.py` / `m_catalog.py` y `notes/06`. A 2026-11-27: 642 de 675 funciones.
5. Si el conector abre archivos o red, respetar los topes de `notes/30` (sin UNC, 512 MiB, profundidad, tiempo límite) y añadir un caso a `crates/pq_m/tests/security.rs`.

## 7. Añadir una suite de interfaz

1. Crear `crates/binam/tests/ui_xxx.mjs` siguiendo `ui_elements.mjs`: usa `playwright-core` resuelto desde `PW_FROM`, argumentos `<url> <outdir>`, `chromium.launch({ channel: "msedge" })`, acepta el aviso de privacidad por `localStorage`, carga el ejemplo (`[data-act="sample"]`), cuenta `PASS`/`FAIL` y termina con código distinto de 0 si algo falla; incluye la comprobación «sin errores de consola».
2. Registrar el nombre en `$AllSuites` y en la ayuda de `.PARAMETER Only` de `oracle/verify_native.ps1`; el script la ejecuta como `node crates\binam\tests\<suite>.mjs http://127.0.0.1:<puerto> out/shots` con un servidor nuevo.
3. Correr `-Only js_dups,<suite>`. Las suites solo cubren lo que comprueban: no sustituyen la medida contra Desktop.

## 8. Empaquetar

`installer/build-win.ps1` (MSVC + NSIS 3.x; ejecutar desde la raíz como bloque de script):

```powershell
& ([scriptblock]::Create((Get-Content .\installer\build-win.ps1 -Raw))) -OutDir dist
```

Hace: `cargo build --profile dist -p binam-desktop`; compila `binam-data-convert` (ext/dashcraft, con `CARGO_TARGET_DIR\ext-dashcraft`); localiza `WebView2Loader.dll`; genera `LICENSE.txt` (MIT + marcas) y `THIRD_PARTY_NOTICES.txt` (más NOTICE y licencia de DashCraft); ejecuta `makensis` con `installer/binam.nsi` y `installer/portable.nsi`; produce `BinamData-Setup.exe`, `BinamData-portable.exe` y `SHA256SUMS`. La versión sale de `crates/binam-desktop/Cargo.toml` (0.1.0). Variante Docker/mingw: `installer/build-win.sh`.
- `THIRD_PARTY_NOTICES.md` se regenera con `installer/notices.sh` (`cargo license`) y se conservan a mano las secciones Icons, DashCraft y «SQLite and ODBC»; `installer/test_notices.sh` lo comprueba. Si añades una dependencia, hay que regenerarlo.
- `installer/test_portable.ps1` comprueba que el lanzador portable no deja carpetas en `%TEMP%`.
- `.github/workflows/release.yml` solo corre con etiquetas `v*` y crea un borrador de release; no se ha usado (sin remoto).
- No hay firma de código ni autoactualización. Los `.exe` de `dist/` (2026-10-25) están desactualizados: hay que reconstruirlos antes de distribuir.
- Probado en esta máquina según `docs/DESKTOP.md`/`PARITY.md`: instalador y desinstalador silenciosos, `ui_smoke` contra el `.exe`. No probado a mano: diálogos nativos Abrir/Guardar, Ctrl+P y arrastrar archivos.

### Muestras locales para las pruebas

Asigna rutas absolutas a copias locales antes de ejecutar las pruebas con informes:
`BINAM_SAMPLE_A_PBIX`, `BINAM_SAMPLE_B_PBIX`, `BINAM_SAMPLE_E_PBIX`,
`BINAM_SAMPLE_F_PBIX` y `BINAM_SAMPLE_G_PBIX`. La plantilla usa
`BINAM_SAMPLE_D_PBIT`, y la prueba de ordenación sobre ABF usa `BINAM_SAMPLE_E_ABF`.

Las comprobaciones que necesitan datos de referencia privados leen esas expectativas
del entorno o de archivos JSON locales:

- `BINAM_SAMPLE_A_SELECTION` contiene el texto esperado del segmentador guardado.
  `BINAM_SAMPLE_A_TABLES` apunta a una lista JSON de nombres de tablas visibles.
  `BINAM_SAMPLE_A_QUERY_MARKER` contiene el texto esperado dentro de la última consulta.
- `BINAM_SAMPLE_A_CARDS` apunta a un objeto JSON con `cards` (valores por medida),
  `multicard` (filas esperadas), `ratio_measure` (nombre de medida) y `ratio` (valor numérico).
  `BINAM_SAMPLE_A_ACTIONS_REPORT` apunta al JSON de proyecto con los botones importados.
- `BINAM_SAMPLE_F_EXPECTED` apunta a un JSON con pares de nombre de medida y valor
  esperado, con `null` para BLANK.
- `BINAM_RT_BASELINE` apunta al inventario local de diferencias de ida y vuelta.
  Para cada referencia Desktop, configura el trío `BINAM_RT_SAMPLE_A_PBIX`,
  `BINAM_RT_SAMPLE_A_PBIT` y `BINAM_RT_SAMPLE_A_PBIP`, o los tríos equivalentes para B y C.
