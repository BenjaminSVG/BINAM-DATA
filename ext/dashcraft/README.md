# ext/dashcraft - vendored DashCraft crates

Origin: https://github.com/Jxck-S/dashcraft, commit `e66bf87`, taken on 2026-11-14.
License: MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE); Binam Data uses them under MIT.
Copyright (c) 2026 Jack Sweeney and the DashCraft contributors. See NOTICE.

## What was taken

`crates/pbi-model`, `crates/pbi-tmdl`, `crates/pbi-tmsl`, `crates/pbi-pbir`
(source, tests, README/REFERENCES, in-crate test data, `catalog.txt`) plus the
test fixtures they read, under `reference/`:

- `reference/examples/acme-outfitters/` (synthetic example PBIP: TMDL model + 3 PBIR reports)
- `reference/groundtruth/` only `tmdl-probe/`, `recordings/tmdl-*.json`, `corpus/tmdl-*.json`,
  `deviations.json`, `README.md`
- `reference/README.md`

Not taken: app, xtask, the other crates (pbi-core, pbi-m, pbi-dax, pbi-engine, pbi-vertipaq,
pbi-session, pbi-render, pbi-ops, pbi-ai, dashcraft-cli), fuzz, docs, and the Microsoft sample
PBIX/PBIT files (no test of these 4 crates reads them).

## Modifications (all of them)

