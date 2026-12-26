![Binam Data](docs/img/portada.svg)

# Binam Data
<p align="center">Prepare data, build a model, and design reports on your own computer.</p>

[Español](README.md) · [<kbd>MIT license</kbd>](LICENSE) · [User guide](docs/USER-GUIDE.en.md) · [Connector guide](docs/CONNECTOR-GUIDE.en.md) · [Release notes in Spanish](docs/NOTAS-DE-VERSION.md)

Binam Data is an open-source desktop application for data analysis. Import a spreadsheet, transform its data, relate tables, and explore the results in an interactive report.

> **Version 0.1.0 is in preparation.** The installation steps apply once release files are available. See the build instructions to use the current source.

![Sales report with charts and filters](docs/img/informe-ventas.png)

## What you can do

- Import data from spreadsheets, CSV, JSON, Parquet (including Brotli), or SQLite and transform it with the M query editor.
- Relate tables, create DAX measures, and try queries in DAX query view.
- Create pages with charts, tables, matrices, filters, and offline maps. You can enable online basemaps.
- Save your work as `.binam` and exchange reports or models in formats such as PBIP, TMDL, BIM, PBIX, and PBIT, depending on the file and operation.
- Schedule refreshes for a report saved on your computer.

![Query editor with data preview](docs/img/editor-consultas.png)

![Data model with tables and relationships](docs/img/modelo-relaciones.png)

## Install on Windows

1. Use 64-bit Windows 10 or 11 with the WebView2 Runtime. If the runtime is missing, the installer offers to open its download page.
2. Download `BinamData-Setup.exe` and `SHA256SUMS.txt` for the same release from [GitHub Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases). Download `BinamData-portable.exe` if you prefer to run the application without installing it.
3. Open PowerShell in your downloads folder and check SHA-256. For the portable build, substitute its filename in the second command.

   ```powershell
   Get-Content .\SHA256SUMS.txt
   Get-FileHash .\BinamData-Setup.exe -Algorithm SHA256
   ```

   Compare the `Hash` field with the line for the same file in `SHA256SUMS.txt`. Letter case does not matter. Discard the file if the values differ. Get the checksum from the official channel. A match checks integrity against that checksum.
4. Run the file you verified. The packaging scripts produce unsigned installers by default, so Windows may show a SmartScreen warning. In Setup, select the current-user option to install without administrator rights. Open **Binam Data** from the Start menu. The portable executable opens the app directly.

## Getting started

1. Open **Obtener datos** (Get data) and select **Datos de ejemplo** (Sample data), or import your own spreadsheet or CSV file.
2. In report view, add a chart and drag fields from your tables onto the visual.
3. Save the project as `.binam` to continue editing later.

The [user guide](docs/GUIA-USUARIO.md) covers data preparation, relationships, and scheduled refresh.

## MCP connector

`BinamData-Setup.exe` installs `binam-data-mcp.exe` alongside the application. Configure it in an MCP-compatible client to query model structure and aggregate figures. Enable access to the open window from Options. Use `--solo-esquema` to restrict the connector to schema information. Read the [connector guide](docs/GUIA-CONECTOR.md) and [privacy notice](PRIVACY.md) before sharing data with your AI client.

## Status and limitations

- Binam Data runs locally. Cloud publishing and shared workspaces are unavailable.
- Format, visual, DAX, and M compatibility is partial. Some PBIX models cannot be decoded. Model export to PBIP, BIM, and TMDL omits data rows. Compatible custom visuals require enabling execution. See the [compatibility record](PARITY.md).
- Remote connections require enabling network access and approving the origin. Some server and authentication combinations are still unverified. See the [release notes](docs/NOTAS-DE-VERSION.md).

Part of the format compatibility work used static analysis of installed binaries for interoperability. Binam Data includes ports of code Microsoft released under the MIT license. See the [third-party notices](THIRD_PARTY_NOTICES.md).

## Build and contribute

On 64-bit Windows, install stable Rust with the MSVC toolchain, Visual Studio's C++ build tools, and NSIS 3. From the repository root, package using the checked-in graphics:

```powershell
.\installer\build-win.ps1 -SkipGraphics
```

Both executables and `SHA256SUMS.txt` are written to `dist\`. To regenerate the graphics, install Python with Pillow and omit `-SkipGraphics`. To run just the server in your browser, use `cargo run --release -p binam --bin binam` and open `http://127.0.0.1:8787`.

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Trademarks](TRADEMARKS.md)
