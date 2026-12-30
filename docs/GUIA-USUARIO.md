# Binam Data: guía de usuario

Guía revisada el 26 de diciembre de 2026 para la versión 0.1.0, en preparación. Los apartados de tema, tablas sugeridas, tablas relacionadas y confirmaciones tienen capturas en el tutorial hechas con la aplicación; el resto de pasos nuevos se comprobó por lectura del código.

Para empezar con datos de ejemplo, sigue el [tutorial ilustrado Cómo se usa Binam Data](tutorial/README.md).

## 1. Qué es Binam Data

Binam Data es una aplicación de código abierto para preparar datos y crear informes. Incluye gráficos, un modelo de datos con relaciones y medidas DAX, y un editor de Binam Queries. Las comparaciones de compatibilidad están en `PARITY.md`.

- Es una aplicación local: un servidor HTTP en `127.0.0.1` y una ventana (WebView2) o el navegador. La aplicación de escritorio usa un puerto dinámico; el servidor de línea de comandos usa `127.0.0.1:8787` por defecto. Sin telemetría ni cuentas (`PRIVACY_ES.md`).
- La actualización programada se ejecuta en tu equipo. La aplicación carece de publicación en la nube y espacios de trabajo compartidos.
- Es independiente y no está afiliado a Microsoft (`TRADEMARKS.md`).

## 2. Instalación

Los paquetes publicados, cuando los haya, se describen en la sección de descargas del [README](../README.md). Si no hay un paquete disponible, compila el programa (ver «Sin instalador», `README.md` y `docs/DESARROLLO.md`).

Con instaladores compilados:

| Opción | Qué es | Notas |
|---|---|---|
| `BinamData-Setup.exe` | Instalador «Solo para mí» (sin administrador) o «Para todos los usuarios (requiere administrador)» | Instala en `%LOCALAPPDATA%\Programs\Binam Data` o en `%ProgramFiles%\Binam Data`, según el ámbito. Crea accesos en Menú Inicio y Escritorio, asocia `.binam` e incluye desinstalador (pregunta si borrar `%APPDATA%\Binam Data` y `%LOCALAPPDATA%\Binam Data`; tus proyectos no se borran). |
| `BinamData-portable.exe` | Un solo archivo | Desempaqueta el programa y `WebView2Loader.dll` en una carpeta temporal, lo ejecuta y la borra al salir (la prueba `installer/test_portable.ps1` comprueba que no deja carpetas en `%TEMP%`). El primer arranque tarda unos 3 s más (`docs/DESKTOP.md`; medida del autor, no reproducida aquí). |

Requisitos y avisos:
- Windows 10/11 con WebView2 (viene con el sistema). La app de escritorio es solo Windows.
- Los ejecutables **no están firmados**: SmartScreen puede avisar. Compara el hash con `SHA256SUMS.txt`.
- Sin instalador: `cargo run --release -p binam --bin binam` abre el servidor (opciones `--host`, `--port`, `--open proyecto`, `--empty`) y se usa desde el navegador, con las limitaciones del navegador (sin diálogos nativos; Abrir/Guardar usan selector de archivo y descarga). También hay `binam.ps1` (Docker).

## 3. Primer uso, paso a paso

1. **Arrancar.** La primera vez aparece un aviso de privacidad. Si no abres nada, se carga el modelo de ejemplo (el servidor solo arranca vacío con `--empty`).
2. **Datos de ejemplo.** **Archivo > Cargar ejemplo** (también en Obtener datos > «Datos de ejemplo», categoría «Otro»): carga el modelo de ventas propio de Binam Data (el README original lo describe con 4.200 filas y 9 medidas, incluida inteligencia de tiempo; no recontado hoy).
3. **Abrir un proyecto Binam Data.** Archivo > Abrir…, o arrastrar el archivo sobre la ventana. Acepta `.binam`, `.binam.json`, `.openbi`, `.openbi.json`, `.json` (proyecto) y `.csv/.tsv/.txt` (tabla).
4. **Importar datos** (Inicio > Obtener datos). La ventana imita la de Desktop 2.159 (`notes/27`). Orígenes que funcionan:
   - Texto o CSV, JSON, XML, Libro de Excel (`.xlsx`/`.xlsm`; `.xls` 97-2003 también), Parquet, carpeta (con «Combinar»), página/tabla HTML local, tabla en blanco, consulta en blanco, SQLite y ODBC locales (cadena de conexión o DSN, SQL opcional de solo lectura).
   - Excel y CSV abren «Elegir datos» / vista previa; después «Cargar» o, en el desplegable del botón, «Transformar datos» (abre Binam Queries).
   - En Excel, la carpeta **Tablas sugeridas** ofrece los bloques de datos hallados dentro de las hojas. En SQL Server y SQLite, **Seleccionar tablas relacionadas** marca, un salto por pulsación, las tablas unidas por claves foráneas.
   - SQL Server tiene ficha operativa (Importar o DirectQuery; ver «DirectQuery», probado solo con un servidor falso, sin SQL Server real). También tienen ficha operativa las bases guiadas por ODBC (ver más abajo), ODBC, «Página web» y OData. Orígenes como Dataverse, SharePoint o Azure muestran su ficha con el aviso «No disponible en Binam Data».
   - Detección por extensión y contenido: un `.ods` o PDF recibe un mensaje claro (ver tabla de formatos).
