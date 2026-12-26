# DirectQuery en Binam Data: diseño y estado

Diseño: propuesta del 2026-12-01. **La implementación empezó el mismo día; ver «Estado de implementación» (2026-12-01) justo debajo.** Lo que sigue en este párrafo y en las secciones 0-8 describe el diseño y el punto de partida, no el estado actual. Punto de partida: Binam Data no tenía DirectQuery: una tabla con `mode: directQuery` se abre vacía con el aviso «origen remoto, DirectQuery o de tipo «…»: tabla vacía» (`crates/binam/src/pbip.rs` ~l.287, `crates/binam/src/pbix.rs` ~l.262) y la conversión emite `OBC103` («Binam Data imports data, it does not query live», `ext/dashcraft/crates/binam-convert/src/import.rs` ~l.294). El diagnóstico de `PARITY.md` fija «Consulta directa = 0» en el analizador de rendimiento (`crates/binam/web/ribbon3.js` l.24 y l.44).

## Estado de implementación (2026-12-01)

Qué hay hecho y qué no. Todo lo hecho se probó **solo contra un servidor TDS falso local** (`sql_fixture`, `BINAM_SQL_FIXTURE=1`, 127.0.0.1) y con modelos JSON. **Ninguna ruta se ha probado contra un SQL Server real**, y la verificación completa del conjunto sigue pospuesta (`docs/HANDOFF.md` §5).

| Tarea | Commit | Estado |
|---|---|---|
| T0 mediciones en Desktop 2.160 | `e1b6c8f` (`notes/49`) | Parcial: TMDL a mano, distintivos, modo de almacenamiento, ausencia de aviso tras «Siguiente»/«Load» y consultas de metadatos/sonda, todo con un servidor falso. **No medido: M-DQ2, M-DQ5, M-DQ6, M-DQ7.** |
| T1 formatos (nivel 1) | `b430ca5` | `mode` directQuery/dual con ida y vuelta en TMDL, BIM, `.pbip`, `.pbit` y `.pbix` propio (`meta.storage` por tabla; estado `directquery` sin ejecutar M); `OBC108` si no hay SQL reconocible. Un `.pbix` Binam Data con tabla DirectQuery **no se ha abierto en Desktop** (M-DQ4 del diseño). |
| T2/T3 cable TDS y generador SQL | `8a40b80` | `sp_executesql` parametrizado, límites (1 M filas, 20 M celdas, 256 MiB, tiempo, cancelación; DQ020/DQ060) y reconocedor M. Solo SELECT. |
| T4 análisis DAX | `4b5ee49` | Columnas necesarias, filtros empujables, forma plegable, `Model::with_partial_tables`. Solo con modelos JSON. |
| T5 nivel 2 (API) | `7870729` | `POST /api/query` con poda de columnas y SELECT parametrizado por TDS, límites, cancelación, TTL, confirmación por origen (DQ070), roles bloqueados (DQ032), `Partition.Mode` en el `.pbix` propio. |
| T6 interfaz | `447537e` | Radios Importar/DirectQuery en SQL Server, distintivos y «Modo de almacenamiento» como en Desktop (medidos en `.pbip` con servidor falso), confirmación de orígenes, errores DQxxx, Cancelar, Opciones > DirectQuery con TTL, Binam Queries sin ejecutar M. `ui_dq` 60/0 registrada. |
| T7 nivel 3 (plegado parcial) | `46641db` | Solo `GROUP BY` parametrizado con `COUNT_BIG`; igual al nivel 2 en la fixture local (nulos, duplicados, dimensión Importar, texto con retroceso). **`SUM`, `MIN`, `MAX`, `AVERAGE` y el resto no se pliegan** (vuelven al nivel 2). `dq.folded` informa lo plegado. |
| T8 verificación y documentación | pendiente | Suites `dq_*` en `verify_native.ps1` y filas finales de `PARITY.md`: sin cerrar. |

### Textos provisionales

Los mensajes **DQ001-DQ070** y el aviso de nivel 1 («Binam Data todavía no consulta en vivo…») son una **decisión propia de Binam Data**, no texto de Desktop: Desktop no avisa al elegir DirectQuery (`notes/49`). Los únicos textos de DirectQuery medidos en Desktop son los de `TOPNSKIP` y `APPROXIMATEDISTINCTCOUNT` (§0) y los diálogos de cambio de modo de almacenamiento de `notes/49`. Hasta medir M-DQ2/M-DQ6, DQ020 (límite de filas) y DQ030-DQ032 (restricciones de DAX/RLS) siguen provisionales. El texto de «Dual»/«Importar» al cambiar el modo en Binam Data también es propio.

### Qué no se ha medido ni probado

- **SQL Server real**: tipos (`decimal`, `money`, `datetime2`, `varchar` no UTF-8), intercalación y comparación de texto, precisión de `AVG`/`SUM`, tiempos, cancelación con una consulta larga en el servidor, TDS 8, Azure SQL.
- **SSPI/Kerberos/NTLM**: sin probar (`AuthenticationKind="Windows"`, `notes/43`).
- **Desktop**: M-DQ2 (mensaje del límite de 1 000 000 de filas), M-DQ5 (SQL que Desktop envía por un visual), M-DQ6 y M-DQ7 (restricciones de DAX/RLS, actualización); Desktop no llegó a terminar «Creando conexiones de DirectQuery» contra el servidor falso (`notes/49`).
- `Dual` se guarda y se **carga como Importar**: Binam Data no tiene caché dual.
- Plegado nativo de `SUM`/`MIN`/`MAX`/`AVERAGE`: no hecho.
- La IA nunca recibe filas de tablas DirectQuery (diseño §4.7); no hay prueba contra un proveedor real.
- Privacidad: DirectQuery consulta en vivo solo con red permitida y origen confirmado; caché TTL en memoria (`PRIVACY_ES.md`).

Reglas heredadas que este diseño no puede romper: `docs/RED.md` (interruptor «permitir red» apagado, aprobación de origen por sesión, credenciales solo del almacén, IP privadas con confirmación extra), `notes/43-sqlserver.md` (cliente TDS propio, solo SELECT, límites), `docs/HANDOFF.md` §3 (medir contra Desktop antes de implementar; clean-room; ratchets que solo bajan; no publicar).

## 0. Lo que se sabe de Desktop y lo que no

