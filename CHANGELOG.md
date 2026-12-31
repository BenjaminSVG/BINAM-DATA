# Changelog

Formato: Keep a Changelog; versionado: SemVer (una sola versión, la de `crates/openbi-desktop/Cargo.toml`). Fechas de los commits de git (138 hasta 2026-11-30). Versión 0.1.0: **sin publicar**.

Este archivo cuenta lo que se hizo, no que esté completo ni igual a Desktop: para eso, `PARITY.md`. Las cifras de pruebas son las de los mensajes de commit y notas, no se han reejecutado.

## [0.1.1] - 2026-12-31 · Velocidad y memoria

- Sumas por grupo en una sola pasada; CSV, Excel, guardar y abrir con menos memoria; cola de consultas en la ventana; WebView2 en modo de poca memoria; límite de celdas vacías en CSV. Cifras en `docs/notas-version/v0.1.1.md`.

## 2026-12-28 · Limpieza de datos con cualquier origen

- AI Chat y el conector MCP limpian cualquier tabla cargada (antes, en AI Chat solo CSV leídos en la sesión, hasta 32 MB), también tras reabrir, sin releer el origen. Los datos cambian al momento y Deshacer funciona en la sesión.
- Los filtros «>», «<» y «contiene» ya no fallan con celdas vacías.

## 2026-12-27 · Informes compartidos con una carpeta

- Correcciones vistas en pantalla (28-12): PowerPoint visible junto a Exportar a PDF; publicar dice primero que se publicó y explica qué se quitó; el menú Compartir verde es opaco y abre las opciones reales; el cuadro Guardar muestra el tipo correcto; textos en inglés que faltaban; en informes importados caben las barras, el total no deja asomar filas y las etiquetas usan «$288 mil» como Desktop.
- **Inicio > Compartir** usa una carpeta que ya se sincroniza (OneDrive, Google Drive, Dropbox o red local), con **Publicar mis cambios**, **Traer cambios** e **Historial**; **Archivo > Abrir informe compartido** abre el informe en otro equipo. Si dos personas cambian el mismo objeto, se pregunta cuál queda.
- Límites: no es en tiempo real; los permisos son los de la carpeta; quien tenga acceso ve los datos, incluidas las columnas sensibles; las versiones anteriores se quedan en la carpeta.

## 2026-12-27 · Columnas, exportación con enlaces e inglés

- **Columnas:** clic derecho en el encabezado > **Cambiar nombre** o **Eliminar del modelo**. No se ofrece en tablas DirectQuery o calculadas, ni se puede eliminar la única columna de una tabla. Lo que usaba una columna eliminada queda con error.
- **Deshacer** recupera una tabla o columna eliminada mientras el modelo no haya cambiado después.
- Las medidas se pueden renombrar y eliminar.
- **PDF:** el texto visible de las páginas se puede seleccionar y buscar. Las páginas siguen siendo imágenes con una capa de texto.
- **PDF y PowerPoint:** los botones, formas e imágenes con acción de página o de dirección web, y el navegador de páginas, quedan como enlaces. PowerPoint sigue siendo una imagen por página, sin filtros interactivos.
- **Inglés:** traducidos menús, diálogos, avisos y mensajes del motor que salían en español; el conector MCP responde en el idioma de la interfaz.
- **Skill de Binam Data** en español e inglés (`skills/binam-data/`). `--instalar-skill` instala la española para Claude Code; la inglesa y la de Codex se copian a mano.
- Importación: decimales y miles según la cultura, CSV ANSI, todas las claves de JSON y errores de carga legibles. `DateTime.LocalNow` usa la zona horaria de Windows.
- Al reabrir informes se conservan formatos numéricos, destinos de navegación y fondos.

## 2026-12-27 · Informe de errores y correcciones de la prueba en pantalla

- **Ayuda > Informar de un error**: registro local sin datos (64 KB), texto completo a la vista y botones para copiar, abrir una incidencia en GitHub o borrar el registro. Tras un cierre inesperado se ofrece al volver a abrir. Nada se envía solo: el enlace no lleva el informe, se copia y lo pegas tú.
- La tarjeta nueva usa unidades automáticas («178 mil»), el error de columna inexistente sale en español y una medida con referencias rotas se guarda con aviso.
- Al reabrir un .pbix, las medidas importadas sin formato ya no pasan a porcentaje y las decimales conservan miles y decimales en tablas.

## 2026-12-27 · Importación, gráficos y edición de informes

- **Tablas sugeridas** de Excel ordena las sugerencias por nombre e indica la hoja de origen. La vista previa y la importación conservan la fila de encabezados como datos. Las hojas con tablas de Excel definidas quedan fuera de las sugerencias.
- Al importar una tabla con un nombre que ya existe en el modelo, la nueva recibe un número al final y se conserva la existente.
- Con unidades automáticas, los ejes con marcas de mil en mil pueden mostrar «0 mil», «1 mil», «2 mil». Con formato automático, el valor y el objetivo del medidor se abrevian según su propia magnitud.
- El margen alrededor de la página del informe es blanco en modo oscuro.
- **Deshacer** conserva los cambios hechos justo después de abrir el informe.

## 2026-12-26: modo oscuro, tablas sugeridas y protección de cambios

- Tema de la interfaz: Claro, Oscuro o el del sistema (nota 96). El lienzo y la impresión conservan los colores del informe.
- «Elegir datos»: **Tablas sugeridas** en Excel y **Seleccionar tablas relacionadas** (un salto por pulsación) en SQL Server y SQLite (nota 102).
- «Informe en blanco», «Cargar ejemplo» y «Cerrar informe» preguntan antes de descartar cambios.
- Opciones: los cambios esperan a **Aceptar**; si falla el guardado no se anuncia éxito. Se retiraron interruptores sin efecto.
- Correcciones de gráficos, segmentaciones, datos (calendario 1904, CSV por MCP) e interfaz.
- Documentación y capturas de estas novedades.
- Límites: la interfaz redondea los enteros de más de 16 cifras; Ctrl+Z no deshace una medida.

