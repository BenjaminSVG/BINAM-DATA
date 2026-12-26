# oracle/roundtrip

Banco de ida y vuelta semantico: abre cada `.pbix` guardado por Desktop con la API de Binam Data, exporta
(`export_pbix`, `export_pbit`, `export_pbip`, `export_model` bim/tmdl) y compara contra el original.
Test: `crates/binam/tests/roundtrip_semantic.rs`. Informe y causas: `notes/61-roundtrip.md`.
`ratchet.json`: nº de diferencias por archivo y categoria; solo puede bajar (`OBI_RT_UPDATE=1`).
Gate: `BINAM_RT_DIR` (lista `;` de archivos/carpetas). Registrado en `oracle/verify_native.ps1` (`-Only roundtrip`).

El corpus de `D:\obi-build\rea2\corpus` incluye los tres pares PBIT/PBIP
guardados por Desktop 2.160.1151.0. El banco empareja los PBIX de origen
(según el LEEME de la captura) y descubre las referencias en las carpetas
de `BINAM_RT_DIR`. Ambas comparaciones son obligatorias cuando se encuentra
alguna de las referencias de un par.

- PBIT mide presencia, orden relativo de las partes comunes, compresión,
  ruta JSON y contenido binario. En Layout se expanden las cadenas JSON.
  El esquema conserva los nombres, propiedades y orden de listas.
- PBIP compara rutas relativas, JSON sin depender del orden de las claves
  y recursos binarios. Los vínculos al nombre del contenedor se normalizan
  y se excluye `.pbi`. TMDL se revisa por archivo, propiedad y nivel de
  anidación, con categorías para el orden de `ref table`, `lineageTag` y
  cambios de comillas. El orden físico de enumeración de un directorio
  carece de significado en PBIP.
- Los detalles de estas comparaciones se escriben en `informe.json`.
  `python oracle/roundtrip/desktop_report.py <informe.json> <reporte.md>`
  genera las tablas y agrupa las 20 primeras diferencias de cada categoría.
