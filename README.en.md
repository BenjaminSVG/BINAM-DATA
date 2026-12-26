![Binam Data](docs/img/portada.svg)

# Binam Data

<p align="center">Prepare data, build a model, and design reports on your own computer.</p>

<p align="center">
<a href="README.md">Español</a> ·
<a href="#install-on-windows">Install</a> ·
<a href="docs/tutorial/README.md">Tutorial (Spanish)</a> ·
<a href="#mcp-connector-use-it-with-your-ai">MCP connector</a> ·
<a href="#limitations">Limitations</a> ·
<a href="LICENSE">MIT license</a>
</p>

## What it is

Binam Data is an open-source Windows desktop application for data analysis. Import a spreadsheet or another source, clean the data, relate tables, calculate measures, and present the results in an interactive report. It needs no account and sends no telemetry. The interface and most screenshots are in Spanish.

> **Version 0.1.0.** If [Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases) does not list installers yet, you can [build from source](#build-from-source).

![Sales report with cards, charts, slicers, and a table](docs/img/informe-ventas.png)

## What you can do

- **Import** spreadsheets (with suggested tables), CSV, JSON, Parquet (including Brotli), or SQLite.
- **Clean and transform** data in the M query editor with a preview.
- **Model** relationships and create DAX measures and columns, with a view to try queries.
- **Design reports** with charts, tables, matrices, filters, slicers, and offline maps (online basemaps are optional).
- **Save** as `.binam` and exchange reports and models as PBIP, TMDL, BIM, PBIX, and PBIT, depending on the file and operation.
- **Schedule** refreshes for a saved report.
- Use the interface in **light, dark, or system** mode.

### Screenshots

| Query editor | Model and relationships |
|---|---|
| ![Query editor with data preview](docs/img/editor-consultas.png) | ![Data model with tables and relationships](docs/img/modelo-relaciones.png) |

## Install on Windows

You need 64-bit Windows 10 or 11 with the WebView2 Runtime. If it is missing, the installer offers to open its download page.

1. From [GitHub Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases), download `BinamData-Setup.exe` (installer) or `BinamData-portable.exe` (no installation), plus `SHA256SUMS.txt` from the same release.
2. In PowerShell, inside your downloads folder, check the hash (use the other filename for the portable build):

   ```powershell
   Get-Content .\SHA256SUMS.txt
   Get-FileHash .\BinamData-Setup.exe -Algorithm SHA256
   ```

   The `Hash` field must match the line for that file (letter case does not matter). Discard the download if it differs.
3. Run the file. The executables are not code-signed, so SmartScreen may show a warning. In Setup, the current-user option needs no administrator rights.

## Getting started

1. Open **Obtener datos** (Get data) and choose **Datos de ejemplo** (Sample data), or import your own Excel or CSV file.
2. In report view, add a chart and drag fields from your tables onto it.
3. Save the project as `.binam`.

![Creating a column chart, step by step](docs/tutorial/img/06-grafico-1.png)

The [illustrated tutorial](docs/tutorial/README.md) (in Spanish) goes from import to export without any programming, with made-up practice data. See also the [user guide](docs/USER-GUIDE.en.md).

## MCP connector: use it with your AI

The installer includes `binam-data-mcp.exe`, a connector for MCP-compatible clients such as Claude Code or Claude Desktop (the portable build does not work for this). You can ask in plain words to query figures, create measures, relationships, and pages, and save the report. It can also work on the open window, if you enable that in Options, and its changes can be undone with Ctrl+Z.

```powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
```

**Whatever the AI reads is sent to its provider** (model structure and summarized figures). You can mark columns as sensitive or use `--solo-esquema` (schema only). The connector has automated tests but has not yet been tried with a real AI model. Read the [connector guide](docs/CONNECTOR-GUIDE.en.md).

## Limitations

- It runs locally: there is no cloud publishing and there are no shared workspaces. Some cloud-service buttons appear in the interface, but they only say they are unavailable.
- Format, visual, DAX, and M compatibility is **partial**. Some PBIX models cannot be opened.
- The interface rounds integers longer than 16 digits, and Ctrl+Z does not undo a created measure.
- **Select related tables** is only available for SQL Server and SQLite.
- Model export to PBIP, BIM, and TMDL omits data rows.
- DirectQuery has been tested against a simulated server. Validation with a real SQL Server, and scheduled refresh against real web services, is still pending.

See the [compatibility record](PARITY.md) and the [release notes](docs/NOTAS-DE-VERSION.md) (both in Spanish).

## Security and privacy

- Remote connections are off by default: you must enable networking and approve each origin.
- Custom visuals and Python and R scripts are disabled until you enable them. A script runs with your permissions and without a sandbox, so review it first.
- Passwords and keys you choose to save go to Windows Credential Manager, not into the project.

Read the [privacy policy](PRIVACY.md). To report a vulnerability, follow [SECURITY.md](SECURITY.md).

## Build from source

On 64-bit Windows, install stable Rust (MSVC toolchain), Visual Studio's C++ build tools, and NSIS 3. From the repository root:

```powershell
.\installer\build-win.ps1 -SkipGraphics
```

The executables and `SHA256SUMS.txt` are written to `dist\`. To regenerate the graphics, install Python with Pillow and omit `-SkipGraphics`. To run just the server in your browser, use `cargo run --release -p binam --bin binam` and open `http://127.0.0.1:8787`.

## Contributing and legal notices

[Contributing](CONTRIBUTING.md) · [MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Trademarks](TRADEMARKS.md)

Binam Data is an independent project, not affiliated with, sponsored by, or endorsed by Microsoft Corporation. "Power BI" is a trademark of Microsoft Corporation. Part of the format compatibility work used static analysis of installed binaries for interoperability, and the project includes ports of code Microsoft released under the MIT license.