## 2026-12-26: seguridad, actualizador y tutorial

- Seguridad antes de publicar (notas 90 y 94): el aviso de confianza usa el analizador de M del motor; límites al leer xlsx y XML; credenciales ODBC fuera del aviso; aviso al exponer el servidor en la red; la instalación para todos los usuarios solo admite Archivos de programa.
- **Cambios visibles:** un `.binam` o `.pbix` suelto pide permiso antes de leer archivos, también los de su carpeta (solo los `.pbip` tienen carpeta de proyecto); en Windows las rutas de archivo necesitan letra de unidad o ser relativas (`\datos\x.csv` se rechaza).
- Actualizador (notas 89 y 92): búsqueda de versiones con permiso, manifiesto firmado y copia de recuperación. **Sin claves públicas** (`CLAVES_PUBLICAS` vacía) no instala nada, y el empaquetado de distribución se niega a compilar.
- Tutorial «Cómo usar Binam Data» con capturas (`docs/tutorial/`).
- Verificación: cargo 647/0, escritorio 9/0, convertidor 339/0 y las suites de interfaz sin fallos (4118 comprobaciones, más `ui_version`). Instaladores de prueba sin claves ni firma, **sin ejecutar**.
- **Sin probar:** descarga, instalación y recuperación del actualizador en una instalación real (0.1.0 → 0.1.1), `installer/test_installer.ps1` y el workflow de release.

## 2026-12-26: Binam Data

- La aplicación pasa a llamarse Binam Data; los proyectos nuevos son `.binam` y se siguen abriendo los `.openbi` (`docs/RENOMBRADO.md`).
- Corregido (nota 88): un `.pbix` propio conserva sus metadatos al guardarlo dos veces; la instancia única usa otro puerto; los scripts de R y Python comparten firma; el corte de red por variable acepta también el nombre anterior; el instalador lleva notas de versión propias.
- Nueva clave de `CryptKey.bin`, tomada de un informe en blanco creado para esto (**sin medir**: falta abrir en Desktop el `.pbix` de prueba).
- Verificación: cargo 604/0, DashCraft 339/0, desktop 7/0 y las suites de interfaz sin fallos (4066 comprobaciones). Instaladores generados, sin ejecutar.
- Guías en inglés, correcciones de las guías en español y portada.
- Capturas en el README y preparación de GitHub (plantillas, CI y release en borrador; **sin ejecutar** en GitHub).

## 2026-12-25 · Enteros grandes y topes de memoria

- Los enteros de más de 2^53 que llegan en un proyecto `.openbi` se conservan exactos en el motor DAX y en el servidor: guardado, exportación a `.pbix` y Parquet, filtros avanzados y parámetros de DirectQuery. **Todavía no**: la interfaz web los redondea al mostrarlos y filtrar por clic, y Binam Queries y las fuentes los siguen leyendo como decimales (lotes 3 a 5 de `docs/PLAN-ENTEROS.md`).
- Reabrir un `.openbi` conserva cada bit de los números decimales grandes.
- Topes de memoria, plazo y cancelación en el DAX del Asistente y MCP y en `open_file` y `create_column` del conector; interrupción en las funciones DAX que producen filas; topes previos en rangos de listas, `Csv.Document` y hojas de Excel casi vacías. Los valores son propuestas **sin medir**.
- Más de 2 000 000 de combinaciones de grupos ahora da error; antes el resultado se recortaba sin avisar a 500 000.
- Pendiente de `docs/PLAN-LIMITES.md`: cancelar la lectura de `.pbix`, aplicar los topes a la ventana y la red final del conector (lotes 4 en parte, 5 y 6).

## 2026-12-25: funciones DAX, columnas sensibles y revisión de los lotes 7 a 10

- Funciones DAX de usuario y columnas sensibles para la IA, ya compiladas y probadas (**sin medir** contra Desktop).
- Los 16 hallazgos de la nota 78: la credencial ODBC guardada se usa solo en el proyecto donde se confirma; las tareas usan solo la contraseña guardada; decimales ODBC sin depender de la región; se rechazan propiedades ODBC que ejecutan SQL o cambian el destino.
- Cambio visible: tras reabrir un proyecto ODBC con contraseña guardada hay que pasar otra vez por la ficha (campos vacíos) antes de Actualizar.
- Guía de usuario nueva; textos de la ficha Página web, README y aviso MCP al día.
- Conector MCP: seguridad (notas 80 a 82), fase 2 (ver los cambios en la ventana abierta, apagada por defecto; nota 85 corregida en lo principal) y guía `docs/GUIA-CONECTOR.md`. **Sin probar** con un modelo real.
- Verificación completa: cargo 572/0, openbi-convert 339/0, openbi-desktop 7/0, 91 suites de interfaz sin fallos (`ui_sample_a` y `ui_visuals5` sin sus variables: 0 comprobaciones).
- Pendiente: probar ODBC contra Oracle, PostgreSQL, MySQL y Snowflake reales (hallazgos 3, 4, 5 y 14); en la tarea web el permiso sigue siendo por origen entero (13, ahora desmarcado); la ficha «API web» sigue deshabilitada (falta medirla en Desktop).

## 2026-12-25 · Azure Maps

- Azure Maps como segundo proveedor opcional en Windows para Mapa y Mapa de Azure. Usa una clave propia, atribución por zona y zoom y un límite local mensual de 60.000 teselas. Sin conexión es la opción inicial.
- Compilado y probado con respuestas simuladas. **Sin probar** el servicio ni la exportación con una clave real.