5. **Abrir un `.pbip`.** Archivo > «Abrir proyecto de informe…»: pide la ruta de un `.pbip`, una carpeta de proyecto, una carpeta TMDL o un `model.bim`. Se importan modelo, medidas, relaciones, consultas M y el primer informe PBIR (visuales, posiciones, campos, filtros básicos, formato básico, marcadores, interacciones, tema). Lo que no se sabe representar se informa como diagnóstico (`OBCxxx`) y se conserva para reescribirlo. **Seguridad:** ejecuta las consultas M del proyecto (ver sección 8).
6. **Modelo.** Vista Modelo: relaciones (arrastrar; propiedades con cardinalidad, dirección de filtro, activa/inactiva), marcar tabla de fechas, jerarquías, orden por columna, carpetas, sinónimos, categoría de datos, roles y «Ver como». Las consultas `INFO.ROLES`, `INFO.TABLEPERMISSIONS`, `INFO.COLUMNPERMISSIONS` e `INFO.ROLEMEMBERSHIPS` exponen metadatos de roles. Al guardar `.pbix` o `.pbit`, si un rol tiene miembros, Binam Data no escribe el archivo para evitar perder ese dato. Comprobado por el código y las suites `ui_model`, `ui_hier`, `ui_sortagg`, `ui_roles`, `ui_meta`, etc.; los detalles no se han comprobado aquí a mano.
7. **Medidas y columnas.** Modelado > Nueva medida / columna / tabla / Medida rápida / Parámetro nuevo / Grupo de cálculo. Barra de fórmulas DAX con autocompletado, ayuda de firma y validación inmediata. También hay vista de consulta DAX (DEFINE/EVALUATE) con F5 o Ctrl+Intro.
8. **Visuales.** Arrastra campos desde el panel Datos al lienzo o a los pozos; la galería de Visualizaciones cambia el tipo. Hay tarjeta, tabla, matriz (con subtotales, cálculos visuales y minigráficos), barras/columnas/apiladas/100 %, líneas, áreas, combinados, cintas, cascada, embudo, dispersión, circular, anillo, treemap, medidor, KPI, mapas (con diccionario embebido de ubicaciones, sin internet), segmentador, cuadro de texto, formas, imagen, botones. Algunos visuales de IA (elementos influyentes, esquema jerárquico, narrativa) son implementaciones propias locales, no los de Desktop. El panel Formato sigue el orden medido en Desktop 2.159 para los tipos de `notes/32`; los mapas de burbujas y de relleno no se pudieron medir.
9. **Binam Queries.** Pestaña «Binam Queries»: editor M, pasos aplicados, vista previa, transformaciones de cinta, diálogos (Agrupar, Dividir, Combinar, Anexar, Dinamizar, Columna personalizada con validación en vivo por el motor M…), parámetros. Cargar al modelo y Actualizar. Los diálogos con datos reales se midieron en Desktop solo para una parte (ver `PARITY.md`).
10. **Tema de la interfaz.** El botón **Tema** de la barra de título ofrece **Claro**, **Oscuro** y **Valor predeterminado del sistema**. El informe conserva sus colores, también al imprimir.
11. **Opciones.** Los cambios se aplican al pulsar **Aceptar**; **Cancelar**, Esc o la × los descartan.
12. **Cambios sin guardar.** **Informe en blanco**, **Cargar ejemplo** y **Cerrar informe** preguntan si quieres guardar, descartar o cancelar.
13. **Guardar y exportar.**
    - Guardar / Guardar como: `.binam` en escritorio y navegador. Se reabre.
    - Guardar como PBIP…: crea `.pbip`, `.SemanticModel` (TMDL) y `.Report` (PBIR). No sobrescribe y **no incluye datos**.
    - Exportar modelo: BIM o TMDL. «Exportar datos», en el menú «…» del visual, descarga un CSV. Para `.xlsx` y datos «subyacentes» (aproximados) usa **Archivo > Extensiones de BinamData > Datos de un objeto visual (.xlsx, datos subyacentes)…**. Ese menú ofrece además PNG de la página actual o de todas las páginas, `.pptx` (una imagen por página; no probado en PowerPoint), PDF por impresión (Ctrl+P, «Guardar como PDF» de WebView2).
    - Guardar como `.pbix` (con datos) y `.pbit` (plantilla, sin datos). Binam Data abre los `.pbix` que él mismo guarda y los guardados por Desktop (ver «Abrir un .pbix creado por Desktop» más abajo). El guardado se bloquea si un rol tiene miembros. La exportación compatible `.pbix` aplana niveles de jerarquía del informe y omite jerarquías y variaciones del modelo.

### Conectar una base de datos por ODBC

ODBC permite a Binam Data leer datos usando un controlador, que es el programa que conecta Windows con la base. Binam Data no incluye estos controladores. Instala la versión de 64 bits del fabricante y vuelve a abrir la ficha.

