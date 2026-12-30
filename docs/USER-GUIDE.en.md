# Binam Data user guide

This guide describes version 0.1.0 as represented in the source. The interface is in Spanish. Each translated control label includes the Spanish label to look for.

## 1. What Binam Data does

Binam Data is an open-source application for preparing data and building reports. It includes charts, a data model with relationships and DAX measures, and a Binam Queries editor. See the [compatibility record](../PARITY.md).

- The Windows app runs a local HTTP server on a dynamically chosen loopback port and displays the interface in WebView2. You can also run the server and use a browser.
- Scheduled refresh runs on your computer. The application has no cloud publishing, shared workspaces, telemetry, or Binam Data accounts. See the [privacy policy](../PRIVACY.md).
- Binam Data is independent of Microsoft. See [Trademarks](../TRADEMARKS.md).

## 2. Installation

See the [English README](../README.en.md) for release downloads and build instructions. Use executables and checksums from the same release. Unsigned executables can trigger a SmartScreen warning. Compare the file's SHA-256 hash with `SHA256SUMS.txt`.

| Package | What it does |
|---|---|
| `BinamData-Setup.exe` | **Just for me (recommended) (Solo para mí (recomendado))** installs under `%LOCALAPPDATA%\Programs\Binam Data`. **For all users (administrator required) (Para todos los usuarios (requiere administrador))** uses `%ProgramFiles%\Binam Data`. Setup can create shortcuts and associate `.binam` files. The uninstall wizard can remove application settings and local application data. |
| `BinamData-portable.exe` | Extracts the application and `WebView2Loader.dll` to a temporary folder and removes it on normal exit. The installer documentation records about three additional seconds on first launch. See [Desktop packaging](DESKTOP.md). |

The desktop app needs Windows 10 or 11 and WebView2. To use the browser interface without the installer, run `cargo run --release -p binam --bin binam` and open the session URL printed by the server. The CLI defaults to `127.0.0.1:8787` and accepts `--host`, `--port`, `--open <project>`, and `--empty`. The browser uses a file picker and downloads in place of native open and save dialogs. The repository also includes `binam.ps1` for Docker.

## 3. Get started