## 2026-12-25 · Mapas en línea con ArcGIS

- ArcGIS Location Platform como proveedor opcional en Windows para Mapa, Mapa de Azure y ArcGIS Maps. Requiere una clave propia, red activa y aprobación para la sesión. Si falla la descarga o falta la atribución, el visual usa su mapa sin conexión.
- Se añadieron pruebas con un servidor TLS local y respuestas simuladas. Queda pendiente comprobar ArcGIS y la exportación con una clave real.
- Concurrencia C1 y C2: las consultas M se evalúan separadas de su aplicación y admiten cancelación (la interfaz todavía no la usa).
- Textos traducidos o sin la marca fuera del aviso legal.
- Circular: las etiquetas exteriores que se pisan poco se apartan; solo se omite la que no cabe cerca de su porción (**sin medir** de nuevo contra Desktop).
- Verificación de la fusión: cargo 584/0, openbi-convert 339/0, openbi-desktop 7/0. La pasada completa de 93 suites dejó fallos en `ui_maps_online` y `ui_sample_a`; corregidos, se repitieron esas y otras 24 relacionadas sin fallos.

## 2026-12-25: actualización programada (lotes 7 a 10) y revisiones

- ODBC con contraseña en el Administrador de credenciales y aviso del controlador que falta; fichas guiadas para HANA, Oracle, PostgreSQL, MySQL, MariaDB, Snowflake y Access (**sin probar** con servidor real).
- Clave de API, HTTPS de red interna y credenciales web en tareas programadas (**sin probar** contra SAP Gateway ni APIs reales).
- Seguridad: Oracle `DBQ=host/servicio` ya pide permiso de red; LocalDB sin servidores vinculados; la ventana autoriza por cabecera; 10 hallazgos de la nota 74.
- Abrir un `.pbix` ya no bloquea: franja discreta y permiso al Actualizar (R64).
- Fusionados sol-menores y sol-novedades (**sin medir** contra Desktop).
- Sin probar: SQL Server remoto o con dominio, SAP HANA, SAP Gateway, Oracle, PostgreSQL, MySQL, Snowflake y el aviso de Windows visto en pantalla.

## 2026-12-25: actualización programada (lotes 1 a 6) y credenciales web

- Inicio > Actualizar > Programar actualización: Windows actualiza un `.openbi` sin abrir la ventana (archivos locales, SQL Server y direcciones web anónimas; estas últimas sin probar contra un servidor real). Todo o nada, 3 copias anteriores, registro, aviso y franja. No guarda encima de un archivo cambiado sin preguntar.
- Credenciales web (nota 73, hallazgos 1 a 5): solo HTTPS, con permiso por proyecto, origen y ruta; se rechaza una respuesta que devuelva la contraseña. LocalDB por ODBC solo con controlador de SQL Server.
- Pendiente: lotes 7 a 10 (ODBC con credenciales y controladores, Basic y clave de API en tareas, fichas guiadas) y el hallazgo 6 de la nota 73.

## 2026-12-24: .pbip con marcadores y fallos de fuentes (notas 71 y 72)

- `.pbip`: abre con marcadores (también los importados de exportaciones antiguas) y se puede actualizar en Desktop 2.160 (R170-R173); comprobado en escritorio oculto: 10 páginas, 6000 filas tras Actualizar.
- `Web.Contents` y `OData.Feed`: autenticación Básica con credenciales en el almacén de Windows (solo HTTPS, o HTTP en este equipo).
- ODBC conecta con `(localdb)\MSSQLLocalDB`. `Table.FromRecords` respeta `MissingField.UseNull` y la lista de columnas. Subir un CSV ANSI ya no rompe los acentos. Una fuente que se vacía conserva los tipos.
- MCP: pozos por tipo en el esquema, `.tsv` en `open_file`, error de sintaxis DAX propio.
- Las fechas XLSX como número de la nota 72 no son un fallo: eran archivos de openpyxl (`t="n"`) y Desktop los lee igual (nota 26).
- Pendiente: precisión de `bigint`, Access ODBC con tabla vacía, hoja XLSX vacía, mensaje al renombrar una tabla SQL, columna `__metadata` de OData v2 (sin medir) y tipos `decimal` a `int64` al reabrir un `.pbix`.

## 2026-12-24: hallazgos de la revisión 89ad7ec..8c21178

- Exportar ya no absorbe en un KPI una medida real llamada `_X Goal/Status/Trend`: solo las que creó el importador (marca `kpiHelper`). Un `.openbi` importado antes no trae la marca: sus auxiliares se exportan como medidas ocultas normales.
- Aviso OBC311 también en columnas con moneda de lista sin cadena de formato.
- Circular con «Detalles»: el filtro cruzado ya no confunde pares con el mismo texto.
- Líneas y áreas con leyenda, eje secundario y múltiplos pequeños conservan las series.
- Verificación completa OK (cargo 516/0, 89 suites 4091/0); binarios e instaladores reconstruidos en `11a258b`.

## 2026-12-24: conector MCP (docs/PLAN-MCP.md, lotes 1-7)

- `openbi-mcp.exe`: la IA del usuario abre Excel, CSV, `.openbi`, `.pbix` y `.pbit`, consulta DAX agregado, crea medidas, columnas, relaciones y páginas (18 tipos de visual) y guarda `.openbi` o `.pbix`. Sin red ni puertos. Skill en `skills/openbi`, `--configurar`, `--instalar-skill`, instalador y privacidad.
- Sin probar con un modelo real en Claude Code ni Claude Desktop. Pendientes: lote 8 (marcar columnas sensibles en la interfaz) y fase 2 (ventana abierta).