1. Source files of the 4 crates: none (byte-for-byte copies, copyright headers intact).
2. New `Cargo.toml` (workspace root): `[workspace]` with only these 4 members, and
   `[workspace.package]`, `[workspace.lints]`, `[workspace.dependencies]` reduced to what they use
   (same versions/features as DashCraft's root). `[profile.release]` kept (thin LTO).
3. `Cargo.lock` copied from DashCraft and pruned by Cargo to these crates' dependencies.
4. Added: `README.md`, `NOTICE`, `API.md`.
5. Added the Binam Data-authored member `crates/binam-convert` (see its section below) and listed it in `members`.
6. Fixtures: copied unmodified (subset listed above).

## Why a separate workspace

The crates require `serde_json` with `preserve_order` and `arbitrary_precision` (byte-exact
round trips). Cargo unifies features inside one workspace build, so linking them into the Binam Data
workspace would switch those features on for `dax_eval`, `pq_m` and `binam` and change their JSON
behaviour. Here they live in their own workspace; Binam Data's root `Cargo.toml` (`members =
["crates/*"]`) does not see `ext/`, and no `exclude` is needed. To use them from a binary, build
that binary inside this workspace (add a member), or call it as a separate executable.

## Build and test

```
cd ext/dashcraft
$env:CARGO_TARGET_DIR='C:\w\out\tgt_ext'; $env:RUST_MIN_STACK='268435456'
cargo test --release
```

Tests find fixtures at `$DASHCRAFT_REFERENCE` or `<workspace>/reference`. One test
(`pbi-tmdl` `fixtures.rs`, check against `pbi-m/tests/data/*.m`) prints `SKIP` and passes
because `pbi-m` is not vendored; nothing else is skipped or ignored.

## binam-data-convert (Binam Data code, not DashCraft)

`crates/binam-convert` is written by the Binam Data project (MIT) and is **not** part of the upstream
DashCraft. It is the only member of this workspace that is not a vendored copy; it uses `pbi-model`,
`pbi-tmdl` and `pbi-tmsl` (unmodified) as libraries. It is a separate executable so that Binam Data's own
workspace never links these crates (see "Why a separate workspace").

Phase 2 (semantic model only; no report, no data). Every subcommand prints ONE JSON line on stdout and
logs to stderr:

```
binam-data-convert inspect <path>        {ok, format, entries, model_status, diagnostics}
binam-data-convert import-model <path>   {ok, project, partitions, parameters, summary, ext, diagnostics}
```

Input: a `.pbip` file, a PBIP project folder, a `*.SemanticModel` folder (TMDL `definition/` or
`model.bim`), a bare TMDL folder, or a `model.bim`. `.pbix`/`.pbit`/`.zip` answer exit code 3 for now.
`project` is what `dax_eval::Model::from_case` / `binam::App::open_project` read: tables with columns and
empty `values`, relationships (`from` = many side), measures, `calc_groups`, `info_meta` (hierarchies and
annotations), `meta` (`hierarchies`, `rels`, `tables`, `cols`, `measures`, `roles`), `queries` and `calcs`.
`ext.dc_model` is the full DashCraft model (nothing is lost); `ext.relationships` has the raw cardinality
and filter settings. Exit codes: 0 ok, 2 usage, 3 format not recognised/supported, 4 syntax/JSON, 5 security
limit (16 MiB per file, 64 MiB total, 16 directory levels, symbolic links, paths leaving the project root),
6 I/O, 7 remote model (`byConnection`).

Tests: `cargo test --release -p binam-convert` here, plus the bridge test
`crates/binam/tests/convert_shape.rs` in the Binam Data workspace, which reads the fixture
`crates/binam/tests/data/convert_acme.json` (schema of the synthetic Acme example, regenerated with
`binam-data-convert import-model reference/examples/acme-outfitters/AcmeOutfitters.pbip`).

### Phases 4-6 (report import, PBIP export, endpoint)

- `import-model` also returns `project.report` (pages, visuals, positions, bindings) from the first PBIR report of the project. Only
  visual types and roles verified against the Acme fixtures are mapped (`src/report.rs`, `SPECS`); everything else is a visible
  diagnostic `OBC2xx` (unmapped visual types/fields, filters, formatting kept only for re-export, bookmark state). Nothing is invented.
- `binam-data-convert export-pbip <project.json> <outdir>` writes `<name>.pbip`, `<name>.SemanticModel/` (TMDL via `pbi_tmdl::write_model`) and
  `<name>.Report/` (own PBIR writer). Never overwrites. No data, no .pbix/VertiPaq.
- Binam Data: `POST /api/export_pbip {dir}` (loopback only) and the button "Guardar como PBIP..." in the Guardar como dialog.
- Filters (`src/filters.rs`): report, page and visual `filterConfig`. Verified shape only: `Categorical` on one column with `In` / `Not(In)` of
  string, `5L`, `1.5D` or boolean literals -> Binam Data `basic` / `adv` (`ne`) filters. Anything else (TopN, RelativeDate, Advanced, measures,
  dates) is kept raw under `pbi.unmapped` and written back unchanged (`OBC208/210/211`). Export writes an edited Binam Data filter as PBIR only when it has a
  verified form (basic, `ne` with AND, `eq` with OR); otherwise `OBC305` and it is not exported.
- Formatting: title (text, show, color, bold, size), background (show, color, transparency), border (show, color, radius) and shadow (`dropShadow.show`)
  of `visualContainerObjects`, plus legend (show, position `Top` only) and data labels (show) of the chart `objects` <-> `format`. Fonts and axes do not
  occur in the fixtures and are not mapped; Binam Data values without a verified PBIR form are reported (`OBC306`), never invented. The rest of the container and `objects` is kept verbatim (`OBC207`). Page `pageBinding`/`type`/`visibility`/`visualInteractions`,
  report `settings`, query `sortDefinition`, projections Binam Data has no well for and field renames (`displayName` <-> `alias`) are kept and written back.
- Several reports: a `.pbip` opens one report; sibling `*.Report` folders bound to the same `definition.pbir` model are imported too. The first is
  `project.report` (editable); the rest are `project.reports_extra` (`[{folder, report}]`, `OBC213`) and `export-pbip` writes them all
  (`.pbip` lists every report).
- Interactions: `visualInteractions` (`DataFilter`/`HighlightFilter`/`NoFilter`) <-> `interactions.to[target] = filter|highlight|none` on the source visual;
  unmappable entries stay raw and the list is rebuilt on export (kept, retyped, dropped or appended).
- Bookmarks (`definition/bookmarks`): page (`activeSection`) and slicer selections (`merge`/`remove` of `general.filter`) <-> Binam Data `report.bookmarks`; the
  original file goes back byte-equal while the Binam Data state is untouched (`OBC216`: options such as `applyOnlyToTargetVisuals` and other state kept but not
  applied; `OBC307`/`OBC308` on export of edited bookmarks).
- Custom theme: `StaticResources/RegisteredResources/<file>` `dataColors` (>= 2, first 5) and `background` <-> `report.themeCustom`, like Binam Data's own
  theme import/save; the imported file and `resourcePackages` are written back unchanged while the colours are untouched, an edited theme is written as
  `{name, dataColors, background}` (`OBC215`, `OBC217` for unsupported resource items, `OBC309`).
- Tests: `crates/binam-convert/tests/pbir.rs` (import and import -> export -> import without loss), `tests/pbir_extras.rs` (bookmarks, interactions, theme, extra format, round trip), `tests/pbir_filters.rs` (filters, format, three
  reports, verbatim keep of filters/page binding/sort/projections/container for every Acme page and visual), `crates/binam/tests/convert_load.rs`.