| Fuente | Qué instalar |
|---|---|
| Base de datos SAP HANA | SAP HANA Client (HDBODBC) |
| Oracle Database | Oracle Instant Client con el paquete ODBC |
| Base de datos PostgreSQL | psqlODBC |
| Base de datos MySQL | MySQL Connector/ODBC |
| MariaDB | MariaDB Connector/ODBC |
| Snowflake | Controlador ODBC de Snowflake |
| Access | Microsoft Access Database Engine |

1. En **Inicio > Obtener datos**, elige la ficha de la base en **Base de datos**. Para una conexión ya configurada en Windows, elige **Otro > ODBC** y selecciona el origen (DSN) o usa una cadena de conexión sin contraseña.
2. Completa lo que pida la ficha. Por ejemplo, Oracle pide **Nombre del servicio**, Snowflake pide **Almacén (warehouse)** y Access pide **Ruta del archivo (.accdb o .mdb)**.
3. Si necesitas iniciar sesión, usa **Usuario (opcional)** y **Contraseña (opcional)**. Para que una actualización programada pueda usarlas, marca **Recordar en este equipo (Administrador de credenciales de Windows)**.
4. Pulsa **Siguiente**. Si aparece **Permitir esta conexión**, úsalo para aprobar el servidor durante esta sesión y vuelve a pulsar **Siguiente**. Activa **Permitir conexiones de red** en **Archivo > Opciones y configuración > Opciones > Seguridad** si la red está apagada.
5. Elige tablas o vistas. En **Opciones avanzadas** puedes dar una sola consulta `SELECT` para ver su resultado. La conexión es de solo lectura.

Se midió ODBC con controladores locales de Excel, Access y texto. Las fichas para servidores remotos están sin probar contra servidores reales.

### Leer una fuente web con usuario o clave de API

1. En **Archivo > Opciones y configuración > Opciones > Seguridad**, activa **Permitir conexiones de red**. Abre o ejecuta la consulta y aprueba su dirección en **Orígenes pendientes de aprobación** cuando se bloquee por primera vez. Luego vuelve a ejecutarla.
2. Si el servidor HTTPS pide usuario y contraseña mediante autenticación básica, Binam Data abre **Credenciales web (Básica)**. Completa **Usuario** y **Contraseña**, pulsa **Guardar** y vuelve a ejecutar la consulta.
3. Si el proveedor pide una clave como parámetro de la dirección, la consulta de Binam Queries debe indicar el nombre del parámetro. Por ejemplo, `Web.Contents("https://datos.example/ventas", [ApiKeyName="api_key"])`. Escribe el valor de la clave en **Clave de API > Clave**, pulsa **Guardar** y vuelve a ejecutar. `ApiKeyName` va en la consulta. El valor de la clave se guarda en Windows.

Las credenciales quedan en el Administrador de credenciales de Windows. Para borrarlas, pulsa **Quitar** junto a la entrada en **Archivo > Opciones y configuración > Opciones > Seguridad**, bajo **Credenciales guardadas**. Este flujo cubre autenticación básica y claves por parámetro sobre HTTPS. La ficha **API web** del catálogo todavía aparece como **No disponible en Binam Data**. **Página web** admite https (con la red activada y el origen aprobado) y http en este equipo. Los pasos de autenticación de esta guía corresponden a la ejecución de una consulta. La consulta con credenciales y su actualización automática siguen pendientes de verificación con un servicio real.

## 4. Qué formatos acepta y cuáles no

| Formato | ¿Se acepta? | Detalle |
|---|---|---|
| `.binam`, `.binam.json`, `.json` de proyecto | Sí | Abrir / arrastrar |
| `.csv`, `.tsv`, `.txt` | Sí | Con detección de tipos por cultura (es-ES/en-US…), opciones de `Csv.Document` medidas contra Desktop |
| `.xlsx`, `.xlsm` | Sí, desde Binam Queries / Obtener datos | No con «Abrir» directo |
| `.xls` (97-2003) | Sí, desde Obtener datos | Lector propio; forma medida del motor de Access |
| JSON, XML | Sí | Obtener datos |
| Parquet | Sí, salvo compresión brotli y LZO | Con brotli da error claro (`notes/26`) |
| HTML local | Sí | `Web.Page`/`Html.Table` sobre archivo local |
| `.pbip`, carpeta TMDL, `model.bim` | Sí | Modelo, consultas M y primer informe PBIR; sin datos propios del modelo importado (los datos salen de las consultas M) |
| SQLite (`.db`) | Sí (extensión de Binam Data) | Solo lectura; Desktop no tiene este conector |
| ODBC (DSN o cadena de conexión) | Sí, solo lectura, solo Windows | 51 casos medidos contra Desktop con los controladores de Excel, Access y texto; con otros controladores no comprobado |
| **`.pbix` con datos** | **Sí** (los de Binam Data y los de Desktop) | El `DataModel` de Desktop (XPress9) se lee con un descompresor propio: tablas, filas, medidas y relaciones (8 `.pbix` de Desktop comprobados, 0 diferencias de celdas frente a pbixray). Un `.pbix` cifrado o dañado se rechaza con un mensaje; entonces sirve el flujo asistido |
| **`.pbit` (plantilla)** | Sí (sin datos) | Lee y guarda esquema, consultas e informe; los datos se cargan ejecutando las consultas M |
| **PDF** | **Solo diagnóstico** | `Pdf.Tables` da un mensaje claro; no extrae tablas (la detección de Desktop es heurística y no se reprodujo) |
| `.ods` | No | Se rechaza igual que Desktop |
| `.xlsb`, documentos Office, zip | No | Mensaje de formato no soportado |
| Bases de datos remotas | Según el origen | SQL Server tiene su propia ficha. Las fichas ODBC de la sección anterior requieren el controlador y permiso de red. «Página web» y OData tienen ficha propia. Los conectores no disponibles del catálogo muestran un aviso. |
| **`https://`** | Web y OData con autorización | Activa «Permitir conexiones de red» en Archivo > Opciones y configuración > Opciones > Seguridad. Si una consulta encuentra un origen nuevo, apruébalo en Seguridad o abre esa opción desde el contador de bloqueos. Reintenta la consulta tras aprobar. Se verifica el certificado TLS. La aprobación dura hasta apagar la red o cerrar el servidor. |
| `.pbiviz` (visuales personalizados) | Sí, paquetes compatibles | Se importan y se ejecutan en un marco aislado si activas «Permitir objetos visuales personalizados» (Opciones > Seguridad) y autorizas la ejecución |
| Servicio en la nube, Dataverse, SharePoint, OneLake | No | Sin sesión ni cuentas |