## 2026-12-24: pozos pendientes de la ronda manual (R143-R148, R155, R167)

- Pozos nuevos, dibujados y conservados en `.openbi`, `.pbix` y `.pbit`: eje Y secundario (líneas y áreas), múltiplos en cintas, «Detalles» en circular y anillo, tarjeta, ruta y orden de puntos en Azure, influyentes, esquema, Gantt, ArcGIS y segmentaciones de botones y lista. Narrativa y Goals ya no ofrecen pozos. Los nombres de rol PBIR no medidos en Desktop están marcados en `report.rs`.
- Barras, embudo y columnas de texto nuevos guardan su orden por valor.
- SQL Server: «Permitir y conectar…» en el formulario, con confirmación.

## 2026-12-24: formatos (nota 69)

- Las medidas ocultas de un KPI vuelven al reabrir `.pbix`, `.pbit` y `.pbip`.
- El formato de lista (porcentaje, entero, decimal) no se pierde al exportar por `openbi-convert`.
- Los paquetes `.pbiviz` inactivos y la tarjeta de filtrado avanzado vacía se conservan al guardar.
- Verificación completa OK (cargo 506, 0 fallos).

## 2026-12-24: ronda manual R162-R169

- `.pbix`/`.pbit`/PBIR: nombres nativos únicos dentro de cada visual (dos agregados de una columna; Gantt con la misma fecha).
- Gantt: una barra por tarea, hitos sin Fin, orden alfabético. Circular: etiquetas sin pisarse y leyenda centrada.
- SQL Server: el error de red sale en español y a la vista.
- Instalador: la casilla de escritorio respeta lo que había; «Eliminar también mi configuración» borra recientes y rutas.
- Verificación completa OK (cargo 506, 0 fallos en las suites de interfaz).

## 2026-12-24: verificación completa y build local de `39a6192`

- Pruebas: `pbix_visual_fields` exige `OPENBI_CONVERT`; las etiquetas de porcentaje del anillo se esperan sin espacio, como Desktop.
- Binarios, instalador y portable de `D:\OpenBI-prueba` reconstruidos.

## [0.1.0] - sin publicar

### 2026-12-24

- Corregido: reescribir un `.pbix` conserva el tipo de dato nativo de las medidas; una tarjeta multicard importada con más filas que el máximo ya no falla al dibujarse; una edición hecha mientras se guarda el informe tras deshacer ya no se pierde del historial.
- Corregido: la categoría elegida vuelve a verse en negrita cuando las etiquetas del eje van giradas; las pruebas quedan al día con lo medido en Desktop (marcadores de línea, matriz contraída, roles y tipos de 2.161, Int64 en `.pbix`).
- Verificación nativa sobre `b0ce144`: 502 pruebas Rust y 4051 comprobaciones en 88 suites, 0 fallos. Binarios locales actualizados desde ese commit.
- Verificación nativa completa: 483 pruebas Rust y 3988 comprobaciones en 84 suites, 0 fallos. Binarios locales actualizados desde `939bc8a`.

### 2026-12-23

- Desde `0085de3`: ajustes de interfaz del informe y Binam Queries (orden predeterminado, menús, panel Formato, zoom, segmentadores, marcadores y página vacía); exportación `.pbix` conserva tipos de datos nativos de medidas y bloquea `.pbix`/`.pbit` cuando hay miembros en roles para evitar perderlos. Se añadieron consultas `INFO.VIEW.RELATIONSHIPS` para relaciones varios a uno bidireccionales, `INFO.*` de roles, formatos dinámicos y anotaciones de formato; TMDL conserva tema y formatos visuales al reabrir. También se corrigieron relaciones y tipos al actualizar el modelo. Referencias: commits `5964f21`, `7decb55`, `9182cd7`, `3430f64`, `e93754e`, `e79db3c`, `080ea13`, `780a7cc`, `777b8a2`, `1091243`, `b208f75` y `63de34d`.
- El anidamiento profundo de Binam Queries se ejecuta en un hilo con pila de 16 MiB (`63de34d`); no se midió contra Desktop. La exportación compatible `.pbix` aplana los niveles de jerarquía del informe, según `crates/openbi/src/pbix.rs` y `notes/57`.
- Verificación nativa de `main` con 475 pruebas Rust y 3968 comprobaciones de las suites del script, incluidas las dos suites con muestras explícitas. Cero fallos. La prueba de muestra A comprueba los porcentajes del anillo con el separador decimal de la configuración regional.
- Actualización local de los binarios release de escritorio y conversión en `D:\OpenBI-prueba` (compilación `87607b4`, ambos SHA-256 verificados).

### 2026-12-22

- Sugerencias de fórmulas en un solo componente (`web/suggest.js`) para DAX y M. Llegan a roles, grupos de cálculo, cálculos visuales, barra de Binam Queries, columna personalizada, configuración del paso y consulta en blanco, que no las tenían. El catálogo DAX (`web/daxcat.js`) cubre las 472 funciones que declara el motor, con firma y ayuda (antes 281). Suite `ui_suggest`. El orden de la lista y las teclas no se han medido en Desktop.

### 2026-12-02