1. **Launch.** Review the privacy notice on first launch. Without a project argument, the standalone server loads the sample model unless you pass `--empty`.
2. **Try the sample.** Choose **File (Archivo)** > **Load sample (Cargar ejemplo)**. You can also choose **Get data (Obtener datos)** > **Other (Otro)** > **Sample data (Datos de ejemplo)**.
3. **Open a project.** Choose **File (Archivo)** > **Open… (Abrir…)** or drop the file into the window. Common inputs include `.binam`, `.binam.json`, project `.json`, and delimited text (`.csv`, `.tsv`, `.txt`). See the [format table](#4-supported-formats) for other routes.
4. **Import data.** Choose **Home (Inicio)** > **Get data (Obtener datos)**. Available sources include **Text or CSV (Texto o CSV)**, JSON, XML, **Excel workbook (Libro de Excel)**, Parquet, **Folder (Carpeta)**, **Web page (Página web)**, a blank table or query, SQLite, and ODBC. Folder import includes **Combine (Combinar)**. In the Excel or CSV preview, select **Load (Cargar)** or use its drop-down to select **Transform data (Transformar datos)**. The **SQL Server database (Base de datos de SQL Server)** connector offers **Import (Importar)** and **DirectQuery**. Catalog entries such as Dataverse, SharePoint, and several Azure sources show **Unavailable in Binam Data (No disponible en Binam Data)**.
5. **Open a PBIP project.** Choose **File (Archivo)** > **Open report project… (Abrir proyecto de informe…)**. Provide a `.pbip`, project folder, TMDL folder, or `model.bim`. Binam Data imports the model, measures, relationships, M queries, and first PBIR report. This includes visual positions and fields, basic filters and formatting, bookmarks, interactions, and the theme. Unsupported content produces an `OBCxxx` diagnostic and can be retained for re-export. Review the [untrusted files section](#8-untrusted-files) before opening a project with M queries.
6. **Build the model.** Open **Model view (Vista de modelo)**. Drag fields to create relationships. Use **Properties (Propiedades)** to set cardinality, filter direction, and active state. The model also supports date tables, hierarchies, sort-by columns, folders, synonyms, data categories, roles, and **View as (Ver como)**. Use `INFO.ROLES`, `INFO.TABLEPERMISSIONS`, `INFO.COLUMNPERMISSIONS`, and `INFO.ROLEMEMBERSHIPS` for role metadata. PBIX and PBIT saves are blocked if a role has members.
7. **Write DAX.** Under **Modeling (Modelado)**, use **New measure (Nueva medida)**, **New column (Nueva columna)**, **New table (Nueva tabla)**, **New parameter (Parámetro nuevo)**, or **Calculation group (Grupo de cálculo)**. **Quick measure (Medida rápida)** is also on the **Modeling** tab and on tabs such as **Table tools (Herramientas de tablas)**. The formula bar provides suggestions, signatures, and validation. In **DAX query view (Vista de consultas DAX)**, run `DEFINE` and `EVALUATE` queries with F5 or Ctrl+Enter.
8. **Add visuals.** Drag fields from **Data (Datos)** to the canvas or a visual's field wells. Change the visual type in **Visualizations (Visualizaciones)**. Types include cards, tables, matrices with subtotals, visual calculations and sparklines, bar and column charts, stacked and 100% stacked charts, line and area charts, combo and ribbon charts, waterfalls, funnels, scatter charts, pie and doughnut charts, treemaps, gauges, KPIs, maps, slicers, text boxes, shapes, images, and buttons. Key influencers, decomposition tree, and narrative use local implementations. The [compatibility record](../PARITY.md) describes the coverage of the **Format (Formato)** pane.
9. **Transform data.** Open **Binam Queries** to edit M, inspect applied steps and previews, edit parameters, and use transformations such as grouping, splitting, merging, appending, pivoting, and custom columns with live validation. Load the queries into the model and use **Refresh (Actualizar)** to rerun them.
10. **Save and export.**
    - **Save (Guardar)** and **Save as (Guardar como)** save a reusable `.binam` project in the desktop or browser interface.
    - **Save as PBIP… (Guardar como PBIP…)** creates `.pbip`, `.SemanticModel` (TMDL), and `.Report` (PBIR) files without data rows or overwriting existing files.
    - In **File (Archivo)**, open **Binam Data extensions (Extensiones de BinamData)** for BIM, TMDL, page PNGs, PowerPoint, or **Visual data (.xlsx, underlying data)… (Datos de un objeto visual (.xlsx, datos subyacentes)…)**. That dialog offers `.xlsx` or `.csv` and summarized or approximate underlying data. The visual's **More options (Más opciones)** > **Export data (Exportar datos)** exports a CSV. PowerPoint export uses one page image per slide. In the desktop app, use Ctrl+P to print or save to PDF.
    - For a report with data, choose **Save as .pbix… (Guardar como .pbix…)**. For a template without data, choose **Save as template (.pbit)… (Guardar como plantilla (.pbit)…)**. Compatible PBIX export flattens report hierarchy levels and omits model hierarchies and variations. A role with members blocks the save.

### Connect to a database through ODBC

Install the vendor's 64-bit driver and reopen the connection form. Binam Data does not bundle these drivers.

| Catalog entry | Driver |
|---|---|
| SAP HANA database (Base de datos de SAP HANA) | SAP HANA Client (HDBODBC) |
| Oracle Database | Oracle Instant Client with the ODBC package |
| PostgreSQL database (Base de datos de PostgreSQL) | psqlODBC |
| MySQL database (Base de datos MySQL) | MySQL Connector/ODBC |
| MariaDB | MariaDB Connector/ODBC |
| Snowflake | Snowflake ODBC Driver |
| Access | Microsoft Access Database Engine |

1. Go to **Home (Inicio)** > **Get data (Obtener datos)**. Choose the connector under **Database (Base de datos)**, or choose **Other (Otro)** > **ODBC** to select a configured DSN or enter a password-free connection string.
2. Complete the form. For example, Oracle asks for **Service name (Nombre del servicio)**, Snowflake for **Warehouse (Almacén (warehouse))**, and Access for **File path (Ruta del archivo (.accdb o .mdb))**.
3. Supply credentials in **User (optional) (Usuario (opcional))** and **Password (optional) (Contraseña (opcional))**. Select **Remember on this computer (Windows Credential Manager) (Recordar en este equipo (Administrador de credenciales de Windows))** to make them available for scheduled refresh.
4. Select **Next (Siguiente)**. If prompted, select **Allow this connection (Permitir esta conexión)** to approve the server for the session and select **Next (Siguiente)** again. If networking is disabled, see [Read an authenticated web source](#read-an-authenticated-web-source) for the switch location.
5. Choose tables or views. Under **Advanced options (Opciones avanzadas)**, you can enter one read-only `SELECT` to preview its result.

The recorded ODBC tests use local Excel, Access, and text drivers. Remote ODBC servers remain untested.

### Read an authenticated web source

1. Open **File (Archivo)** > **Options and settings (Opciones y configuración)** > **Options (Opciones)** > **Security (Seguridad)**. Turn on **Allow network connections (Permitir conexiones de red)**. Run the query, approve its source under **Sources awaiting approval (Orígenes pendientes de aprobación)**, and rerun it.
2. If the HTTPS server requests Basic authentication, complete **User (Usuario)** and **Password (Contraseña)** in **Web credentials (Basic) (Credenciales web (Básica))**. Select **Save (Guardar)** and rerun the query.
3. For a key in the URL query string, specify its parameter name in M. For example, use `Web.Contents("https://data.example/sales", [ApiKeyName="api_key"])`. In **API key (Clave de API)**, enter the value in **Key (Clave)**. Select **Save (Guardar)** and rerun the query.

Windows Credential Manager stores the secret. Under **Security (Seguridad)** > **Saved credentials (Credenciales guardadas)**, select **Remove (Quitar)** next to a credential to delete it. The catalog's **Web API (API web)** entry is unavailable. **Web page (Página web)** supports approved HTTPS sources and loopback HTTP. Authentication and scheduled refresh against a real web service remain unverified.

## 4. Supported formats

| Input | Support |
|---|---|
| `.binam`, `.binam.json`, project `.json` | Open or drag in. |
| `.csv`, `.tsv`, `.txt` | Import with locale-aware type detection and `Csv.Document` options. |
| `.xlsx`, `.xlsm`, `.xls` (97–2003) | Import through **Get data (Obtener datos)**. |
| JSON and XML data | Import through **Get data (Obtener datos)**. |
| Parquet | Supported with limitations, including unsupported Brotli and LZO compression. |
| Local HTML | Use `Web.Page` or `Html.Table` on a local file. |
| `.pbip`, TMDL folder, `model.bim` | Import the model and M queries, plus the first PBIR report if present. M queries populate the data. |
| SQLite (`.db`) | Read-only local connector. |
| ODBC | Read-only on Windows. The recorded comparison uses Excel, Access, and text drivers. |
| `.pbix` | Reads data snapshots from files saved by Binam Data or compatible Power BI Desktop files. Eight Desktop files were compared with pbixray with zero cell differences. Damaged, encrypted, or unsupported variants can require the assisted workflow below. |
| `.pbit` | Reads and writes templates with schema, queries, and report. M queries load the data. |
| PDF | `Pdf.Tables` provides a diagnostic. It does not extract tables. |
| `.ods`, `.xlsb`, other Office documents, ZIP | Unsupported. |
| Remote databases | SQL Server has a dedicated connector. ODBC connectors require a driver and network permission. |
| HTTPS and OData | Queries can use approved sources with networking enabled and TLS certificate verification. Approve new sources in **Security (Seguridad)** or open it from the blocked-request counter. Retry after approval. |
| `.pbiviz` | Compatible custom visuals can run with explicit permission. See [Untrusted files](#8-untrusted-files). |
| Cloud service, Dataverse, SharePoint, OneLake | No built-in service sign-in or accounts. |

### Open a PBIX file from Power BI Desktop

Use **File (Archivo)** > **Open… (Abrir…)** in Binam Data. The file's stored data snapshot loads with its model and report. M queries run when you refresh the data.

If the file cannot be decoded, open it in Power BI Desktop. Save a Power BI project (`.pbip`) with its TMDL model and PBIR report, or export a Power BI template (`.pbit`) with schema, queries, and report. Open the result in Binam Data. Review the query sources and substitute local files for unavailable sources if necessary. Use a different filename for any converted copy.

### Save a PBIX for Power BI Desktop

1. In Binam Data, choose **File (Archivo)** > **Save as (Guardar como)** > **Save as .pbix… (Guardar como .pbix…)**. Choose a new name.
2. Open the copy in Power BI Desktop. The export includes data, measures, relationships, and the report. The recorded checks reopened three samples in Desktop 2.160.

Hierarchy levels appear as columns in the compatible export and model hierarchies and variations are omitted. Embedded images survived the recorded export of 21 PNGs in one sample. Binam Data's content security policy blocks images served by external HTTPS URLs. Desktop can ask you to reapprove data sources when you refresh.

### Run Python and R scripts

Enable languages separately under **Options (Opciones)** > **Python scripting (Creación de scripts de Python)** or **R scripting (Script de R)**. Choose an interpreter or use **Other (Otros)** to detect it. Confirm the warning. Scripts run with your permissions and can access files and networks independently of the application's network switch. Run scripts only from sources you trust.

The first execution in a session asks you to confirm **Run scripts (Ejecutar scripts)**. Opening a project or viewing steps leaves script-dependent steps unevaluated until execution. The session cache defaults to 60 seconds. Refresh reruns scripts, and changes to scripting settings invalidate cached results.

Python and R script visuals generate a PNG when you select **Run script (Ejecutar script)**. They wait for explicit execution after opening a report. PBIP and PBIT carry the scripts. The recorded measurements do not verify script preservation in PBIX or the legacy PBIT visual layout. Python was measured against Desktop 2.160. R was tested with R 4.6.2 and remains unmeasured against Desktop.

### Use DirectQuery with SQL Server

- In **Get data (Obtener datos)** > **SQL Server database (Base de datos de SQL Server)**, choose **DirectQuery**. Visual queries normally retrieve the required columns with a read-only `SELECT` and evaluate DAX locally. DirectQuery tables store no imported rows. Limits include 1,000,000 rows, 20 million cells, 256 MiB, and a default 30-second query timeout. Queries can be cancelled.
- Turn on **Allow network connections (Permitir conexiones de red)** under **Options (Opciones)** > **Security (Seguridad)**. Approve sources and provide credentials. Opening a project requires source confirmation before its first DirectQuery request.
- A supported grouping with a count can fold into a SQL `GROUP BY` with `COUNT_BIG`. Other aggregations such as `SUM`, `MIN`, `MAX`, and `AVERAGE` use local evaluation. The API reports folding in `dq.folded`.
- Model view shows a blue bar for DirectQuery tables. **Properties (Propiedades)** > **Advanced (Avanzadas)** shows **Storage mode (Modo de almacenamiento)**. Binam Data warns before conversion to **Import (Importar)**. It preserves the saved Dual mode and loads those tables as Import.
- Calculated columns and tables over DirectQuery tables and row-level security are unsupported. The DQ error messages are specific to Binam Data. The AI assistant receives no DirectQuery rows. Testing used a local test server. Real SQL Server and Windows authentication remain unverified. See [DirectQuery status and design](DIRECTQUERY.md).

## Use Binam Data from your AI

Install the connector alongside the desktop app. In PowerShell, run `.\binam-data-mcp.exe --configurar` from the connector folder. Use the printed Claude Code command, or add the `binam-data` entry to the Claude Desktop configuration and restart. Run `.\binam-data-mcp.exe --instalar-skill` to install the optional `binam-data` skill.

The connector reads files in Documents, Desktop, and Downloads, and writes BINAM or PBIX in Documents' `Binam Data` folder by default. It uses standard input and output with the AI client, and local HTTP in open-window mode. Model structure and query results can reach the client's provider. Use `--carpeta <path>` to allow another folder, `--solo-esquema` to restrict results to structure, and `--ocultar "Table[Column]"` to mark a column in file-based mode. See the [connector guide](CONNECTOR-GUIDE.en.md) for file limits, replacement rules, and open-window edits.

## Schedule a refresh

On Windows, go to **Home (Inicio)** > **Refresh (Actualizar)** and open its drop-down. Choose **Schedule refresh… (Programar actualización…)**.

1. Save the report as a local `.binam` file and check the path in **Report (Informe)**.
2. Under **When (Cuándo)**, select **Every day (Todos los días)**, **Weekdays (Días laborables)**, or **Every few hours (Cada varias horas)**. Set the time. For an hourly schedule, also set **Every (hours) (Cada (horas))**.
3. Review **Data sources (De dónde salen los datos)**. For remote sources, enable **Allow network connections (Permitir conexiones de red)** in **Security (Seguridad)**. Select **Internal network (Red interna)** only for a known internal source. For SQL Server or ODBC, use **Set password (Poner contraseña)** when it appears. For a web source with a stored credential, review **Use saved credential (Usar la credencial guardada)**.
4. Choose **Test now (Probar ahora)** to check sources without writing the report. If it succeeds, select **Save (Guardar)**.

Windows runs the task without opening a window. Keep the computer on and your Windows session signed in. **View log (Ver registro)** shows the result. You can use **Pause (Pausar)**, **Resume (Reanudar)**, **Remove (Quitar)**, or **Refresh now (Actualizar ahora)**. Reopen the report after refresh to see the new data.

If a table fails, the report file stays as it was. Use **Tables that may be empty (Tablas que pueden quedar vacías)** for tables that can return no rows. Binam Data keeps the last three copies per report in `%LOCALAPPDATA%\Binam Data\copias` or in **Folder for the last 3 copies (Carpeta de las 3 últimas copias)**. Save the schedule again if you edit the queries.

Supported sources include local files, SQL Server, ODBC, and web or OData queries. The recorded SQL Server test used LocalDB. Remote and domain SQL Server, remote ODBC, and real web services remain unverified. Scheduled refresh excludes direct SharePoint connections and Python or R scripts.

### Mark sensitive columns for AI

1. In **Model view (Vista de modelo)**, right-click a column and choose **Mark as sensitive (Marcar como sensible)**. You can also select the column and enable **Sensitive column (do not send to AI) (Columna sensible (no enviar a la IA))** in **Properties (Propiedades)** > **General**.
2. Check for the **Sensitive (Sensible)** label and save the project.
3. To clear a mark, choose **Remove sensitive mark (Quitar marca de sensible)**. For a column that no longer exists, choose **Remove mark (Quitar marca)** beside the warning in column properties. Another column's mark can still cover the data.

The built-in assistant and MCP connector can hide same-named and derived columns, dependent measures, and entire tables when dependencies cannot be separated. To save those data through the connector, enable **Allow the MCP connector to save sensitive data (Permitir que el conector MCP guarde datos sensibles)** under **Security (Seguridad)**, confirm the prompt, and explicitly include sensitive data in the save request.

Source and report files can still contain protected values. Opening the source file alone or using another application can bypass the mark. Keep sensitive values out of chat, titles, filters, and formulas. Redaction has limited coverage for values in titles and names, renamed columns, and Binam Queries calculations. Applying a mark has no effect on data already sent.

### Reuse a formula with a DAX user-defined function

In **DAX query view (Vista de consultas DAX)**, paste this example and press F5.

~~~dax
DEFINE FUNCTION Doble = (x : INT64) => x * 2
EVALUATE ROW("Resultado", Doble(5))
~~~

The query returns 10 under `Resultado`. A query-scoped function lasts for that query. Binam Data can also preserve existing model functions in formats such as BIM, PBIP, PBIX, and PBIT. For example, a TMDL model may define functions in `functions.tmdl`. The UI has no button for defining model functions.

Functions support default values and can receive values or expressions. Recursion and calendar references are outside the supported scope. Conversions can report properties that the destination drops. PBIX round-tripping with functions in Desktop, some per-row evaluations, blank handling, and some type and argument errors still need verification.

## 5. Keyboard shortcuts

The report canvas shortcuts apply outside text fields. Some actions require a selected visual.

| Shortcut | Action |
|---|---|
| Ctrl+A | Select all visuals. |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut, or paste visuals. |
| Delete, Backspace | Delete the selection. |
| Arrow keys | Move by 1 px, or by 10 px with Shift. Movement follows the grid when **Snap to grid (Ajustar a la cuadrícula)** is on. |
| Ctrl+arrow, Ctrl+D | No canvas action. Use **Duplicate (Duplicar)** to duplicate. |
| Ctrl+G, Ctrl+Shift+G | Group the selection or ungroup. |
| Ctrl+S | Save. |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | Undo or redo in report view. |
| Ctrl+K | Open the command palette. |
| Ctrl+P | Print or save to PDF in the desktop app. |
| Esc | Close a menu, leave focus or spotlight mode, clear cross-filtering, or clear the selection. |
| Ctrl+mouse wheel | Zoom the canvas. |
| Ctrl+click, Shift+click, drag a selection box | Select multiple visuals. |

In the DAX editor, use Ctrl+Space for suggestions, arrows to navigate, Enter or Tab to accept, and Esc to close the list. Use Alt+Shift+F to format, Ctrl+/ to toggle comments, and Ctrl+Enter or F5 to run a query. In the M editor, Ctrl+Space opens suggestions and Tab inserts four spaces outside the suggestion list. Use Enter or Tab to accept a suggestion or Esc to close the list. In Binam Queries, F2 renames a focused query or step. Delete removes the selected relationship in model view or the focused step in Binam Queries.

## 6. Known limits

- DAX compatibility varies by function and model. Calendar-based week functions such as `STARTOFWEEK` and `TOTALWTD` reproduce the measured error when the calendar reference is missing.
- The compatibility record counts 668 of 675 M functions as of December 1, 2026. This includes partial implementations. The seven missing entries are `Access.Database`, `ActiveDirectory.Domains`, `AzureStorage.BlobContents`, `AzureStorage.DataLake`, `AzureStorage.DataLakeContents`, `Cdpa.Database`, and `SapBusinessWarehouse.Cubes`.
- Model requests run in sequence. A slow M query can delay other model requests. The HTTP dispatcher can answer some requests independently, including cancellation requests. The default M timeout is 60 seconds and can be set with `BINAM_M_TIMEOUT_SECS`.
- The Rust engine differs from VertiPaq. Performance at millions of rows remains unmeasured. Matrix visual calculations support subtotals and columns. Subtotals with several calculation items remain unmeasured against Desktop.
- Some menu labels, export behavior in Desktop, mobile canvas size, and performance analyzer timings remain unmeasured. Drillthrough (**Obtención de detalles**) takes one field. Page tooltips lack the 320 × 240 option. Conditional formatting is partial.
- **Theme customization (Personalización del tema)** opens a pane with theme controls. JSON import and export preserve supported theme settings, including text classes and visual styles. Preservation and rendering coverage vary by setting.
- The application has no code signing or automatic updates. Several ribbon actions are placeholders, including cloud workflows for paginated reports, Power Apps, and Power Automate. The “AI Chat” button opens the assistant, which is off by default: set it up in Options > AI assistant.
- Offline maps resolve place names with a bundled dictionary. Supply latitude and longitude when a place is missing.
- Binam Data stores the bidirectional security filter setting on a relationship but does not apply it to row-level security.

### Use online maps on Windows

1. Create an [ArcGIS Location Platform](https://location.arcgis.com/) key with the Static basemap tiles permission, or create an Azure Maps resource and copy its primary key from Authentication in the [Azure portal](https://portal.azure.com/). Azure usage can incur charges.
2. In **Options (Opciones)** > **Security (Seguridad)**, enable **Allow network connections (Permitir conexiones de red)**. Choose ArcGIS or Azure Maps in **Map provider (Proveedor de mapas)**. Paste the key and select **Save key (Guardar clave)**.
3. On a **Map (Mapa)** or **Azure Map (Mapa de Azure)**, select **Connect map (Conectar mapa)** and approve the source for the session. The ArcGIS Maps visual uses ArcGIS. Providers receive your IP address, map area, and zoom level.

The default provider is **Offline (Sin conexión)**. Return to it or remove the saved key in **Security (Seguridad)** while networking is enabled. Shape and filled maps use the local basemap. The monthly tile request limit per computer is 60,000 for Azure Maps and 1,500,000 for ArcGIS. Azure Maps exports include print attribution. If the attribution identifies Zenrin, the export uses the local basemap.

## 7. Privacy

Binam Data has no telemetry or accounts. Remote connections start disabled. The network setting is stored in `%APPDATA%\Binam Data\settings.json`. The application keeps approvals and the blocked-request count in memory. Set `BINAM_NO_NETWORK=1` to keep networking disabled. See the [privacy policy](../PRIVACY.md).

## 8. Untrusted files

- Opening PBIP, PBIT, TMDL, or BIM projects can run their M queries. Those queries can read local files and put the contents in tables. Before running queries on the report project import path, Binam Data inspects the query text and asks you to approve external file paths and paths that it cannot resolve statically. If approved, the queries run with your permissions. Open projects from sources you trust.
- The local server checks request origins and requires an authorized session for API access. If the browser loads the interface but reports HTTP 401, open the session URL printed by the CLI. Keep that URL private. The server adds browser security headers and applies request body limits.
- The M engine limits memory, decompression, and nesting. It rejects UNC and device paths. `Web.Contents` allows loopback HTTP subject to port restrictions. HTTPS sources require network permission and source approval.
- ODBC and SQLite connections are read-only. ODBC credentials entered in separate fields stay in memory unless you choose **Remember on this computer (Recordar en este equipo)**. Saved credentials go into Windows Credential Manager. The project and saved query omit the separately entered password.
- Compatible custom visuals require **Allow custom visuals (Permitir objetos visuales personalizados)** under **Options (Opciones)** > **Security (Seguridad)** and explicit execution approval. They run in a restricted frame. Review the package source before authorizing execution.
- The PBIP converter runs with time and output limits and without a shell. PBIP and model exports write to the folder you select without replacing existing files.
- The app's content security policy allows inline styles and blocks external HTTPS images. Automated browser tests can bypass the policy. The source review did not exercise the desktop WebView2 window or native dialogs and printing.