### Abrir un .pbix creado por Desktop

En Binam Data, ve a **Archivo > Abrir** y selecciona el `.pbix`. Se carga la instantánea de datos del archivo junto con el modelo y el informe. La lectura se comprobó en ocho muestras de Desktop frente a pbixray. Si uno no se puede decodificar (dañado, cifrado o de una variante no admitida), queda este flujo asistido como respaldo, con dos caminos:

1. En Desktop, abre tu `.pbix`.
2. Elige **uno** de estos:
   - **Archivo > Guardar como > proyecto (`.pbip`)**: genera una carpeta con el modelo (TMDL) y el informe (PBIR). Es el camino recomendado.
   - **Archivo > Exportar > Plantilla (`.pbit`)**: guarda el esquema, las consultas y el informe, sin datos.
3. En Binam Data, abre el `.pbip` (o la carpeta) o el `.pbit`. Los datos se cargan ejecutando las consultas M del proyecto; si apuntan a orígenes que Binam Data no alcanza (ver la tabla de formatos), cámbialos por un archivo local.

Si Binam Data no puede abrir directamente tu `.pbix`, lo rechaza con un mensaje que remite a estos pasos. No hagas esta conversión sobrescribiendo tu `.pbix` original: guarda con otro nombre.

Nota: abrir un `.pbix` no ejecuta consultas M; los datos que se muestran son la instantánea guardada en el archivo, y solo se recalculan al actualizar.

### Guardar un .pbix para Desktop

1. En Binam Data, ve a **Archivo > Guardar como > Guardar como .pbix…** y elige un nombre nuevo.
2. Abre la copia en Desktop. La escritura incluye datos, medidas, relaciones e informe. Desktop 2.160 abrió las copias medidas de muestra B, muestra C y muestra A.

- **Jerarquías y fecha automática.** La exportación compatible sustituye niveles de jerarquía del informe por columnas y omite jerarquías y variaciones del modelo. Al reabrir la copia, esos campos aparecen como columnas.
- **Imágenes.** Las imágenes incrustadas se conservaron en muestra A (21 PNG). Las imágenes servidas por URL HTTPS externa siguen bloqueadas por la política de seguridad del navegador (CSP) de Binam Data.
- **Consultas y orígenes.** Al abrir el archivo se usa la instantánea guardada. Al actualizar, Desktop puede pedir de nuevo permisos de origen.

### Scripts de Python y R

- **Desactivados por defecto.** Python y R se habilitan por separado en Archivo > Opciones y configuración > Opciones («Creación de scripts de Python» y «Script de R»): eliges el intérprete (o «Otros» para detectarlo) y confirmas un aviso. Un script **ejecuta código arbitrario con tus permisos**, puede abrir archivos y conexiones de red aunque «Permitir conexiones de red» esté apagado, y Binam Data **no lo aísla en un sandbox**. Ejecuta solo scripts de origen fiable.
- **Confirmación al ejecutar.** La primera vez por sesión que una consulta con `Python.Execute`/`R.Execute` o un visual de script va a ejecutarse, Binam Data pide confirmación («Ejecutar scripts»). Abrir un proyecto o ver los pasos de una consulta no ejecuta scripts; los pasos de Binam Queries que dependen de un script aparecen como «no evaluados» hasta que los ejecutes.
- **Caché.** El resultado de un script se reutiliza durante la sesión (60 s por defecto, configurable) para no ejecutarlo varias veces; Actualizar lo vuelve a ejecutar y cambiar los ajustes de scripting lo invalida.
- **Visuales de script.** Son los visuales de script de Python y R de la galería de Visualizaciones; se ejecutan con «Ejecutar script» (Desktop los ejecuta al refrescar; esta diferencia es deliberada, por seguridad). Producen una imagen PNG. El script viaja en `.pbip` y `.pbit`. Al abrir un informe, los visuales de script esperan una ejecución explícita. La conservación del script al guardar `.pbix` queda sin verificar en las mediciones citadas.
- **Qué está comprobado.** Python se midió contra Desktop 2.160. **R se probó con un R 4.6.2 real, pero no se midió contra Desktop.** La forma del script de los visuales en el formato antiguo (Layout de `.pbit`) no se midió. El texto de «Python no instalado» tampoco. Detalle en `notes/45`-`48` y `PARITY.md`.