- Desktop 2.160 abrió los .pbix de la API para muestra C, muestra B y muestra A. La bisección aisló dos causas de rechazo: jerarquías sin `U$` y variaciones incoherentes con `ShowAsVariationsOnly`. La salida compatible aplana niveles y conserva imágenes incrustadas. muestra A conservó 21 PNG byte a byte y la prueba de Layout registró 130 visuales en siete páginas. La variante A abrió con imágenes y sin avisos de campos en Dashboard y Home, con diferencias aún en el mapa de calor y la línea de Total Reports. También abrió la variante C con PBIR, con diferencias de datos y escala. Notas 57, 62.
- Validación del paquete OBC440–OBC449, versión calculada y preservación de Layout original cuando el informe sigue intacto (`4528374`). La salida omite `SecurityBindings`. Notas 58, 60.
- Banco semántico: 36/38 muestras abrieron en OpenBI y 36/36 exportaron a cada formato. Errores 60 → 0, diferencias de Layout PBIT 3443 → 0 y orden de partes comunes PBIX 18 → 0. PBIT/PBIP/BIM/TMDL se exportan sin filas. Nota 61.
- Vista muestra A: mapa de calor de 135 celdas con colores iguales a Desktop (`eace1e1`), formato de `cardVisual` y del contenedor medido (`42879f3`), imágenes incrustadas con la CSP vigente y contexto DAX por visual con cero diferencias en las 27 tarjetas comparadas (`d36097b`, `f25332d`). Notas 53, 56.

### 2026-12-01
- Scripting Python/R (`notes/45`-`48`; commits `b2e40d2`, `34b1790`, `8b2ea15`, `37d6fa6`): cada lenguaje desactivado por defecto; habilitar o cambiar de intérprete exige confirmación; `/api/m/run` exige `confirm_run:true` y la interfaz reintenta una vez por sesión; `/api/m/steps` neutro (`not_evaluated`); caché de resultados por sesión (TTL 60 s). R probado con R 4.6.2 real (13 pruebas de motor, visual PNG); **R sin medir contra Desktop**. El script de los visuales Python/R viaja en `.pbip`/`.pbit` (`pythonVisual`/`scriptVisual`, medido en Desktop 2.160). Los scripts ejecutan código local con los permisos del usuario, sin sandbox.
- DirectQuery niveles 1-3 (`docs/DIRECTQUERY.md`): T1 `mode` directQuery/dual con ida y vuelta en TMDL, BIM, `.pbip`, `.pbit` y `.pbix` propio; T4 análisis DAX; T5 API de nivel 2 (poda de columnas, `SELECT` parametrizado por TDS, límites, cancelación, TTL, confirmación DQ070, roles bloqueados DQ032); T6 interfaz (radios, distintivos, modo de almacenamiento, confirmación de orígenes, errores DQxxx, Cancelar, Opciones > DirectQuery; `ui_dq` 60/0 registrada); T7 plegado parcial (solo `GROUP BY` parametrizado con `COUNT_BIG`; las demás agregaciones no se pliegan y vuelven al nivel 2). **Probado solo con un servidor TDS falso local y modelos JSON; sin SQL Server real ni SSPI.** Mensajes DQ001-DQ070 y aviso de nivel 1 provisionales (decisión de OpenBI). `Dual` se carga como Importar. Mediciones parciales en Desktop 2.160 (`notes/49`): M-DQ2/5/6/7 sin medir.
- `.pbix` de Desktop (`004e6ce`, `notes/37`): OpenBI abre los `.pbix` guardados por Power BI Desktop con un descompresor XPress9 propio en Rust, **porte del código MIT de Microsoft por decisión expresa del usuario (2026-12-01)**, con aviso en `THIRD_PARTY_NOTICES.md`; lee diccionarios Huffman clase 703122. 8 de 8 muestras con 0 diferencias de celdas frente a pbixray; el resto de variantes no se afirma.

