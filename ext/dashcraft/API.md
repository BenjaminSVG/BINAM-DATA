# API of the vendored crates (for binam-data-convert)

All four crates: edition 2024, no I/O except `pbi_tmdl::load_model_from_dir`. Containers (folder,
ZIP) are the caller's job. Model/report types derive `Debug, Clone, PartialEq, Serialize,
Deserialize` (camelCase JSON). Names are case-insensitive (`pbi_model::names::names_eq`).
Dependency order: pbi-model <- pbi-tmdl, pbi-tmsl, pbi-pbir.

## pbi-model (in-memory model)

- `Model` (semantic): `name, culture, database: Option<Database>, tables: Vec<Table>,
  relationships, expressions: Vec<NamedExpression>` (M queries/parameters)`, query_groups, roles,
  cultures, perspectives, annotations, extra: PropertyBag`. Lookups: `model.table(name)`,
  `model.column(table, col)`, `model.table_mut(name)`.
- `Table`: `name, is_hidden, columns: Vec<Column>, measures: Vec<Measure>, partitions:
  Vec<Partition>, hierarchies, calculation_group: Option<Box<CalculationGroup>>, extra, origin`;
  `Table::new(name)`, `kind()`, `column(n)`, `measure(n)`, `calculated_expression()`.
  `Partition.source: PartitionSource::{M, Calculated, Query, Entity, Unknown}` (`.expression()`);
  `Column.kind: ColumnKind::{Data, Calculated, CalculatedTableColumn, RowNumber}`.
- Report AST: `Report { name, theme, filters, measures, pages: Vec<Page>, active_page }`,
  `Page { name, display_name, width, height, display_option, filters, visuals: Vec<Visual>,
  visual_interactions, objects, is_hidden }`, `Visual { name, visual_type, kind, position,
  projections, sort, filters, objects, container_objects, parent_group_name }`; fields are
  `FieldExpr`, filters `Filter`/`Condition` (resolved table names, not aliases).
- `Document { source, model: Option<Model>, model_status, reports: Vec<Report>, diagnostics }`,
  `Document::new(SourceInfo)`, `assign_ids()`, `find/locate/walk`.
  `Diagnostic::{error,warning,info}(code, msg)`.
- `PropertyBag`/`PropValue`/`Annotation`/`Origin`; `command::{Command, History}` (undo/redo);
  `rewrite::{Rename, renames_between}`.

## pbi-tmdl (TMDL folder `*.SemanticModel/definition/`)

- `load_model(files: &[(String /*rel path*/, String /*text*/)]) -> Result<LoadedModel, TmdlError>`;
  `load_model_from_dir(&Path) -> Result<LoadedModel, TmdlError>` (reads `*.tmdl`, bounded by
  `MAX_FILES` / `MAX_FILE_BYTES`).
- `LoadedModel { model: Model, database: Option<Database>, files: Vec<TmdlFile>, diagnostics }`;
  `loaded.write() -> Vec<(String, String)>` re-emits unchanged files byte for byte.
- Write a model built elsewhere: `write_model(&Model, Option<&Database>) -> Vec<(path, text)>`
  (Desktop layout: `database.tmdl, model.tmdl, expressions.tmdl, relationships.tmdl,
  tables/<t>.tmdl, roles/.., cultures/.., perspectives/..`); `write_model_with(.., WriteOptions
  { line_ending })`, `write_model_preserving(model, db, &files)`.
- CST: `parse_file(path, text) -> Result<TmdlFile, TmdlError>`; `service::diagnostics` for checks.

```rust
// from crates/pbi-tmdl/tests/fixtures.rs
let files = fixture_files(&dir);          // Vec<(rel path, text)> of every .tmdl
let loaded = load_model(&files).unwrap();
assert!(loaded.model.table("Orders").is_some());
let out = loaded.write();                 // unchanged model -> identical files
```

## pbi-tmsl (model.bim / PBIT DataModelSchema)

- Read: `read_bim(&str)`, `read_data_model_schema(&[u8])` (UTF-8/UTF-16, BOM autodetected),
  `read_text(&str, &ReadOptions{source_path})`, `read_bytes(..)` -> `Result<LoadedTmsl, TmslError>`.
- `LoadedTmsl { database_name, compatibility_level, model: Model, diagnostics, format: TmslFormat }`;
  `loaded.write_options()` reproduces the source layout (key order, indent, EOL).
- Write: `write_bim(&Model, Option<&str> name, Option<i64> compat) -> String` (UTF-8),
  `write_data_model_schema(..) -> Vec<u8>` (UTF-16LE, no BOM), `write_text/write_bytes(&Model,
  &WriteOptions)`, `to_json(..) -> serde_json::Value`.
- Also `decode_text`, `detect_encoding`, `encode_text`.

```rust
// from crates/pbi-tmsl/tests/tmsl.rs (acme_round_trips_byte_identically)
let loaded = read_bim(&text).unwrap();
assert_eq!(write_text(&loaded.model, &loaded.write_options()), text);
```

## pbi-pbir (reports)

- `trait FileSource { fn read(&self, path: &str) -> Option<Vec<u8>>; fn list(&self, prefix: &str)
  -> Vec<String>; }` implemented by `MemoryFileSource` (`new()`, `insert(path, bytes)`, collect
  from `(String, Vec<u8>)` pairs) and `SubdirFileSource::new(inner, prefix)`. Paths are relative to
  the `*.Report/` folder, separator `/`; a directory-backed source is the caller's job (see
  `tests/common/mod.rs`, `DirSource`).
- PBIR: `read_pbir(&impl FileSource) -> Result<PbirReport, PbirError>`;
  `PbirReport { definition_pbir, platform, report, version, pages_meta, extensions, pages, themes,
  files: IndexMap<String, PbirFile>, diagnostics }`; `write_pbir(&PbirReport) ->
  Vec<(String, Vec<u8>)>` (byte-identical if unedited); `to_report_ast(&PbirReport) ->
  (pbi_model::Report, Vec<Diagnostic>)`.
- Legacy / PBIX `Report/Layout`: `read_legacy_layout(bytes) -> Result<LegacyReport, PbirError>`
  (UTF-8 or UTF-16LE), `read_legacy_layout_at(bytes, path)`, `legacy_to_report_ast(&LegacyReport)
  -> (Report, Vec<Diagnostic>)`. There is no legacy writer and no AST -> PBIR writer.
- `theme::{ThemeJson, resolve_color, resolve_theme_data_color}`, `objects`, `bookmarks`,
  `json::{JsonStyle, KeyOrder, json_identical}`.

```rust
// from crates/pbi-pbir/tests/roundtrip.rs
let report = read_pbir(&DirSource(folder.clone())).unwrap();
assert!(report.diagnostics.is_empty());
let written = write_pbir(&report);        // (path, bytes), same file set
let (ast, diags) = to_report_ast(&report);
```

## Notes for a converter

- PBIP glue is not in these crates: locate `*.SemanticModel/definition/` (TMDL) or `model.bim`
  (TMSL) and `*.Report/` yourself; `definition.pbir` is parsed into `PbirReport.definition_pbir`.
- TMDL <-> TMSL conversion: `load_model` -> `write_bim` (or `read_bim` -> `write_model`) through the
  shared `Model`; `extra` bags keep unmodeled properties.
- Build the converter inside this workspace (add a member) so the serde_json features match.