### DirectQuery (SQL Server)

- **Qué es aquí.** En Obtener datos > SQL Server puedes elegir «DirectQuery» en lugar de «Importar». La tabla no guarda filas: cada vez que un visual la necesita, Binam Data consulta SQL Server con un `SELECT` de solo lectura, pidiendo solo las columnas necesarias, y calcula el DAX en local. No es el motor de Desktop: es recuperación en vivo con topes (valores de diseño, ver `docs/DIRECTQUERY.md` §4: 1 000 000 de filas, 20 M de celdas, 256 MiB y 30 s por consulta; la consulta se puede cancelar).
- **Requisitos.** Hace falta «Permitir conexiones de red» (Opciones > Seguridad), aprobar el origen y tener credenciales en el almacén de Binam Data. Al abrir un proyecto con tablas DirectQuery no se envía nada: Binam Data pide confirmar cada origen antes de la primera consulta.
- **Plegado.** Con una forma sencilla (agrupar por columnas de una tabla + `COUNT`) Binam Data envía el `GROUP BY` al servidor; con cualquier otra (`SUM`, `MIN`, `MAX`, `AVERAGE`…) trae las filas necesarias y agrega en local. La respuesta de la API informa de lo plegado (`dq.folded`); la presentación de «Plegado» y del SQL con parámetros `@p1…` en el analizador es lo previsto en el diseño y no está comprobada aquí.
- **Vista de modelo y propiedades.** Las tablas DirectQuery llevan una barra azul y el campo «Modo de almacenamiento» (Importar/DirectQuery/Dual) en Propiedades > Avanzadas, como se midió en Desktop 2.160. Pasar a Importar es irreversible en Desktop; en Binam Data se avisa. `Dual` se conserva al guardar pero **se carga como Importar**.
- **Límites y avisos.** Las columnas y tablas calculadas sobre una tabla DirectQuery y la seguridad de filas (roles) no se admiten (errores DQ030-DQ032). Los textos de los errores DQ001-DQ070 y el aviso de nivel 1 son **provisionales**: son de Binam Data, no de Desktop. **No se ha probado con un SQL Server real ni con autenticación de Windows (SSPI/Kerberos)**; solo contra un servidor de pruebas local. El asistente de IA nunca recibe filas de tablas DirectQuery. Detalle y estado en `docs/DIRECTQUERY.md`.

## Usar Binam Data desde tu IA (MCP)

`binam-data-mcp.exe` (junto a `BinamData.exe`) deja que Claude u otra IA compatible con MCP abra tus archivos, cree medidas y páginas y guarde el informe. Habla con la IA por stdio y no levanta un servidor propio; al trabajar con la ventana abierta, se conecta a la aplicación por HTTP en `127.0.0.1` con un token local. La versión portable no sirve, porque se extrae en una carpeta temporal.

**Aviso: el esquema y los resultados de las consultas llegan a la IA conectada y a su proveedor.**

1. En PowerShell, desde la carpeta que contiene el conector, ejecuta `.\binam-data-mcp.exe --configurar`. El comando muestra los pasos para conectar tu IA.
2. Si usas Claude Code, ejecuta el comando que te muestra. Si usas Claude Desktop, añade solo la entrada `binam-data` al archivo de configuración que indica y reinicia Claude Desktop.
3. Si quieres que Claude siga las instrucciones de Binam Data al preparar un informe, ejecuta `.\binam-data-mcp.exe --instalar-skill`. La skill «binam-data» le indica cómo consultar las cifras, crear el informe y guardarlo con otro nombre. Si ya tienes una versión modificada, se conserva.
4. Pide, por ejemplo, «Abre ventas.xlsx de Descargas y hazme un informe por región».

Qué puede hacer: leer `.xlsx .csv .tsv .binam .pbix .pbit` (y proyectos `.openbi` anteriores) de Documentos, Escritorio y Descargas; escribir `.binam` y `.pbix` en `Documentos\Binam Data`; no sobrescribe sin que se le pida; para reemplazar un `.binam` que no creó en esa sesión necesita además tu permiso en Opciones > Seguridad, y nunca reemplaza un `.pbix` que no haya creado. No puede ejecutar consultas M propias, scripts ni acceder a la red.

Opciones (al final de la orden de configuración): `--carpeta <ruta>` añade una carpeta de lectura y escritura; `--solo-esquema` impide ver cifras; `--ocultar "Tabla[Columna]"` esconde una columna sensible (el archivo guardado sí la contiene).

Queda pendiente comprobar una instalación limpia y el flujo completo en Claude Code y Claude Desktop.