### 2026-11-30
- `.pbix` con datos (`notes/37`, `notes/40` §1, `notes/42`): el DataModel reescrito por OpenBI (escritor ABF/VertiPaq/XPress9/SQLite con cabecera a cero, GUID de grupo, versión 3/2, `db.xml` y CryptKey válidos) **abre en Power BI Desktop 2.160 con los datos intactos** (5 066 filas, 10 medidas); la anotación `OpenBI.Schema` se conserva sin molestar. Las **relaciones** se escriben con el perfil `rel_v2` medido en Desktop (tabla de sistema `R$…` + `RelationshipIndexStorage`): Desktop las materializa y filtra (560/507/533); muchos-a-muchos y extremos fuera de alcance quedan en la anotación con aviso `OBP504`. Pendiente: relaciones de otros tipos y cardinalidades.
- `.pbids` medido en Desktop 2.160 (`notes/40` §2, suite `ui_pbids`): Desktop no asocia el tipo de archivo (hay que pasar la ruta a `pbidesktop.exe`) y acepta la salida de OpenBI; pendiente tratar `mode:null` y alinear esquema/M con lo que escribe Desktop.
- Tema JSON medido (`notes/40` §3, suite `ui_theme`): claves de primer nivel y `visualStyles` de Desktop 2.160 (UTF-8 con BOM, imagen en base64); OpenBI ya cubre las claves.
- `visualType` PBIR medidos (`notes/40` §4, commit `05759f4`): `stackedAreaChart`, `hundredPercentStackedAreaChart`, `lineStackedColumnComboChart`, `ribbonChart` ya no se pierden al exportar `.pbit`/`.pbip`; `filledMap`, `shapeMap`, `keyDriversVisual`, `decompositionTreeVisual` y `aiNarratives` medidos; `pctarea` confirmado inexistente.
- `.pbiviz`: solo detección y aviso honesto, nunca se ejecuta su código (`formats_extra.js`, `chrome.js`).
- Parquet: `Parquet.Document` admite brotli (`brotli-decompressor`) y existe `/api/export_parquet` (`crates/pbi_formats`, `crates/openbi/src/lib.rs`).
- Red saliente, fases F6a/F6b (`docs/RED.md`): `Web.Contents`/`OData.Feed` con `https` vía rustls (TLS 1.2/1.3, verificación siempre activa), interruptor «permitir red» apagado por defecto, aprobación de origen por sesión antes de resolver DNS, IPs privadas/loopback bloqueadas, `OPENBI_NO_NETWORK=1`, almacén de credenciales interno con `Secret`. Pendiente: integración con M, diálogos, DPAPI, SQL Server y ODBC remoto.
- Confianza al abrir `.pbip` (decisión del usuario): confirmación cuando una consulta M usa rutas fuera de la carpeta del proyecto; suite `ui_trust`.
- Token de sesión: token de 256 bits por ejecución obligatorio en `/api/*` (cabecera o cookie `SameSite=Strict; HttpOnly`); el lanzador abre `/?t=<token>` una vez. CSP sin `unsafe-eval` (las suites pasan `bypassCSP`).
- Asistente IA, fase A (`docs/AI.md`, crate `openbi_ai`, suite `ui_ai`): chat con SSE, proveedor compatible con OpenAI (OmniRoute/Ollama locales incluidos), Anthropic y Gemini por interfaz; contexto de esquema por niveles, claves fuera del proyecto, límites y cancelación.
- DAX `INFO.*` parcial (`notes/38` §F3): `INFO.ATTRIBUTEHIERARCHIES` 72/72 filas, `INFO.CALCDEPENDENCY`/`INFO.DEPENDENCIES` 139/139, `INFO.CULTURES` con `meta.culture`, `INFO.FORMATSTRINGDEFINITIONS` con formato dinámico; el resto documentado como dependencia de VertiPaq/CSDL. `ROLLUPISSUBTOTAL` rechaza la aridad medida.
- M (`notes/39`): las 33 funciones pendientes no se implementan sin oráculo (acciones y expresiones no serializables); propuesta de falsos positivos una a una.
- Medición de interfaz en Desktop 2.160 (`notes/40` §A/C/D, `notes/41`): exportación real (solo CSV, aviso de límite a 30 000 líneas, `data.csv`, valores crudos, «Mostrar punto de datos como tabla»), lienzo 1920x1080, fondo del lienzo y papel tapiz, tooltip 400x300, panel de selección, segmentador de fecha «Entre» y Fecha relativa, marcadores, mapa de burbujas, diseño móvil, analizador Consulta DAX/directa/Otros, tarjeta con formato dinámico y atajos Ctrl+C/V/Z/Y/Supr.
- Herramientas de medición nuevas: `oracle/m1_*`..`m4_*` (UIA, clics físicos, DPI-aware); se ejecutan sin `-File` vía scriptblock.
- Plan de paridad por fases y decisiones del usuario: `docs/PLAN-PARIDAD.md` (F0-F9; decisiones tomadas: flujo asistido para `.pbix` de Desktop, red con interruptor, confirmación al abrir `.pbip`, CSP sin `unsafe-eval`).
- **Verificación**: pospuesta al final por pedido del usuario; la última ejecución completa sigue siendo la del 2026-11-27 (`ui_roles` con 2 fallos). `verify_native.ps1` lista ahora 52 entradas; nada del trabajo de este día está verificado como conjunto.

### 2026-11-28
- `.pbit` (`notes/36`, `ext/dashcraft/crates/openbi-convert`): exportador (`export-pbit`) y lector (`import-model x.pbit`), con zip acotado, Layout legacy PBIR↔Layout, lector de `DataMashup` y ida y vuelta exacta con PBIP. Comprobado con Power BI Desktop 2.160: abre la plantilla, pide el parámetro, carga datos de un CSV local y la re-exporta; también la muestra COVID de Microsoft se importa. Arreglos al modelo exportado que Desktop exigió (también valen para PBIP): columnas de tablas calculadas `[Nombre]`, `Ordinal` entero en grupos de cálculo, `DiscourageImplicitMeasures` con grupos de cálculo.
- Interfaz: Guardar como ofrece `.pbit` y `.pbip`, Archivo > Exportar > «Plantilla de Power BI» (con «Descripción de plantilla» como Desktop) y Abrir acepta `.pbit`/`.pbip`; en la app de escritorio los cuadros nativos usan los tipos de archivo medidos en Desktop (`web/pbfile.js`, registro `PBFILE` listo para `.pbix`). Suite `ui_pbit` (35 comprobaciones) y `tests/pbit.rs` (8 pruebas).
- `.pbix` con datos (`notes/37`, `crates/pbi_formats/src/datamodel`): lector propio de ABF + VertiPaq (IDF, diccionarios, Huffman Latin-1, metadatos SQLite) con 0 diferencias frente a pbixray en 6 muestras (14,2 M celdas); cabecera de bloque XPress9 medida (CRC32C) y bloques de solo literales aceptados por el descompresor de referencia; escritor de columnas, ABF y metadatos con lectura de vuelta por pbixray. Pendiente: descompresor XPress9 completo y comprobar con Desktop (`3089ebc`, `5984beb`).
- Pantalla de Inicio como la de Power BI Desktop 2.159 (`web/start.js`): se muestra al arrancar (app de escritorio y web) y con Archivo > Inicio / Cerrar informe; barra lateral, aviso propio descartable, seis tarjetas de origen, Recomendado con la guía propia, Recientes (metadatos en `localStorage`) y Compartido conmigo, buscador y Filtro. Suite `ui_start` (63 comprobaciones).

