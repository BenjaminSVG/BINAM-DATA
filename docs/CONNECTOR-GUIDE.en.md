# Binam Data connector guide

Connect `binam-data-mcp.exe` to Claude Code, Claude Desktop, or Codex to build reports, query figures, and work with local Excel, text, and report files using natural language.

The Spanish guide records automated connector tests. A full session with a real AI model is still pending. See [What remains untested](#9-what-remains-untested).

## 1. Prerequisites

Install Binam Data using `BinamData-Setup.exe`. The portable package extracts to a temporary folder that it removes on exit.

| Installation scope | Connector path |
|---|---|
| Current user | `%LOCALAPPDATA%\Programs\Binam Data\binam-data-mcp.exe` |
| All users | `%ProgramFiles%\Binam Data\binam-data-mcp.exe` |

Leave the connector beside `BinamData.exe` and `binam-data-convert.exe`. It uses the application to open reports and the converter to work with PBIX and PBIT formats.

## 2. Set up Claude Code, Claude Desktop, or Codex

Run the following in PowerShell. Substitute your installation path if needed. The command prints configuration for that executable and makes no changes.

~~~powershell
& "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe" --configurar
~~~

### Claude Code

Run this command in PowerShell with your installation path.

~~~powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
~~~

### Claude Desktop

1. Open `%APPDATA%\Claude\claude_desktop_config.json`. Create it if needed.
2. Add the `binam-data` entry under `mcpServers`. If other connectors are present, retain their entries and separate them with commas. Match `command` to your installation path.
3. Save the file and restart Claude Desktop.

~~~json
{
  "mcpServers": {
    "binam-data": {
      "command": "C:\\Program Files\\Binam Data\\binam-data-mcp.exe",
      "args": []
    }
  }
}
~~~

### Codex

Register the connector in PowerShell using your installation path. Check that `binam-data` appears in the list, then start a new Codex session. [Codex MCP documentation](https://developers.openai.com/codex/mcp/)

~~~powershell
codex mcp add binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
codex mcp list
~~~

### Connector options

Append options to the Claude Code or Codex command, or add them as separate strings in the Claude Desktop `args` array.

| Option | Effect |
|---|---|
| `--carpeta <path>` | Adds a permitted read and write folder. The first folder becomes the default save location. Repeat for more folders. |
| `--solo-esquema` | Returns structure only. Disables `run_dax` and omits row counts, sample values, and blank counts. |
| `--ocultar "Table[Column]"` | Marks a column as sensitive for file-based use, for example with CSV or Excel. Repeat for more columns. Use in-app marks for the open-window connection. |

### Optional skill for Claude Code and Codex

~~~powershell
& "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe" --instalar-skill
~~~

This installs the bundled Spanish skill for Claude Code and preserves an existing modified skill. To install manually, choose [English](../skills/binam-data/SKILL.en.md) or [Spanish](../skills/binam-data/SKILL.md) and save the file as `SKILL.md` at one of the paths below. Review any differences before replacing an existing copy.

| Client | Skill path |
|---|---|
| Claude Code | `$CLAUDE_CONFIG_DIR\skills\binam-data\SKILL.md` or `~\.claude\skills\binam-data\SKILL.md` |
| Codex | `~\.agents\skills\binam-data\SKILL.md` for your account or `.agents\skills\binam-data\SKILL.md` in the repository |

Try asking “Open this CSV and verify total sales by region.” In Codex, use `$binam-data` to invoke the skill explicitly. Claude Desktop can use the connector through its MCP configuration.

## 3. Allowed folders and OneDrive

| Action | Default folders | Formats |
|---|---|---|
| Read | Documents, Desktop, Downloads, and Documents' `Binam Data` folder | `.xlsx`, `.csv`, `.tsv`, `.binam`, legacy `.openbi`, `.pbix`, `.pbit` |
| Write | Documents' `Binam Data` folder | `.binam`, `.pbix` |

- The connector asks Windows for the actual Documents, Desktop, and Downloads folders. If Windows redirects them to OneDrive, the connector uses the redirected paths. The path check accepts OneDrive placeholders. Opening cloud-only files is untested.
- To allow another local folder, pass an existing absolute path such as `--carpeta "D:\Reports"`.
- The connector rejects relative paths, network paths, mapped network drives, alternate data streams, symbolic links, and junctions anywhere in the path.
- If you omit the save path, the connector creates a new file in the default folder. It appends `(2)`, `(3)`, and so on when a name is taken.

## 4. Example requests

1. Open `ventas.xlsx` from Documents and tell me how much we sold by region.
2. Open `ventas.csv` from Downloads. Create a total sales measure and a Summary page with a card, a line chart by date, a column chart by region, and a region slicer. Save the report and open it in Binam Data.
3. Open `mi_informe.binam` and list its tables, columns, measures, and pages without making changes.
4. In `mi_informe.binam`, create an Average Order measure in the Ventas table. Format it as currency and add a short description.
5. In Ventas, create a calculated column named Margin that subtracts cost from amount. Tell me how many values are blank.
6. Relate Ventas[IdCliente] to Clientes[IdCliente].
7. Open `informe.pbix` from Documents, add a Customers page with a detail table, and save it under a new name in Documents' Binam Data folder.
8. Add `objetivos.csv` from Downloads to the file-based project you have open and check that it appears in the schema.
9. Open only the Ventas and Objetivos sheets from `presupuesto.xlsx` and query their totals.
10. Connect to my open Binam Data window and add a summary page with three cards and a bar chart by category.

## 5. Edit an open report and undo changes

1. Open your report in Binam Data.
2. Open **Options (Opciones)** with the **Settings (Configuración)** gear on the top bar. You can also use **Options and settings (Opciones y configuración)** in **File (Archivo)** or on the start screen.
3. Select **AI assistant (Asistente IA)**.
4. Under **Your own AI (MCP) (Tu propia IA (MCP))**, turn on **Allow your AI to work in this window (MCP) (Permitir que tu IA trabaje en esta ventana (MCP))**. It starts off.
5. Look for **Your AI can change this report (MCP) (Tu IA puede cambiar este informe (MCP))** in the bottom right.
6. Ask the AI to connect using `connect_window`.

You open and save files in Binam Data while the connector is attached. Supported changes to measures, columns, relationships, pages, and visuals appear in report view with an undo notice. Press Ctrl+Z or choose **Undo (Deshacer)** to undo, and press Ctrl+Y to redo.

Binam Data checks each pending change before applying it. If you turn off access, switch reports, or change the model first, the window can reject the pending change. Use new names for edits that would otherwise replace existing items.

Turn off the switch or close Binam Data to disconnect. The application removes the temporary `%APPDATA%\Binam Data\mcp-session.json` session file on normal shutdown or when access is disabled. The file contains the local port and a separate connector token. If the response contains `"aplicado": false`, the window did not confirm the change within 30 seconds. Ask the AI to check the schema before retrying.

## 6. Sensitive columns and permissions

### Mark sensitive columns

Mark columns before connecting the AI. Save the project to keep the marks.

- In **Model view (Vista de modelo)**, select the column. In **Properties (Propiedades)** > **General**, turn on **Sensitive column (do not send to AI) (Columna sensible (no enviar a la IA))**.
- In the **Data (Datos)** pane or model view, right-click the column and choose **Mark as sensitive (Marcar como sensible)**. To remove it, choose **Remove sensitive mark (Quitar marca de sensible)**.

Protected columns show **Sensitive (Sensible)**. If a mark refers to a column that no longer exists, look for **Mark for a column that no longer exists (Marca de una columna que ya no existe)** in the column properties and select **Remove mark (Quitar marca)**. For unmarked source files, use `--ocultar` in file-based mode.

Protection can cover columns with the same name across tables, derived columns, and dependent measures. This includes dependencies through `CALENDARAUTO`. It can also redact short titles and report or page names that contain a marked value of at least two characters as a whole word. A transformation whose dependencies cannot be traced can hide an entire table.

Source files and saved or exported reports can still contain the values. Avoid typing sensitive values into titles, filters, formulas, or chat. Reformatted, split, or shortened values can escape redaction. Changing a mark has no effect on data already sent.

### Grant save and replacement permissions

Under **Options (Opciones)** > **Security (Seguridad)**, each of these switches starts off. Enabling one opens a dialog with **Cancel (Cancelar)** and **Confirm (Confirmar)**. Only the user can enable them.

- **Allow the MCP connector to save sensitive data (Permitir que el conector MCP guarde datos sensibles)** opens **Save sensitive data through MCP (Guardar datos sensibles por MCP)**. Saving a project with marked columns also requires explicit confirmation in the save request.
- **Allow the MCP connector to replace files (Permitir que el conector MCP reemplace archivos)** opens **Replace files through MCP (Reemplazar archivos por MCP)**. Enable it to replace a `.binam` file outside the current session's owned files. The connector saves a `.bak` first. It can replace a `.pbix` only if the session created it and the file remains unchanged.

## 7. What the AI provider receives

Binam Data has no accounts or telemetry. The connector communicates with the AI client over standard input and output and uses local HTTP to connect to an open window. Data it returns to the client is subject to that client's provider privacy policy. See [Binam Data's privacy policy](../PRIVACY.md).

- By default, the connector returns model structure, including names, types, measure expressions, relationships, page names, and visual definitions with valid references. It can return table row counts, short titles, sample measure values, calculated column blank counts, and aggregate `run_dax` results. The row limit for those results is 50 by default and 200 at most. It omits raw source rows as a data export, M queries, and credentials.
- With `--solo-esquema`, the connector omits counts and sample values and disables `run_dax`.
- The connector labels file content such as names, cell values, titles, and messages as data. Use AI on reports from sources you trust.

## 8. Troubleshooting

| Problem | What to do |
|---|---|
| The connector executable is missing | Install with `BinamData-Setup.exe`. Check the folder for your installation scope. |
| Binam Data is missing in Claude Desktop | Check the commas and doubled backslashes in the JSON configuration. Restart Claude Desktop. |
| The path is outside the allowed folders | Move the file to Documents, Desktop, or Downloads, or add a local folder with `--carpeta`. |
| The path check rejects a network location or a link | Use a local copy with no network path, mapped drive, symbolic link, or junction in its path. |
| The extension is unsupported | Use the formats in [Allowed folders and OneDrive](#3-allowed-folders-and-onedrive). |
| A template needs source confirmation | Open the PBIT in Binam Data, review and confirm the sources, then save as `.binam`. |
| The converter is missing or PBIX save fails | Install the full application and leave the executables together. You can also save as `.binam`. |
| No Binam Data window allows MCP | Open Binam Data and enable the switch under **Options (Opciones)** > **AI assistant (Asistente IA)**. |
| The connector reports unsaved changes, or rejects `--ocultar` in window mode | Save before switching projects or connecting. Remove `--ocultar` for window mode and mark sensitive columns in the application. |
| A replacement or a sensitive save is blocked | Use a new name for a replacement conflict, or check the relevant permission in **Options (Opciones)** > **Security (Seguridad)**. |
| The file is too large | Use a smaller file. Limits include 512 MiB on disk, 1 GiB expanded, and 20 million cells for CSV and Excel. |
| CSV values do not refresh | Import the file again if you need new values. The connector stores the CSV data inside the report. |

## 9. What remains untested

The Spanish guide records the following gaps.

- Setup and the ten example requests with a real model in Claude Code or Claude Desktop.
- Open-window editing in the desktop WebView2 window. Automated browser coverage exercises enabling access, applying changes, undoing, and disabling access.
- The replacement permission dialog in automated UI tests. The network settings test covers the sensitive-save permission.
- OneDrive files that are only in the cloud.

File-based DAX evaluation has a 30-second deadline and a 2 GiB memory budget. Calculated columns have a 20-second deadline and the same memory budget. File loading has a 120-second deadline and a 4 GiB memory budget. Cancellation during PBIX decoding and equivalent limits for open-window edits remain pending.

Binam Data is independent of Microsoft. Power BI and DAX are Microsoft trademarks. See [Trademarks](../TRADEMARKS.md).