## Actualizar la aplicación

En la app de escritorio, abre **Opciones > Actualizaciones** y elige **Avisar** o **Automáticas**. Si aparece el diálogo **¿Buscar versiones nuevas en GitHub?**, pulsa **Permitir búsqueda** para activar la búsqueda o **No buscar** para dejarla desactivada.

En **Actualización disponible** puedes abrir **Notas de la versión**, pulsar **Actualizar** para descargar u ocultar el aviso con **×**. Para verlo otra vez, pulsa **Buscar actualizaciones** desde **Opciones > Actualizaciones**. Si aparece **Descarga manual**, sigue ese enlace. En modo **Automáticas**, la descarga compatible puede empezar sola. La instalación desde el aviso siempre requiere pulsar **Reiniciar para actualizar** después de la descarga.

Consulta los [pasos con capturas](tutorial/09-actualizar.md#actualizar-binam-data-app-de-escritorio).

## Actualización programada

En Windows, abre **Inicio > Actualizar ▾ > Programar actualización…**.

1. Guarda el informe como `.binam` en el equipo y comprueba su ruta en **Informe**.
2. En **Cuándo**, elige **Todos los días**, **Días laborables** o **Cada varias horas** y pon la hora. Si eliges la última opción, indica también el intervalo en **Cada (horas)**.
3. Revisa **De dónde salen los datos**. Para las fuentes remotas, activa **Permitir conexiones de red** en **Archivo > Opciones y configuración > Opciones > Seguridad**. Marca **Red interna** solo para un origen de tu red interna que conozcas. Si falta un usuario o una contraseña de SQL Server u ODBC, usa **Poner contraseña** donde aparezca. Para una fuente web con credencial guardada, revisa **Usar la credencial guardada**.
4. Pulsa **Probar ahora** para comprobar las fuentes sin escribir el informe. Si la prueba termina bien, pulsa **Guardar**.

Windows ejecuta la tarea sin abrir una ventana. El equipo debe estar encendido y tu sesión iniciada. **Ver registro** muestra el resultado. Puedes **Pausar**, **Reanudar**, **Quitar** o usar **Actualizar ahora**. Después de actualizar, vuelve a abrir el informe para ver los datos nuevos.

Si falla una tabla, el archivo queda como estaba. Si una tabla puede quedarse sin filas, indícalo en **Tablas que pueden quedar vacías**. Binam Data conserva las tres últimas copias por informe en `%LOCALAPPDATA%\Binam Data\copias`, o en la ruta que indiques en **Carpeta de las 3 últimas copias**. Si cambias las consultas, vuelve a guardar la programación.

Se puede programar con archivos locales, SQL Server, ODBC y web u OData según la consulta. Hay una prueba con SQL Server LocalDB. Quedan sin verificar SQL Server remoto y de dominio, las bases ODBC remotas y la actualización web con o sin credenciales contra servicios reales. La tarea no admite SharePoint directo ni scripts de Python o R.

### Marcar columnas sensibles para la IA

1. En **Vista de modelo**, haz clic derecho en una columna y elige **Marcar como sensible**. También puedes seleccionarla y activar **Propiedades > General > Columna sensible (no enviar a la IA)**.
2. Comprueba que aparezca la etiqueta **Sensible** y guarda el proyecto para conservar la marca.
3. Para quitar una marca, usa **Quitar marca de sensible**. Si la columna marcada ya no existe, usa **Quitar marca** junto al aviso en las propiedades de una columna. Una columna puede seguir cubierta por la marca de otra.

Binam Data oculta datos al asistente integrado y al conector MCP. La marca puede cubrir otras columnas con el mismo nombre, columnas derivadas, medidas que usan esos datos o tablas enteras cuando no puede separar sus resultados. El conector bloquea por defecto el guardado de un informe con esos datos. Para permitirlo se requiere **Archivo > Opciones y configuración > Opciones > Seguridad > Permitir que el conector MCP guarde datos sensibles**, confirmar el aviso y que la solicitud de guardado pida incluirlos expresamente.

El archivo original conserva sus datos. Un informe guardado desde la aplicación también puede contener los valores. Otra herramienta puede ignorar la marca, y abrir por separado el Excel o CSV de origen no la aplica. Evita copiar valores sensibles al chat, títulos, filtros o fórmulas. La detección de valores en títulos y nombres es parcial, y algunos cambios de nombre o cálculos en Binam Queries escapan al seguimiento. Marcar una columna no borra lo enviado antes.

### Reutilizar fórmulas con funciones DAX de usuario

Una función propia pone nombre a una fórmula para reutilizarla con distintos valores. En **Vista de consultas DAX**, pega este ejemplo y pulsa **F5**.

```dax
DEFINE FUNCTION Doble = (x : INT64) => x * 2
EVALUATE ROW("Resultado", Doble(5))
```

La consulta devuelve 10 en **Resultado**. Una función declarada así dura lo que dura la consulta. Binam Data también conserva definiciones que ya vienen en el modelo, por ejemplo en `functions.tmdl`, y las lee y escribe en los formatos BIM, PBIP, PBIX y PBIT mediante sus rutas de importación y exportación. No añade un botón para crear funciones de modelo.

Las funciones admiten valores predeterminados y pueden recibir valores o expresiones. La recursión y las referencias de calendario quedan fuera. Las conversiones pueden avisar de propiedades que no pasan al formato de destino. Quedan sin ejecutar las pruebas nuevas y sin contrastar la reapertura de PBIX con funciones en Desktop, algunos resultados cuando la función se llama por cada fila, el tratamiento de valores en blanco y algunos errores de tipos y argumentos.

## 5. Atajos de teclado

Solo los que figuran en el código (`interact.js`, `m5.js`, `dax.js`, `pq.js`, `app.js`). Desktop 2.159 se midió por UI Automation para la parte del lienzo (`PARITY.md`); el resto no se ha comparado.

Lienzo del informe (con un visual seleccionado, fuera de cuadros de texto):

| Atajo | Acción |
|---|---|
| Ctrl+A | Seleccionar todos los visuales |
| Ctrl+C / Ctrl+X / Ctrl+V | Copiar / cortar / pegar visuales |
| Supr, Retroceso | Eliminar |
| Flechas | Mover 1 px (Mayús: 10 px; con «Ajustar a la cuadrícula» sigue la cuadrícula) |
| Ctrl+flecha | Sin efecto (como Desktop) |
| Ctrl+D | Sin efecto (Desktop 2.159 no duplica con Ctrl+D; hay «Duplicar» en el menú) |
| Ctrl+G / Ctrl+Mayús+G | Agrupar / desagrupar (con 2 o más seleccionados) |
| Ctrl+S | Guardar |
| Ctrl+Z / Ctrl+Y / Ctrl+Mayús+Z | Deshacer / rehacer (vista Informe) |
| Ctrl+K | Paleta de comandos |
| Ctrl+P | Imprimir / PDF (app de escritorio) |
| Esc | Cierra menú, sale del modo foco/spotlight, limpia filtro cruzado o deselecciona |
| Ctrl+rueda | Zoom del lienzo |
| Ctrl+clic, Mayús+clic, marquesina | Multiselección |

Editor DAX: Ctrl+Espacio (sugerencias), flechas/Intro/Tab (aceptar), Esc, Alt+Mayús+F (formatear), Ctrl+/ (comentar), Ctrl+Intro o F5 (ejecutar la consulta). Editor M: Ctrl+Espacio, Tab (4 espacios), Intro/Tab/Esc en el autocompletado. Modelo: Supr elimina la relación seleccionada. Binam Queries: Supr elimina el paso seleccionado y F2 cambia el nombre de la consulta o del paso con foco.

## 6. Límites conocidos

Del estado real (detalle y cifras en `PARITY.md`):
- La interfaz redondea los enteros de más de 16 cifras.
- **Ctrl+Z** no deshace una medida creada.
- **Seleccionar tablas relacionadas** solo está en SQL Server y SQLite.
- DAX: la compatibilidad depende de la función y del modelo. Las funciones de semana basada en calendario (`STARTOFWEEK`, `TOTALWTD`…) reproducen el error medido cuando falta una referencia de calendario. Los casos pendientes están en `notes/38-dax-pendientes.md`.
- M: 668 de 675 funciones, según el último recuento documentado (`notes/39`, `PARITY.md`), con implementaciones parciales. Las 7 restantes son conectores sin sondas. Las que existen como conector externo no se conectan.
- Un solo hilo atiende en serie las peticiones al modelo, así que una consulta M lenta puede retrasar las demás (límite por defecto: 60 s, variable `BINAM_M_TIMEOUT_SECS`). Un despachador aparte atiende la cancelación de DirectQuery y devuelve 503 si la cola está llena.
- Rendimiento: Rust ordinario, no VertiPaq; no se ha medido con tablas de millones de filas.
- Matriz: los cálculos visuales con subtotales/columnas se implementaron después de `notes/23`; la comparación con Desktop de subtotales con varios elementos de grupo de cálculo no se midió.
- Sin medir contra Desktop (según notas): lista exacta de varios menús, nombre y opciones de «Exportar datos», separador/BOM del CSV de Desktop, tamaño del lienzo móvil, separación consulta/presentación del Analizador de rendimiento.
- «Obtención de detalles» admite un solo campo; tooltips de página sin el tamaño 320x240; formato condicional parcial (sin reglas de texto/fecha ni «Basado en campo», en `notes/31`; el commit `ab3f9de` añadió destinos, mínimo/máximo e iconos medidos, no recontado el estado final).
- Temas: «Personalización del tema» abre un panel funcional. El JSON importado puede conservar claves adicionales, como `visualStyles` y `textClasses`, pero su efecto en el dibujo es parcial.
- Los ejecutables carecen de firma de código.
- Mapas: las ubicaciones se resuelven con un diccionario embebido. Puedes usar latitud y longitud para las que falten.
- La seguridad de filas con «filtro de seguridad en ambas direcciones» de una relación solo se guarda; el motor no lo aplica.
- Hay botones de cinta sin función: aparecen desactivados o con el aviso «función local que Binam Data aún no ha implementado» / «servicio en la nube» (informe paginado, Power Apps, Power Automate…). El botón «AI Chat» abre el asistente, apagado de fábrica: se configura en Opciones > Asistente IA.

### Mapas en línea (Windows)

1. Para ArcGIS, crea una clave de [ArcGIS Location Platform](https://location.arcgis.com/) con el permiso «Static basemap tiles». Para Azure Maps, crea un recurso de Azure Maps en el [portal de Azure](https://portal.azure.com/) y copia la clave principal desde «Autenticación». El uso de Azure puede generar cargos en tu cuenta.
2. En Binam Data, abre Archivo > Opciones y configuración > Opciones > Seguridad, activa «Permitir conexiones de red» y elige ArcGIS o Azure Maps en «Proveedor de mapas». Pega tu clave y pulsa «Guardar clave».
3. En un visual Mapa o Mapa de Azure, pulsa «Conectar mapa» y aprueba el origen durante esta sesión. El visual ArcGIS Maps se conecta con ArcGIS. Tu proveedor ve la dirección IP y la zona y el zoom del mapa que miras.

«Sin conexión» es la opción inicial. Puedes volver a ella o borrar la clave desde Seguridad con la red activada. Los mapas de formas y coropléticos siempre usan el mapa local. El límite local mensual cuenta las solicitudes de este equipo y es de 60.000 teselas para Azure Maps y 1.500.000 para ArcGIS. Al exportar con Azure Maps se incluye el crédito de impresión. Si la atribución identifica a Zenrin, la exportación usa el mapa local.

## 7. Privacidad

Sin telemetría ni cuentas de Binam Data. Las conexiones remotas vienen apagadas. El ajuste se guarda en `%APPDATA%\Binam Data\settings.json`. Las aprobaciones y el contador de bloqueos viven en memoria. `BINAM_NO_NETWORK=1` fuerza el ajuste apagado. Texto completo en `PRIVACY_ES.md`.

## 8. Seguridad: archivos no confiables

Resumen de `notes/30-seguridad.md` (revisión defensiva, 2026-11-27; con pruebas en `crates/binam/tests/security.rs`, `crates/pq_m/tests/security.rs`, `ui_security.mjs`).

Lo que se hace:
- El servidor rechaza `Host`/`Origin` ajenos y peticiones cuyo `Sec-Fetch-Site` no sea del mismo origen (anti DNS-rebinding y CSRF); sin cabeceras CORS; CSP, `nosniff`, `X-Frame-Options`; cuerpos mayores que el límite (512 MiB por defecto; algunas rutas tienen el suyo) devuelven 413.
- Un proyecto malicioso no ejecuta script: se corrigió un XSS en formas y hay lista cerrada de valores de estilo.
- Motor M: topes de memoria (20 M elementos, 256 MiB de texto, 64 M valores por página de Parquet), de descompresión (512 MiB), de profundidad de anidamiento; sin rutas UNC ni de dispositivo (evita filtrar el hash NTLM); sin CR/LF en `Web.Contents`; lectores Parquet/XML/xls/xlsx/HTML/PDF sin panics con las entradas corruptas probadas; un fallo en una consulta no tumba la aplicación.
- Las credenciales de ODBC que escribes en los campos separados se guardan en memoria durante la sesión. Si eliges **Recordar en este equipo**, se guardan también en el Administrador de credenciales de Windows. El proyecto y la consulta guardada quedan sin esa contraseña.
- Los visuales `.pbiviz` solo se ejecutan si los permites y autorizas, en un marco aislado; ODBC y SQLite son de solo lectura; el convertidor de PBIP se ejecuta sin shell, con límite de tiempo y de salida.

Lo que NO se hace (riesgos residuales declarados):
- **Abrir un `.pbip` ejecuta sus consultas M**, que pueden leer cualquier archivo local del usuario (`File.Contents`, `Folder.Files`) y volcarlo en una tabla; si luego guardas o compartes el informe, ese contenido va con él. Al abrir un `.pbip` Binam Data analiza el texto de las consultas (sin ejecutar nada; `crates/binam/src/trust.rs`) y **muestra un aviso con las rutas externas al proyecto** que leerían (`File.Contents`, `Folder.Files`, SQLite…, y las que no puede resolver sin ejecutar, que cuentan como externas) para que confirmes o canceles. No es un sandbox: si confirmas, las consultas se ejecutan con tus permisos. Abre solo proyectos de origen fiable. (Sin comprobar a mano en pantalla.)
- En un navegador sin cookie de sesión, abrir `http://host:puerto/` a mano sin `?t=` carga la interfaz pero la API responde 401. Abre la URL con token que imprime el CLI. El enlace da acceso a la sesión, así que guárdalo para ti.
- `Web.Contents` permite HTTP en bucle local con restricciones de puertos. `export_pbip` y `export_model` escriben en una carpeta elegida por el usuario y no sobrescriben archivos.
- La CSP admite estilos en línea y bloquea las imágenes por URL HTTPS externa. Las suites de Playwright pueden usar `bypassCSP`.
- No se ha probado el IPC nativo de la ventana de escritorio (diálogos, impresión) más que por lectura del código, ni WebView2 real en esta revisión.