### 2026-11-27
- Formato condicional: menú del campo, destinos, mínimo/máximo e iconos, medido en Desktop 2.159 (`ab3f9de`). Panel Formato: orden medido de KPI, tarjeta, tabla, matriz, segmentador y mapas (`4a68822`) y de línea/áreas/cascada/embudo/dispersión/circular/treemap/medidor con suite `ui_fmtpane` (`42aefd9`, `notes/32`).
- M: 71 funciones nuevas (fuentes perezosas de bases de datos y nube, `Cube.*`, `Geography/Geometry`, `Diagnostics.*`) con 2.569 casos medidos, 2.565 iguales (`bb39456`). `notes/06`: cobertura M **642/675**; DAX **462/470** sin cambios (`b7f11a9`).
- Seguridad (`notes/30`): CSP y cabeceras, comprobación `Sec-Fetch-Site`, 413, hilo del servidor con pila grande y `panic` a 500, XSS en formas, canal de instancia única acotado, suite `ui_security` (`dc23acd`); topes de memoria y descompresión, sin rutas UNC, límite de anidamiento, lectores Parquet/XML sin `panic`, `catch_unwind` por consulta (`ee74d44`).
- Auditoría del informe (`notes/31`): Editar interacciones y Texto alternativo en la cinta, colores del tema en los visuales, orden de visual persistente, Actualizar marcador; suite `ui_report2` (`f567f0e`).
- Obtener datos: listas completas por chip, Tabla/Consulta en blanco, barra de cambios pendientes, Combinar carpeta, tabla por ejemplos, opciones de presentación, Examinar nativo (`e5072ee`); ventana y fichas medidas en Desktop 2.159 (`40a104c`, `notes/27`).
- Conectores locales (`notes/29`): `Odbc.DataSource/Query/InferOptions` sobre `odbc32.dll` (solo lectura, 51 casos medidos), `Sqlite.Database/Tables` de solo lectura (extensión de OpenBI), API de credenciales en memoria y fichas SQLite/ODBC con suite `ui_db` (`b0a88c2`, `67116a5`, `60445bd`, `7ee27ce`).
- PBIR: marcadores, interacciones de visuales, colores de tema personalizado y más formato de visual, con ida y vuelta (`9eaa12b`).
- Formatos de archivo (`notes/26`): `Parquet.Document` (PLAIN/diccionario/RLE/delta; snappy/gzip/zstd/lz4; dependencia nueva `ruzstd`, MIT), `Csv.Document` con todas las opciones, detección por extensión y contenido con mensajes claros (`.ods`, `.pbix`, PDF), suite `ui_formats` (`1ae467b`, `ec8b815`). 451 de 453 casos iguales (los 2 restantes: Parquet con brotli).
- Vista de consulta DAX: corregido el margen del número de línea (`ad4eb96`). `verify_native` lista `ui_getdata` y `ui_formats` (`2bf2494`).
- Documentación: guía de usuario (`docs/GUIA-USUARIO.md`), guía de desarrollo (`docs/DESARROLLO.md`), `PARITY.md`, `README.md` y `docs/HANDOFF.md` reescritos con el estado real.

### 2026-11-26
- `Web.Page` / `Html.Table` sobre HTML local (parser y selectores CSS) y diagnóstico de `Pdf.Tables` (`49b0db0`); `Excel.Workbook` sobre `.xls` (BIFF8) y celdas `t="n"` nunca fecha (`ecb06a9`).
- Exportar: `.xlsx`/CSV (resumidos y subyacentes), PNG, PPTX, BIM y TMDL desde la cinta; suite `ui_export` y `notes/28` (`28fec81`, `52a21ca`).
- Cálculos visuales: semántica medida en Desktop 2.159 (RANK por eje, RANGE vía SUMX, sin REMAINING, booleanos), primero/último solo en texto, `0.00%` en «Mostrar valor como» (`6e357bc`); matriz con COLUMNS y totales (`a118cc2`, `caf0f37`); persistencia PBIP (`5b89eb6`); minigráficos (`569ccb2`); notas 22, 23 y 25.
- Cinta: Bloquear objetos de página y visuales de IA (`42dbe98`), Formas e Imagen y Vista de página medidos (`f6da7cf`), Diseño móvil, Analizador de rendimiento, Sincronización de segmentaciones, Botones y formato de forma/imagen (`9d7887c`); auditoría `notes/20`.
- Formato dinámico de grupos de cálculo en gráficos/totales y subtotales de matriz (`181f720`, `8e35e8d`); «Mostrar valor como» con los menús medidos (`cdde990`, `1425270`).
- PBIR/PBIP: importación y exportación con filtros, formato básico, informes hermanos y conservación literal del resto (`22b3ad0`, `ac930ad`); Guardar como PBIP con suite `ui_pbipsave` (`9e956d1`); persistencia del estado de carga por tabla (`cca3ac0`).
- Editor DAX y barra de fórmulas: ventanas emergentes de autocompletado/firma sin recortes, suite `ui_fbar` (`8b2e008`, `a10e4d3`).
- M: límite de tiempo por evaluación (60 s, `OPENBI_M_TIMEOUT_SECS`) con cancelación (`65bcec4`); AM/PM con designadores vacíos y casos de inferencia en de-DE/fr-FR/pt-BR (`24dbdcc`).
- Instalador: el lanzador portable borra su carpeta temporal y hay prueba (`86298b6`, `e62d15c`); `notices.sh` conserva secciones manuales (`31607f1`); sin URL a un repositorio inexistente (`3a0eaea`).
- Tabla de fechas marcada se comporta como tal aunque tenga huecos (`173d22c`); trimestre «Trim. N» medido en es-MX (`7d3f78d`).
- `verify_native`: cada suite arranca un servidor nuevo (`cb12f91`); busca `openbi-convert` bajo `CARGO_TARGET_DIR` (`7bf92eb`).
- Notas: exportar PBIT, qué se sabe y qué falta medir; no hay exportador (`aa0b01c`).

