# Binam Data roadmap

Goal: an open-source (MIT) tool that behaves like Power BI Desktop, interface included, with Power Query (M) and DAX.
Rule: every behavior claim is checked against the real engine (DAX: ADOMD oracle; M: Microsoft.Data.Mashup oracle) or against reference captures of Desktop kept outside the repo (`private/ref/`, never published).
Provenance: the repository includes ports of code Microsoft published under the MIT license, and part of the format compatibility work used static analysis of installed binaries (see TRADEMARKS.md and THIRD_PARTY_NOTICES.md). No Microsoft binaries or sample data are included.

## Architecture decisions
- Rust is the single source of truth for M, DAX, model and persistence. The browser UI is a client of the JSON API. Rust->WASM only if measured latency or offline use needs it.
- Own SVG renderers behind one shared "visual contract" (data query + format object + interaction events). No charting dependency: ~40 visuals share the same axis/legend/label/tooltip primitives.
- Every report object has a stable id and a format object (`objects` per visual, like Desktop's Format pane sections). Interactions are commands (undo/redo, persistence and tests share them).
- Temporal values: integer ticks (100 ns) in `pq_m` (pending refactor; today f64 seconds, 4 known diffs).
- Connectors share one capability interface: schema, preview, refresh, cancel, credential reference. Credentials never in project files.

## Milestones (each is a release gate; DAX and M oracle suites keep passing)
| # | Deliverable | Acceptance |
|---|---|---|
| M1 | Parity contract: reference captures of Desktop (`private/ref`), workflow list, fixtures | Captures at fixed size; checklist per screen |
| M2 | Shell like Desktop: title bar, ribbon tabs/groups, left nav (Informe/Tabla/Modelo/DAX/TMDL), Filtros + Visualizaciones + Datos panes, page tabs, status bar with zoom | Playwright flows; side-by-side screenshot review |
| M3 | Visualizations pane: Build/Format/Analytics, full icon grid, well buckets (Eje, Valores, Leyenda...), Format sections per visual | Format object round-trips in project file |
| M4 | Visuals by usage: bars/columns/line/area/combo/ribbon/waterfall/funnel/scatter/pie/donut/treemap/map/gauge/KPI/card/multi-row card/table/matrix/slicer/decomposition | Golden series per visual vs DAX query results |
| M5 | Filters pane (visual/page/report, basic/advanced/top N), drill, tooltips, bookmarks, themes, edit interactions | Playwright journeys |
| M6 | Model view: diagram, drag relationships, cardinality/direction, properties pane, hierarchies, calculated columns/tables | Relationship + DAX oracle cases |
| M7 | Power Query editor like Desktop: ribbon (Inicio/Transformar/Agregar columna/Vista), queries pane, formula bar, applied steps, column quality/distribution/profile, merge/append dialogs, parameters, navigator | UI steps generate editable M; results equal Mashup oracle |
| M8 | M depth: type system, metadata, culture, ticks, BinaryFormat, remaining ~290 library functions | Doc-example corpus ratchet to 0; own corpus 0 |
| M9 | Connectors: CSV/Text, Excel (xlsx), JSON, XML, Web, Folder, SQL (one driver), ODBC; refresh with cancel | Fixture refresh tests |
| M10 | DAX authoring: autocomplete, format, diagnostics, INFO.*, visual calculations, quick measures | Parser/editor cases; ADOMD oracle |
| M11 | Interchange: PBIP/PBIR import-export first; `.pbix` read via the supported route; undo/redo, autosave, packaging, docs | Open fixtures without loss; diagnostics for unsupported content |

## Not feasible (said plainly)
Pixel-identical UI across versions/fonts/DPI; VertiPaq performance on very large models; the closed service (publish, gateway, Copilot, dataflows); proprietary custom visuals.