Comprobable en el repo:
- `notes/46` §4 (Desktop 2.160, es-ES): en Obtener datos > SQL Server hay «Modo de conectividad» (tooltip en inglés «Select the default storage mode for new tables») con «Importar» (por defecto) y «DirectQuery»; no sale aviso al elegirlo; las opciones avanzadas no cambian; «Siguiente» está deshabilitado hasta rellenar Servidor, así que el aviso posterior **no se midió**.
- `notes/46` bloque 1: la página de opciones «DirectQuery» tiene una sola casilla, «Tratar SAP HANA como origen relacional».
- Dos mensajes de Desktop ya están en `crates/dax_eval/src/m10.rs` (l.432 y l.490): `TOPNSKIP` («The TOPNSKIP function is incompatible with the DirectQuery data source, as it does not support skipping rows before returning the result rows.») y `APPROXIMATEDISTINCTCOUNT` («The function APPROXIMATEDISTINCTCOUNT isn't supported for this storage mode.»). Son los únicos textos de DirectQuery medidos.
- `notes/27`: el diálogo de SSAS trae Importar/DirectQuery con DirectQuery marcado.

Todo lo demás de Desktop (límite de 1 millón de filas y su texto, restricciones de DAX, forma guardada en TMDL/PBIR, SQL que genera, tiempos de espera, caché) está **sin medir**. Donde este documento usa un texto de error que no es de Desktop lo marca «provisional (sin medir)» y le asigna un código `DQnnn` para sustituirlo tras medir (§6).

## 1. Alcance en tres niveles

Cada nivel es entregable y útil sin el siguiente. El nivel 2 depende del 1; el 3 del 2.

### Nivel 1: modo de almacenamiento (metadatos, sin conectar)

Entra:
- Guardar y leer el modo por partición: `mode: directQuery` (TMDL), `"mode": "directQuery"` (BIM/TMSL, ya lo lee `pbip.rs`), y en el `.pbix` propio dentro de la anotación `OpenBI.Schema` (`crates/pbi_formats/src/datamodel/model_read.rs`, `SCHEMA_ANNOTATION`). Ida y vuelta sin pérdida: abrir y guardar un proyecto con tablas DirectQuery conserva `mode`.
- Mostrarlo: vista de modelo (cabecera de la tabla con el distintivo de modo), «Propiedades» de tabla (campo «Modo de almacenamiento»: Importar / DirectQuery / Dual, solo lectura en el nivel 1), Obtener datos > SQL Server con los radios Importar/DirectQuery activos (hoy `crates/binam/web/getdata.js` l.378 los deshabilita con `dis(...)`), página Archivo > Opciones > DirectQuery como en Desktop (una casilla guardada y sin efecto, nota «Binam Data no usa SAP HANA»).
- Al elegir DirectQuery en el nivel 1 solo: aviso claro «Binam Data todavía no consulta en vivo: la tabla se importará.» y el modo guardado es `import`. Con el nivel 2 el radio crea de verdad una tabla DirectQuery (§1 nivel 2).
- `Dual`: se lee, se conserva y se trata como importada (materializada); en composite no se conmuta nada.

No entra: ninguna consulta a la fuente, ningún cambio de comportamiento de las tablas Importar. Una tabla DirectQuery abierta en el nivel 1 sigue vacía, ahora con el aviso «Tabla DirectQuery: Binam Data aún no consulta en vivo» en lugar del texto genérico (cambiar el literal exige tocar los dos sitios de §2).

Error/aviso visible: el de arriba. Provisional (sin medir): DQ001 «La tabla «{t}» usa DirectQuery. Esta versión de Binam Data no consulta en vivo; los visuales que la usan se muestran vacíos.»

Riesgos: (a) perder `mode` al exportar `.pbit`/`.pbip` y que Desktop lo abra como Importar con otra carga; (b) que `.pbix` de Desktop con DirectQuery no tenga datos (ya documentado en `notes/37`: fuera de alcance) y se confunda con error.

### Nivel 2: DirectQuery por recuperación en vivo

Idea: la tabla DirectQuery **no se materializa** en `dax_eval::Model`. Al evaluar la consulta de un visual (`App::query` en `crates/binam/src/lib.rs` l.764, y `/api/dax`) Binam Data calcula qué columnas necesita, las pide a la fuente con `SELECT` y evalúa el DAX en local sobre lo recuperado, en un modelo temporal que se descarta.

Entra:
- Tablas DirectQuery cuya partición sea una navegación directa de SQL Server (`Sql.Database(servidor, base)` + `Source{[Schema="…",Item="…"]}[Data]`), opcionalmente con `Table.SelectColumns`/`Table.RemoveColumns`/`Table.RenameColumns` (se traducen a la lista de columnas SQL y alias). Cualquier otro paso M, consulta nativa (`Query=`/`Value.NativeQuery`) o fuente que no sea SQL Server: la tabla se marca «no consultable» (DQ010).
- Poda de columnas: del conjunto (campos de agrupación, filtros de segmentación/informe/página/visual, columnas referenciadas por las medidas de la consulta y por sus dependencias transitivas, columnas de relación entre tablas) se obtiene por tabla DirectQuery la lista exacta; nunca `SELECT *`.
- Filtros empujables a `WHERE`, solo si la consulta es «segura para empujar» (regla abajo): igualdad, `IN` (lista de hasta 1000 valores; más: no se empuja y se aplica en local), rangos (`>`, `>=`, `<`, `<=`, `BETWEEN`) sobre columnas de texto, número, fecha o booleano, `IS NULL` para el valor vacío, y negaciones de las anteriores (`NOT IN`). Filtros de una tabla importada hacia la tabla DirectQuery por una relación (semi-join): se calculan en local los valores de la clave y se empujan como `IN` sobre la clave foránea si caben en 1000; si no, no se empuja.
- Tope de 1 000 000 de filas por consulta a la fuente (`SELECT TOP (1000001)`; si llega la fila 1 000 001 se aborta con DQ020). Tope adicional de celdas y bytes (§5 límites).
- Sin caché persistente: cada actualización de visual consulta de nuevo. Dentro de una misma petición HTTP las consultas SQL idénticas (mismo texto y parámetros) se ejecutan una vez. `dq_cache_ttl_secs` (0..300, defecto 0 = sin caché) en `settings.json` permite compartir resultados entre visuales de la misma página; el TTL nunca se aplica a Importar. Cancelación: cerrar la petición (o `Cancelar` en la barra) cierra el socket TDS (reutilizar `pq_m::OutboundCancel`, ya usado por `crates/binam/src/ai.rs`, y `dax_eval::with_eval_interrupt`).
- El resto del DAX se evalúa en local sobre lo recuperado (medidas con CALCULATE, tablas calculadas sobre tablas importadas, etc.), con las restricciones de abajo.

Regla «segura para empujar» (decide si los filtros pueden ir al `WHERE`): empujar un filtro del contexto de filtros a SQL es correcto solo si ninguna expresión de la consulta puede ignorar o modificar ese filtro. Se empuja únicamente si, en el cierre transitivo de las medidas usadas, no aparece sobre columnas de esa tabla ninguna de: `ALL`, `ALLEXCEPT`, `ALLSELECTED`, `ALLNOBLANKROW`, `REMOVEFILTERS`, `KEEPFILTERS`, `CALCULATE`/`CALCULATETABLE` con argumentos de filtro sobre esa tabla, `TREATAS`, `USERELATIONSHIP`, `CROSSFILTER`, funciones de inteligencia de tiempo sobre su columna de fecha, `EARLIER`, ni `VALUES`/`DISTINCT`/`SELECTEDVALUE` usados fuera de una agregación directa. Si no se cumple, no se empuja ningún filtro de esa tabla: se recupera la tabla podada de columnas entera y se filtra en local (con el tope: si supera 1 000 000 de filas, DQ020). Esto es correcto pero puede fallar por tamaño; es el comportamiento honesto.

No entra (error, no aproximación):
- Funciones cuyo texto ya está medido: `TOPNSKIP` con tabla DirectQuery → el literal medido de `m10.rs`; `APPROXIMATEDISTINCTCOUNT` → ídem.
- Columnas calculadas y tablas calculadas **sobre** una tabla DirectQuery: no se pueden materializar (DQ030). Una columna calculada definida **en** una tabla DirectQuery tampoco (en Desktop las columnas calculadas de DirectQuery tienen restricciones, sin medir cuáles): DQ031.
- RLS sobre tablas DirectQuery: se evalúa en local sobre lo recuperado, sin empujar el filtro de rol a SQL; riesgo de seguridad por fuga de volumen (el tope aplica antes del rol): hasta medir, DQ032 «Los roles de seguridad no se admiten en tablas DirectQuery» (decisión del usuario, §6).
- Modelos compuestos con relaciones muchos-a-muchos entre «islas» (Importar con DirectQuery), `Dual` conmutado, DirectQuery sobre Analysis Services/Dataverse/Power BI, agregaciones de usuario, jerarquías padre-hijo (`PATH`), mostrar como, cálculos visuales sobre más de 1 000 000 de filas.
- Consultas con DQ sobre más de una fuente DirectQuery distinta en el mismo visual: DQ040 (cada tabla se consulta por separado; no se unen en SQL ni en el servidor).

Errores visibles (todos provisionales salvo los dos de `m10.rs`; cada uno aparece donde hoy aparece el error del visual, no como diálogo):
| Código | Texto |
|---|---|
| DQ010 | «La tabla «{t}» no se puede consultar en DirectQuery: su origen no es una tabla de SQL Server o usa pasos que Binam Data no traduce.» |
| DQ020 | «La consulta devolvió más de 1 000 000 de filas de «{t}». Filtra el visual o agrega los datos.» (Desktop tiene un texto propio para este límite: sin medir.) |
| DQ030 | «No se puede calcular «{x}»: depende de la tabla DirectQuery «{t}».» |
| DQ040 | «Este visual usa más de un origen DirectQuery.» |
| DQ050 | «Este visual necesita datos de «{t}» y las conexiones de red están desactivadas.» (con atajo a Seguridad; reutiliza el aviso de `docs/RED.md` §1) |
| DQ051 | «El origen «{origen}» no está aprobado en esta sesión.» |
| DQ052 | «Se requieren credenciales de SQL Server para «{origen}».» (reutiliza `Credentials.Required` de `lib_sql.rs`) |
| DQ060 | «La consulta superó el tiempo máximo de {n} s y se canceló.» |
| DQ070 | «Este proyecto tiene tablas DirectQuery. Confirma para permitir consultas a {origen}.» (flujo de confianza §4) |

Riesgos: (1) semántica: BLANK vs NULL, intercalación del servidor (SQL puede igualar mayúsculas/tildes que DAX ya distingue o al revés), precisión de `decimal`/`money` (el motor usa `f64`, `docs/HANDOFF.md` §8), fechas con zona; las comparaciones se hacen en local siempre que no se empujen, y los filtros empujados de texto solo con `COLLATE` implícita de la columna, con prueba que mide la diferencia (§5); (2) rendimiento y memoria: 1 M filas × 1024 columnas es inviable, de ahí los topes de celdas/bytes; (3) servidor único y de un hilo (`HANDOFF` §8): una consulta de 60 s bloquea la API; el diseño exige que la ejecución DirectQuery sea cancelable y que su tiempo máximo por defecto sea menor que el de M; (4) divergencia con Desktop en qué consultas fallan: el motor local acepta más DAX que Desktop (p. ej. cualquier función). Es una diferencia conocida: Desktop muestra errores en DirectQuery que Binam Data no reproducirá hasta medirlos.

### Nivel 3: plegado de agregaciones

Cuando la consulta del visual tiene la forma «agrupar por columnas de una sola tabla DirectQuery + medidas que son agregaciones simples», Binam Data envía `GROUP BY` y evita traer filas.

Entra (forma exacta, comprobada sobre el AST de `dax_parser` antes de ejecutar):
- Medidas que son exactamente `SUM(t[c])`, `COUNT(t[c])`, `COUNTROWS(t)`, `MIN`, `MAX`, `AVERAGE`, `DISTINCTCOUNT(t[c])` sobre columnas de la misma tabla DirectQuery, y combinaciones aritméticas/`DIVIDE` de ellas calculadas **en local** sobre las agregaciones traídas. Medidas referenciadas por otras medidas se expanden.
- Agrupación por columnas de la propia tabla (nivel 3a), o por columnas de tablas importadas relacionadas a la tabla DirectQuery (3b): `GROUP BY` de la clave foránea y re-agregación local tras unir con la dimensión; solo para `SUM`, `COUNT`, `COUNTROWS`, `MIN`, `MAX`; `AVERAGE` se traduce a `SUM` y `COUNT` por separado; `DISTINCTCOUNT` solo en 3a (no se puede re-agregar tras fusionar claves).
- Totales: una consulta extra sin `GROUP BY` (o con agrupación reducida para la matriz, como `App::query` ya hace con `sub(...)` en l.~800).
- Equivalencia DAX/SQL obligatoria: `SUM` de todo NULL → vacío (SQL devuelve NULL; igual); `COUNT(col)` cuenta no vacíos, `COUNTROWS` cuenta filas; `DISTINCTCOUNT` de DAX cuenta el vacío como un valor y `COUNT(DISTINCT col)` de SQL no lo cuenta: sumar 1 si hay NULL (consulta `MAX(CASE WHEN col IS NULL THEN 1 ELSE 0 END)`); filas con todas las medidas vacías se omiten como hace `Model::query` (comportamiento SUMMARIZECOLUMNS); orden y límite (`Query.limit`, `order`) se aplican en local después, nunca con `ORDER BY ... TOP` en SQL (para no divergir en intercalación).

No entra: `DISTINCTCOUNTNOBLANK`, `MEDIAN`, `PERCENTILE`, `STDEV`, `VAR` (SQL Server los tiene con semántica distinta), cualquier `CALCULATE`, medidas con iteradores (`SUMX`, `AVERAGEX`...: podrían plegarse pero sin medir cómo lo hace Desktop), inteligencia de tiempo, `ISINSCOPE`, formato dinámico, grupos de cálculo (se evalúan en local sobre el plegado solo si las medidas base son plegables; si no, no se pliega y se vuelve al nivel 2). Si una medida de la consulta no es plegable **toda la consulta** vuelve al nivel 2 (nunca una consulta mixta).

Error/aviso: no hay error propio; el nivel 3 es una optimización con respaldo en el nivel 2. El aviso solo existe cuando el nivel 2 también falla (DQ020). Un indicador «Plegado: sí/no» en el panel de rendimiento (consulta directa, ms) y una pestaña «Consulta enviada» en el analizador muestra el SQL con los parámetros sustituidos por `@p1…` (nunca los valores), para depurar.

Riesgos: resultados distintos al nivel 2 (se vigila con una prueba de equivalencia: cada caso se evalúa por nivel 2 y por nivel 3 contra el mismo servidor falso y se compara fila a fila); redondeo de `AVERAGE` entero (`AVG` de `int` en SQL Server es entero: castear a `float` en la expresión generada); desbordamiento de `SUM(int)` (castear a `decimal(38,0)` o `float`, decisión de implementación a medir).

## 2. Cambios por crate (ficheros y funciones que existen hoy)

Cada fila indica qué crear o tocar. «Nuevo» = fichero que no existe.

| Crate | Fichero | Cambio |
|---|---|---|
| `pq_m` | `src/lib_sql/wire.rs` | Añadir `pub(super) fn query_params(network, database, authentication, stmt: &str, params: &[SqlParam], limits: Limits, command_timeout) -> R<Table>` hermana de `query` (l.221): envía una solicitud RPC TDS (`sp_executesql` por su id de procedimiento fijo) con `stmt` y los parámetros tipados. `Limits {rows, cells, bytes}` sustituye a las constantes `MAX_ROWS=10_000`, `MAX_CELLS=250_000` de `wire/results.rs` y `MAX_RESPONSE=16 MiB` de `wire.rs` solo para esta ruta; `query` conserva sus límites actuales. |
| `pq_m` | `src/lib_sql/wire/rpc.rs` (nuevo) | Codificación de la solicitud RPC (tipos `nvarchar`, `bigint`, `float`, `decimal`, `datetime2`, `bit`, `nvarchar(max)` para texto largo, NULL) con la especificación pública de TDS; sin dependencias nuevas. |
| `pq_m` | `src/lib_sql/wire/results.rs` | Hacer `MAX_*` parámetros de `parse_results` (hoy constantes l.5-7). Sin cambiar el análisis de tipos. |
| `pq_m` | `src/lib_sql/dq.rs` (nuevo) | API pública: `DqSource {server, database, schema, object, columns}`, `DqRequest {columns, predicates: Vec<Pred>, group_by, aggregates, top}`, `build_select(&DqSource, &DqRequest) -> Result<(String, Vec<SqlParam>), DqError>` (identificadores validados y entre corchetes con `]` duplicado, igual que `identifier()` de `lib_sql.rs` l.260; valores solo como parámetros), `recognize_partition(m_text) -> Result<DqSource, DqError>` (reconoce solo la navegación y los pasos permitidos), `run(&DqSource, &DqRequest, &Limits) -> R<Table>` que reutiliza `Source::query`-equivalente (red, aprobación y credenciales). El SQL generado pasa también por `read_only()` (l.382) como defensa en profundidad. |
| `pq_m` | `src/lib_sql.rs` | `mod dq;` y reexportar `dq::*`; hacer `Source` utilizable por `dq` (hoy privado) con un constructor `Source::from_dq`. `Source::query` (l.74) sirve de guía: la misma autorización antes del socket. |
| `pq_m` | `src/lib.rs` | Exportar los tipos de `dq` (`pub use lib_sql::dq::{...}`). |
| `dax_eval` | `src/dq.rs` (nuevo) | Análisis puro, sin red: `needs(&Model, &Query, dq_tables: &HashSet<String>) -> Result<Needs, DqErr>` (columnas por tabla, cierre transitivo de medidas vía `Model::measures` y relaciones `Model::rels`), `push_safe(&Model, &Query, table) -> bool` (regla de §1 nivel 2), `fold_shape(&Model, &Query, table) -> Option<FoldPlan>` (nivel 3), `DqErr` con los códigos DQ030/DQ040 y los literales medidos de `m10.rs`. |
| `dax_eval` | `src/lib.rs` | `mod dq;` + `pub use dq::*;` y un método `Model::with_partial_tables(&self, tables: Vec<(String, Vec<(String, Vec<Value>)>)>) -> Model` (copia el modelo sustituyendo datos de las tablas DirectQuery recuperadas; las importadas se comparten, no se clonan, para no copiar millones de celdas). Hoy solo hay `Model::set_table` (api.rs l.107, in-place, sin dedup de memoria). |
| `dax_eval` | `src/api.rs` | Sin cambios de comportamiento en `Model::query`; las pruebas nuevas usan `with_partial_tables`. |
| `binam/src` | `dq.rs` (nuevo) | Orquestador: `DqRuntime { tables: BTreeMap<String, DqSource>, cache: HashMap<String,(Instant,Table)>, ttl }`; `fn query(&self, app_model: &Model, q: &Query, cancel: &OutboundCancel) -> Result<QueryResult, DqError>`: llama a `dax_eval::needs`, `push_safe`, `fold_shape`, `pq_m::build_select`, `pq_m::run`, construye el modelo temporal y llama a `Model::query`. |
| `binam/src` | `lib.rs` | Campo `dq: DqRuntime` en `App`; en `query()` (l.764) tras construir `q`, si `q` toca una tabla DirectQuery, desviar a `dq.query` en vez de `model.query`; en `refresh_all()` (l.946) y `load_query()` (l.923) omitir las DirectQuery (hoy lo hace `self.load[...].status == "skipped"`: sustituir por estado nuevo `"directquery"` que **no** es error); `ok(...)` de `/api/query` devuelve `dq: {ms, rows, folded, sql_count}` para el analizador. `/api/dax` (run_dax) con tabla DirectQuery: DQ030 hasta que haya nivel 2 completo para DAX. |
| `binam/src` | `serve.rs` | Rutas `GET /api/dq/status`, `POST /api/dq/confirm` (confirmación §4), `POST /api/dq/cancel`; el `with_sql_credentials(crate::network_credentials::read_sql, ...)` de l.110 ya envuelve las rutas: confirmar que `/api/query` queda dentro de ese ámbito. |
| `binam/src` | `trust.rs` | Hoy **no** reconoce `Sql.Database`/`Sql.Databases` (solo `WEB_FUNCS`, `ODBC_FUNCS`, `PATH_FUNCS`, `SCRIPT_FUNCS`, `INDIRECT_FUNCS`, l.15-22): añadir `SQL_FUNCS` y una entrada `directquery: [{table, origin}]` en `pending()` (l.522) con mensaje DQ070 y `executes_code=false`. Aplica también a las tablas Importar con SQL (mejora de la regla general, hoy solo cubierta por la política de red en tiempo de ejecución). |
| `binam/src` | `pbip.rs`, `pbix.rs` | Dejar de tratar `mode: directQuery` como «remoto vacío» (l.287/262): pasar el modo y la partición a `App` (`self.meta["storage"][tabla] = {mode, source_m}`) y marcar la tabla `directquery` en `self.load`. Las tablas de tipo `entity`/otros orígenes siguen «skipped». |
| `binam/web` | `getdata.js` | Activar los radios de «Modo de conectividad» (l.378); al elegir DirectQuery el código M se emite igual y se marca `storage:"directQuery"` en la consulta (campo nuevo en `queries[]`). Con el nivel 1 solo, aviso «se importará». |
| `binam/web` | `model.js` / panel de propiedades (confirmar nombre al implementar) | Distintivo de modo en la cabecera de tabla y campo «Modo de almacenamiento». |
| `binam/web` | `chrome.js` (l.26, l.196-198) | Página DirectQuery de Opciones: casilla «Tratar SAP HANA como origen relacional» guardada; la nota «Binam Data no ejecuta consultas DirectQuery en vivo.» pasa a ser condicional por nivel. |
| `binam/web` | `ribbon3.js` (l.24, l.44) | `Consulta directa` = suma de `dq.ms` de las respuestas; `Consulta DAX` los ms restantes. |
| `binam/web` | `pq.js`, `formats_extra.js` | `pq.js` conserva `storage` al editar consultas; `formats_extra.js` ya acepta `mode: "DirectQuery"` en `.pbids` (l.39-53): propagarlo como `storage`. |
| `pbi_formats` | `src/datamodel/model_read.rs`, `src/pbix_write.rs` | La anotación `OpenBI.Schema` (`SCHEMA_ANNOTATION`) lleva `storage` por tabla; el escritor no escribe datos de una tabla DirectQuery (columnas con 0 filas) y el lector los devuelve con modo. Medir antes que Desktop abra un `.pbix` Binam Data con una tabla DirectQuery (§6, M-DQ4). |
| `pbi_formats` | `src/tom.rs` | Solo si la medición muestra propiedades del modelo no representadas; hoy no maneja particiones. |
| `binam-data-convert` (`ext/dashcraft/crates/binam-convert`) | `src/import.rs` (~l.280-294), `src/export.rs` (~l.120-140) | Importar: quitar `OBC103` para SQL Server DirectQuery reconocible y emitir `meta.storage[t]`; mantenerlo para entidad/Direct Lake. Exportar: `Partition { mode: PartitionMode::DirectQuery, source: PartitionSource::M {...}, ..}` cuando `meta.storage[t]` es DirectQuery (hoy `Partition::default()` no pone modo). El modelo `pbi_model::semantic::Partition.mode` ya existe (`ext/dashcraft/crates/pbi-model/src/semantic/table.rs` l.466-469) y `PartitionMode::DirectQuery` también; `TableKind::Remote` agrupa DirectQuery y Direct Lake (l.17-106). |
| `.pbix` propio | ver `pbi_formats` | Nada de DirectQuery se afirma sobre `.pbix` de Desktop (decisión 1 de `docs/PLAN-PARIDAD.md`: flujo asistido). |
| `oracle/verify_native.ps1` | | Añadir suites `dq_*` al final (tarea T9). |

## 3. Flujo de una consulta de visual (referencia para quien implemente)

1. `POST /api/query` llega a `App::query`. Se construye `Query` como hoy.
2. `dq.is_involved(q)`: alguna tabla de groups/filters/medidas (cierre transitivo) está en `dq.tables`. Si no, ruta actual sin cambios (los resultados de Importar deben ser idénticos byte a byte; prueba de regresión).
3. `dax_eval::fold_shape` → si hay plan, nivel 3: un `SELECT cols, agg... GROUP BY cols` (más totales) y construcción de las filas del visual en local. Si no, nivel 2.
4. Nivel 2: `dax_eval::needs` da columnas por tabla; `push_safe` decide predicados; `pq_m::build_select` genera una sentencia por tabla DirectQuery; cada una pasa por la política de red, la aprobación de origen, las credenciales del almacén, el tope de filas y de tiempo.
5. `Model::with_partial_tables` + `Model::query(&q)`. El modelo temporal se descarta al volver (no se guarda en `App`).
6. Errores: cada fallo devuelve `{ok:false, error: «DQnnn …»}` con el texto de §1; ninguna ruta devuelve datos parciales.

## 4. Seguridad

1. **Solo SQL generado por Binam Data.** El texto SQL se construye con `pq_m::build_select` a partir de: (a) identificadores (esquema, objeto, columna) que provienen de la partición/TMDL y se validan contra el catálogo de columnas conocido del modelo (una columna que no esté en el modelo no se genera) y contra una lista permitida de caracteres/longitud (≤128, sin NUL, sin saltos de línea), y se escapan entre corchetes duplicando `]`; (b) valores solo como parámetros RPC, nunca concatenados; (c) palabras clave y operadores de una lista cerrada (`SELECT`, `TOP`, `FROM`, `WHERE`, `AND`, `IN`, `IS NULL`, `GROUP BY`, `COUNT`, `SUM`, `MIN`, `MAX`, `AVG`, `CAST`, `CASE`, comparadores). Ninguna cadena de usuario (filtros de visual, nombres de campo recibidos por la API, DAX) llega al texto SQL.
2. **Solo SELECT.** El generador no tiene rama que emita otra cosa; el resultado se verifica con `read_only()` (l.382 de `lib_sql.rs`) y una prueba de propiedad (nombres hostiles: `]; DROP TABLE x;--`, comillas, unicode, NUL) comprueba que la sentencia generada es una sola SELECT con los identificadores íntegros. El `Query` de tipo nativo del usuario (`Query=`/`Value.NativeQuery`) no es DirectQuery y no se admite (DQ010). Recordatorio de `notes/43`: el filtro es conservador; la garantía de solo lectura real exige un principal de SQL Server con permisos limitados.
3. **Red.** Cada consulta pasa por `NetworkPolicy` (interruptor, `BINAM_NO_NETWORK=1`, aprobación de origen `tds://host:puerto` por sesión, IP privadas con confirmación extra, dirección ya validada). Sin aprobación no se abre socket (DQ050/DQ051). Las credenciales vienen solo del almacén (`network_credentials::read_sql`, `with_sql_credentials`); `Windows` usa `AuthenticationKind="Windows"` como hoy; nada se escribe en el proyecto.
4. **Sin ejecución al abrir.** Abrir un `.pbip`/`.pbix`/`.binam` con tablas DirectQuery no ejecuta nada: ni consultas, ni resolución DNS, ni descubrimiento de esquema (las columnas vienen del TMDL). Los visuales de esas tablas muestran un estado «DirectQuery: pendiente de confirmar» (DQ070) hasta que el usuario confirme los orígenes, con el mismo patrón que `trust.rs::pending` (`status: "pending_confirmation"`, lista `directquery`, `confirmed` por orígenes exactos, consistente con `external_paths`). La confirmación es de sesión y por origen; no enciende el interruptor de red (que sigue siendo el del usuario) ni aprueba el origen (lo hace `NetworkPolicy`). Mensaje: «El proyecto consulta {origen} en vivo cada vez que se actualiza un visual. No se ha enviado ninguna consulta; confirma para permitirlo.»
5. **Límites.** Filas 1 000 000 (propuesta de Desktop; sin medir); celdas por consulta 20 M y bytes 256 MiB (decisión del usuario, §6; `RED.md` §5 fija 256 MiB por respuesta de red); columnas 1024; conexión/TLS/LOGIN7 30 s (como hoy); consulta 30 s por defecto (menor que los 60 s de M por el servidor monohilo), configurable 5..300 s; concurrencia: una consulta DirectQuery a la vez por origen; reintentos: ninguno; plan de cancelación en el cierre de la petición.
6. **Registros y UI.** Nada de SQL con valores, ni credenciales, ni texto devuelto por el servidor en registros, errores o `Consulta enviada` (se muestran `@p1…`). Los errores del servidor se sustituyen por mensajes locales como ya hace `notes/43`.
7. **Datos hacia la IA.** Una tabla DirectQuery nunca se envía al asistente (`docs/AI.md`): el contexto de esquema sí (nombres), los resultados DAX solo en el nivel `aggregates` ya existente y con el aviso de «datos salen del equipo»; `binam_ai` no recibe filas de una tabla DirectQuery en ningún nivel (decisión del usuario, §6).
8. **Privacidad.** Documentar en `PRIVACY_ES.md`/`PRIVACY.md` y `GUIA-USUARIO.md` (cambio ya previsto por `RED.md` §7): DirectQuery consulta la fuente cada vez; los datos no se guardan en disco más allá del `.pbix`/`.pbip`, que no los contiene.

## 5. Plan de pruebas herméticas

Base: el servidor TDS falso de `crates/pq_m/src/lib_sql/wire/tests.rs` (`sql_fixture`, l.67: reejecuta el binario con `BINAM_SQL_FIXTURE=1` para quitar `BINAM_NO_NETWORK`, bind a `127.0.0.1:0`, `tds://<addr>` aprobado, PRELOGIN/TLS/LOGIN7/consulta con `rcgen`). Extender (tarea T2) para: reconocer una solicitud RPC `sp_executesql` y registrar `(stmt, params)` recibidos, y devolver conjuntos de resultados configurables (hasta 1 000 001 filas generadas por streaming, sin construir el conjunto en memoria).

Pruebas (cada una con el comando y los umbrales en el commit que la añade; ninguna toca internet):
- `pq_m` (generador, sin red): `build_select` produce el SQL esperado para cada forma; identificadores hostiles (corchetes, comillas, `--`, `;`, NUL, unicode, 129 caracteres) se escapan o se rechazan; ningún valor aparece en el texto (propiedad: para valores aleatorios el texto es idéntico); `read_only` acepta la salida; `recognize_partition` acepta los pasos permitidos y rechaza `Query=`, `Value.NativeQuery`, `Table.SelectRows` con funciones arbitrarias, `Web.Contents`, etc.
- `pq_m` (wire, servidor falso): RPC con cada tipo de parámetro (los valores llegan intactos, el texto de la sentencia no los contiene); tope de 1 000 000 filas: con 1 000 000 pasa, con 1 000 001 falla con DQ020 y el socket se cierra; límites de celdas y bytes; tiempo máximo (servidor que no responde) cancela y cierra; red apagada y origen sin aprobar: cero conexiones (como en `notes/43`); cancelación a mitad de respuesta cierra el socket.
- `dax_eval`: `needs` poda (una medida `SUM(t[a])` con grupo `t[b]` pide exactamente `a`,`b`), dependencias transitivas de medidas, relaciones (columna de clave incluida), `push_safe` verdadero/falso para cada función de la lista de §1, `fold_shape` acepta/rechaza las formas de §1 nivel 3; equivalencia numérica: para un conjunto de modelos de `crates/binam/tests/model_*.rs`, nivel 2 con tabla recuperada completa == `Model::query` sobre la tabla materializada (la tabla DirectQuery se ejecuta con el servidor falso respondiendo el mismo contenido).
- `binam` (API): `/api/query` sobre un proyecto con una tabla DirectQuery y servidor falso: sin confirmar → DQ070 y cero conexiones; confirmado pero red apagada → DQ050; origen sin aprobar → DQ051; sin credenciales → DQ052; correcto → filas iguales a las del mismo modelo importado; el servidor falso recibe exactamente las columnas necesarias y el `WHERE` esperado; filtros no empujables → la sentencia no lleva `WHERE`; `/api/query` de tablas Importar sin cambios (regresión byte a byte); TTL: dos peticiones seguidas con TTL 0 → 2 consultas, con TTL 60 → 1; cancelación.
- Formatos: ida y vuelta TMDL → proyecto → TMDL conserva `mode: directQuery`; `.pbip` y `.pbix` propio con una tabla DirectQuery; `.pbids` con `mode: "DirectQuery"`; apertura no ejecuta nada (el servidor falso cuenta 0 conexiones al abrir).
- Web (Playwright, `crates/binam/tests/ui_directquery.mjs`, estilo de `ui_options_script.mjs`): radios activos, aviso de nivel 1, distintivo, propiedad de tabla, página de opciones, confirmación de §4, error DQ0xx en un visual, analizador con «Consulta directa» > 0.
- Ratchets: `connectors` y `odbc` de `pq_m` no pueden subir; las suites nuevas se añaden a `oracle/verify_native.ps1`.

No se puede comprobar sin un SQL Server real: interoperabilidad de tipos (`decimal`, `money`, `datetime2`, `varchar` con intercalación no UTF-8, `sql_variant`, `geography`), precisión de `AVG`/`SUM` por tipo, intercalación y comparación de texto (insensible a mayúsculas/tildes según la columna), plan de ejecución y tiempos reales, cancelación con una consulta larga en el servidor, `ApplicationIntent`/Azure SQL, cifrado TDS 8, Kerberos/NTLM (pendiente de `notes/43`), permisos de lectura limitados. Estas son pruebas manuales del usuario con su propio servidor (no se ejecutan en CI).

## 6. Qué medir en Desktop y qué decide el usuario

Medir (solo Desktop 2.160, un agente a la vez con la pantalla, sobre copias; nunca conectar a servidores reales; clean-room: se registran valores observados, nunca código de Microsoft):

| ID | Qué | Cómo (sin servidor real) |
|---|---|---|
| M-DQ1 | Forma guardada de una tabla DirectQuery en TMDL/PBIR y BIM: `mode`, tipo de fuente de la partición, anotaciones, `queryGroup`, propiedades de modelo | Escribir a mano un TMDL con `partition p = m` + `mode: directQuery` y M `Sql.Database("dq-medicion.invalid","bd")` (nombre `.invalid` reservado por RFC 6761: nunca resuelve), abrirlo como `.pbip`, guardarlo desde Desktop sobre una **copia** y diffear. Si Desktop se niega a abrirlo, probar BIM. Anotar el texto de error. |
| M-DQ2 | Mensaje de Desktop al exceder 1 000 000 de filas | No medible sin datos; buscar si hay alguna `.pbix` de DirectQuery en `corpus/` o `private/`. Si no, «sin medir»: se mantiene DQ020 provisional. |
| M-DQ3 | Aviso tras pulsar «Siguiente» con DirectQuery (hoy sin medir, `notes/46` §4) y lo que cambia en «Transformar datos»/vista de modelo (distintivo, propiedad «Modo de almacenamiento», opciones Dual/Importar/DirectQuery) | Servidor falso local de Binam Data en loopback que responde lo mínimo (reutilizar el de `wire/tests.rs` en un binario auxiliar en `D:\obi-build\dqdesign\`), con «Usar conexión cifrada» desmarcada o con certificado del `rcgen`; se mide solo la interfaz de Desktop contra nuestro servidor, no contra uno real. |
| M-DQ4 | Si Desktop abre un `.pbix` escrito por Binam Data con tabla DirectQuery (`notes/37` D4: el escritor ya abre con datos) | Variante del escritor con `mode` DirectQuery, copia temporal, sin guardar. Depende de T1. |
| M-DQ5 | SQL que Desktop envía por un visual (columnas, `WHERE`, `GROUP BY`, `TOP`, parámetros) y número de consultas por visual | Opcional y solo contra el servidor falso de M-DQ3 registrando los lotes recibidos. Si el usuario no lo autoriza, el SQL de Binam Data es propio y no se afirma equivalente. |
| M-DQ6 | Restricciones de DAX en DirectQuery (columnas calculadas, tablas calculadas, RLS, funciones no admitidas) | Con el modelo de M-DQ1 y el servidor falso: crear cada objeto y anotar el mensaje literal. Si no se puede, se queda DQ030..DQ032 provisional y se documenta «sin medir». |
| M-DQ7 | Comportamiento de actualización: actualizar visual vs. actualizar todo; tiempo máximo por defecto | Registrar con el servidor falso (retraso configurable). |

Decisiones del usuario (bloquean o cambian el alcance):
1. ¿Se implementa el nivel 2 sin haber medido M-DQ2/M-DQ6 (mensajes provisionales DQ0xx)? Recomendación: sí, con los textos marcados «provisional» y una nota en `PARITY.md` por cada uno hasta medir.
2. RLS en tablas DirectQuery: bloquear (DQ032) o aplicar solo en local. Recomendado: bloquear.
3. Límites propios: 1 000 000 filas (propuesta Desktop), 20 M celdas, 256 MiB, 30 s; ¿aceptables?
4. TTL por defecto 0 (sin caché): ¿se permite configurarlo hasta 300 s?
5. ¿Autoriza medir con el servidor falso local (M-DQ3, M-DQ5)? Es la única forma de ver el aviso post-«Siguiente» sin servidor real.
6. Nivel 3 (plegado): ¿se entrega o se deja tras el nivel 2? Recomendado: después.
7. `trust.rs` flagueando también las tablas Importar con `Sql.Database`: ¿cambio general o solo DirectQuery? Recomendado: general (cierra un hueco hoy cubierto solo por la política de red).
8. Credenciales y `AuthenticationKind="Windows"`: ¿una tabla DirectQuery con Windows exige SSPI en cada visual? El coste de Kerberos por consulta puede ser alto; sin medir.
9. Asistente IA: confirmar que nunca recibe filas de DirectQuery (§4.7).

## 7. Reparto en tareas independientes

Orden: T0 y T1 primero y en paralelo; T2, T3 y T4 en paralelo cuando T1 fije el contrato JSON de §2 (`meta.storage`); T5 después de T2-T4; T6 empieza con T1 (nivel 1) y termina con T5; T7 tras T5 y T6; T8 al final. Ninguna tarea edita ficheros de otra; los ficheros compartidos de hoy (p. ej. `crates/binam/src/lib.rs`, `crates/binam/web/chrome.js`, `pq.js`, `index.html`, `PARITY.md`, `oracle/verify_native.ps1`) están marcados como **modificados sin comitear** por otros agentes en el árbol actual: antes de empezar cada tarea, comprobar `git status` y trabajar solo si su fichero no tiene cambios de otro agente, o coordinar con el coordinador. Commits pequeños con tests, `git add` por rutas, compilar con `CARGO_TARGET_DIR=D:\obi-build\<agente>`.

| Tarea | Agente sugerido | Depende de | Ficheros exclusivos | Entrega y criterio de hecho |
|---|---|---|---|---|
| T0 Medición Desktop (M-DQ1..M-DQ7) | Claude (único con pantalla) | decisión 5 | `notes/47-medicion-directquery.md`, `oracle/dq_*.ps1` | Nota con valores literales y capturas descritas, lista «sin medir». Un solo agente a la vez con la pantalla. |
| T1 Nivel 1 formatos y contrato | Codex | — | `ext/dashcraft/crates/binam-convert/src/import.rs`, `ext/dashcraft/crates/binam-convert/src/export.rs`, `crates/binam/src/pbip.rs`, `crates/binam/src/pbix.rs`, `crates/pbi_formats/src/datamodel/model_read.rs`, `crates/pbi_formats/src/pbix_write.rs`, `crates/binam/tests/dq_formats.rs` (nuevo) | `mode` DirectQuery ida y vuelta en TMDL/BIM/`.pbip`/`.pbix` propio; `meta.storage[t]` y estado `directquery` en `load`; sin OBC103 para SQL Server DirectQuery. |
| T2 Cable TDS con parámetros y límites | Claude (sonnet) | — | `crates/pq_m/src/lib_sql/wire.rs`, `crates/pq_m/src/lib_sql/wire/rpc.rs` (nuevo), `crates/pq_m/src/lib_sql/wire/results.rs`, `crates/pq_m/src/lib_sql/wire/dq_tests.rs` (nuevo, con `mod dq_tests;` en `wire.rs`) | `query_params` y `Limits`, servidor falso registra `(stmt, params)`, pruebas de tope y cancelación. `wire/tests.rs` no se toca (si hace falta, se copian helpers a `dq_tests.rs`). |
| T3 Generador SQL y reconocedor | Codex | firma de `query_params` de §2 (puede trabajar con un `trait` y un ejecutor falso hasta que T2 integre) | `crates/pq_m/src/lib_sql/dq.rs` (nuevo), `crates/pq_m/src/lib_sql.rs`, `crates/pq_m/src/lib.rs`, `crates/pq_m/tests/dq_sql.rs` (nuevo) | `build_select`, `recognize_partition`, `run`, pruebas de propiedad de identificadores. |
| T4 Análisis DAX para DirectQuery | Devin | — | `crates/dax_eval/src/dq.rs` (nuevo), `crates/dax_eval/src/lib.rs` (solo `mod dq;`, `pub use` y `with_partial_tables`), `crates/dax_eval/tests/dq.rs` (nuevo) | `needs`, `push_safe`, `fold_shape`, `with_partial_tables`; equivalencia nivel 2 vs. tabla completa sobre los modelos de `crates/binam/tests/model_*.rs` (solo lectura). |
| T5 Orquestación y API | Claude | T2, T3, T4 | `crates/binam/src/dq.rs` (nuevo), `crates/binam/src/lib.rs`, `crates/binam/src/serve.rs`, `crates/binam/src/trust.rs`, `crates/binam/tests/dq_api.rs` (nuevo) | Flujo de §3, errores de §1, confirmación y regresión de Importar. `lib.rs` es hot spot: la tarea tiene el fichero en exclusiva mientras dure y no se mezcla con T1 (que no lo toca). |
| T6 Interfaz | Grok (si recupera cuota) o Codex | T1 (nivel 1), T5 (nivel 2) | `crates/binam/web/getdata.js`, `crates/binam/web/model.js`, `crates/binam/web/ribbon3.js`, `crates/binam/web/chrome.js`, `crates/binam/web/pq.js`, `crates/binam/web/formats_extra.js`, `crates/binam/web/index.html`, `crates/binam/tests/ui_directquery.mjs` (nuevo) | Radios, distintivo, propiedades, opciones, confirmación, analizador. Cuidado con los cambios sin comitear de `chrome.js`, `pq.js`, `index.html` (otros agentes). `js_dups.mjs` debe seguir en verde. |
| T7 Plegado de agregaciones (nivel 3) | Claude (o Devin) | T4 estable, T5 | `crates/dax_eval/src/dq_fold.rs` (nuevo), `crates/binam/src/dq_fold.rs` (nuevo), `crates/pq_m/src/lib_sql/dq_fold.rs` (nuevo), y tests propios | Equivalencia fila a fila contra el nivel 2 para cada forma; aviso de «Plegado» en el analizador. No toca los ficheros de T2..T6 salvo una línea `mod` por crate coordinada con su dueño. |
| T8 Verificación y documentación | Claude | T0..T7 | `oracle/verify_native.ps1`, `PARITY.md`, `CHANGELOG.md`, `docs/GUIA-USUARIO.md`, `docs/DIRECTQUERY.md` (estado), `PRIVACY_ES.md`, `PRIVACY.md` | Suites `dq_*` en `verify_native`, filas de `PARITY.md` con los textos provisionales marcados, cambios de privacidad de §4.8. |

Grok no tiene cuota hoy (`docs/HANDOFF.md` §3): T6 queda para Codex mientras tanto. Ninguna tarea publica en GitHub ni toca `corpus/` o `private/`.

## 8. Riesgos transversales

- El mayor: prometer paridad que no existe. La interfaz de nivel 1 y los mensajes provisionales deben decirlo; una tabla DirectQuery en Binam Data es «recuperación en vivo con topes», no el motor de Desktop.
- `App::query` es una función enorme y compartida (lib.rs); el desvío a DirectQuery debe ser una única bifurcación al principio, para no tocar matriz/cálculos visuales/mostrar como.
- El servidor es monohilo: sin cancelación robusta, una consulta DirectQuery bloquea la API entera; T5 no se da por terminada sin la prueba de cancelación.
- Cada nivel nuevo aumenta lo que hay que mantener sin SQL Server real en CI; la fidelidad semántica (intercalación, tipos) solo se comprueba a mano.