### 2026-11-15
- Auditoría de las funciones del modelo (`notes/11`, `64b30c2`) y, a partir de ella: ordenar por columna, resumir por, formato de columna en agregaciones implícitas (`5d602c4`); roles y «Ver como» (`2450c58`); parámetros de rango numérico y de campos (`921d187`); «Mostrar valor como» (`fc0c71b`); jerarquías de usuario y fecha automática (`2b1aeb8`); carpetas, categoría de datos, sinónimos y tabla de fechas (`c5f897a`); grupos de cálculo con formato dinámico (`bfb445d`); inferencia de tipos por cultura, 10 tipos (`98edca0`).
- Abrir un proyecto de Power BI (PBIP/TMDL/`model.bim`) con sus datos: `POST /api/import_pbip` (`a2c93a0`).
- M: `Table.FuzzyJoin`, `FuzzyNestedJoin`, `FuzzyGroup`, `AddFuzzyClusterColumn` a partir de la especificación de comportamiento (`2dd8830`).
- El instalador y el portable incluyen `openbi-convert` y los avisos de terceros (`cbe57cb`); herramientas de verificación (`a405fa3`).

### 2026-11-14
- `ext/dashcraft`: copia de cuatro crates MIT/Apache de DashCraft en un workspace separado (`771e83a`, `416d881`) y `openbi-convert` con `inspect`/`import-model` (`1a3d8f0`).
- Panel Formato en el orden de Desktop 2.159, panel de medida rápida, copiar formato, ventana de Obtener datos y menús de la cinta (`8dcfaef`, `4549f2f`).
- `dax_eval`: trinquete de casos límite de 46 a 0 sobre 11.783 casos del motor (`c6095fb`). `pq_m`: codificaciones de texto reales y tablas de navegación SQL perezosas (`e4f8f3d`). Especificación de la coincidencia difusa de Power Query con 858 casos medidos (`7e2a88f`).

### 2026-10-30
- Interfaz: iconos Fluent, vista Modelo, diálogos de Binam Queries, menús del informe, herramientas de Inicio (`8d01728`). `dax_eval`: `INFO.*` con filas reales y arreglos de casos límite (`b825507`). `pq_m`: `Date.IsIn*`, `DateTime.IsIn*`, relojes, `Xml.*`, `Web.Headers`, conectores como stubs (`42580c5`). CI de Windows (MSVC + NSIS) y tablas de paridad (`1926474`).

### 2026-10-29
- Punto de control de traspaso: cadenas de formato (`FORMAT`), comportamientos del modelo (RLS, parámetros, fechas, inferencia CSV, cálculos visuales), menús medidos de Desktop (`6cbd539`).

### 2026-10-26
- Pestañas contextuales de cinta, diálogos, vista TMDL, temas y opciones (`aa548ef`); mapas sin conexión, elementos influyentes, esquema jerárquico, narrativa, P y R, tarjetas de resultados, múltiplos pequeños, barras de error y previsión (`84d183b`); editor de Binam Queries con cinta, menús y diálogos como Desktop (`e9e3044`).

### 2026-10-25
- Aplicación de escritorio para Windows: ventana WebView2, Abrir/Guardar nativos, arrastrar y soltar, asociación `.openbi`, instancia única, estado de ventana, Ctrl+P; instalador NSIS y portable; avisos de terceros; iconos; página de Acerca de, licencias y privacidad con aviso del primer arranque; `openbi::serve` con cierre limpio y comprobación de Host/Origin en loopback (`0eed340`, `f71d97c`). Documentos de privacidad, seguridad, marcas, avisos de terceros y código de conducta.
- Cromo de Desktop (cintas, galerías, barras de estado y páginas, panel de formato) y capa de interacción (`bfa066d`); panel de filtros, drill, tooltips, marcadores, formato condicional, deshacer/rehacer, paleta de comandos, exportación a PDF, vista Modelo y editor DAX (`515ea6f`); 26 tipos de visual con renderizadores SVG (`d70b887`); editor de Binam Queries (`a451bf6`).
- `dax_eval`: 67 funciones `INFO.*` (`dcba67a`), `queries4` 0/181 (`79c45c2`), `AMORDEGRC` y metadatos `INFO` (`17a5658`). `pq_m`: tipos, metadatos, `BinaryFormat`, divisores (`ef85900`); conectores `Excel.Workbook`, carpeta, Web, CSV y SQLite medidos contra el motor (`4485ee5`); ticks enteros de 100 ns y formato/lectura por cultura en 8 culturas (`44258ea`).

### 2026-10-24
- Carcasa estilo Power BI Desktop: barra de título, pestañas de cinta, navegación izquierda, paneles Filtros/Visualizaciones/Datos, pestañas de página, barra de estado con zoom (`f019ccf`). Hoja de ruta (`32ca663`).

### 2026-10-23
- Primera versión de OpenBI: motor DAX, analizador y lectores de `.pbix`/PBIR en una aplicación web local (`6052197`).
- DAX: inteligencia de tiempo completa, `SUMMARIZE`/`SUMMARIZECOLUMNS`/`GROUPBY`, variables de tabla, `EARLIER`, estadística (`0e13990`); matemáticas, trigonometría, bits, distribuciones, finanzas, `XNPV`/`XIRR`, secciones de `FORMAT` (`9be1b17`); funciones de ventana, rangos, subtotales, saldos (`052260e`); pestaña de consultas DAX (`e87a68b`).
- Interfaz: matriz, columnas, apiladas, áreas, anillo, dispersión, pozos de campos y formato (`1e1646e`); pestaña Binam Queries con editor M, pasos, vista previa y carga (`d448711`).
- Binam Queries (`pq_m`): parser, evaluador perezoso y unas 330 funciones, con el motor como oráculo (570/572 casos iguales) (`0159643`); fechas, horas, duraciones y zonas (691/695) (`5bfa0e3`); binarios, CSV, JSON, líneas y archivos locales protegidos (744/750) (`c238038`); funciones de lista con comparadores, divisores y formatos (`70c53a5`).
