// Pozos y secciones de Formato medidos en Desktop 2.161 (notes/68 R143-R150): `node --test crates/binam/tests/wells.mjs`
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const source = readFileSync(new URL("../web/charts.js", import.meta.url), "utf8");
const ctx = { TYPES: [], S: {}, window: {}, document: { addEventListener() {}, getElementById: () => ({}) } };
const api = runInNewContext(source + "\n;({ wellsOf, fmtVisual, wellFor, themeColors, pbiTableOrder })", ctx);
const names = (t, v) => [...api.wellsOf(t, v)].filter((w) => !w[4]).map((w) => w[1]);

test("orden y nombres de los pozos", () => {
  assert.deepEqual(names("bar").slice(0, 3), ["Eje Y", "Eje X", "Leyenda"]);
  assert.deepEqual(names("waterfall").slice(0, 3), ["Categoría", "Desglose", "Eje Y"]);
  assert.deepEqual(names("funnel")[0], "Categoría");
  assert.deepEqual(names("scatter").slice(0, 4), ["Valores", "Eje X", "Eje Y", "Leyenda"]);
  assert.deepEqual(names("kpi"), ["Valor", "Eje de tendencia", "Destino"]);
  assert.deepEqual(names("azuremap"), ["Ubicación", "Latitud", "Longitud", "Leyenda", "Tamaño", "Información sobre herramientas", "Id. de ruta de acceso", "Orden de puntos"]);
  assert.deepEqual(names("filledmap"), ["Ubicación", "Leyenda", "Latitud", "Longitud", "Información sobre herramientas"]);
  assert.deepEqual(names("gantt"), ["Tarea o hito", "Iniciar", "Fin", "Progreso", "Categoría", "Columnas", "Información sobre herramientas"]);
  assert.deepEqual(names("slicer", { pbi: { visualType: "listSlicer" } }), ["Valor", "Información sobre herramientas"]);
  assert.deepEqual(names("slicer", { pbi: {} }), ["Campo"]);
  assert.equal(names("line")[2], "Eje Y secundario");
  assert.equal(names("area")[2], "Eje Y secundario");
  assert.ok(!names("stackarea").includes("Eje Y secundario"));
  assert.ok(names("ribbon").includes("Múltiplos pequeños"));
  assert.ok(names("pie").includes("Detalles") && names("donut").includes("Detalles"));
  assert.deepEqual(names("card"), ["Valor", "Categorías", "Información sobre herramientas", "Eje de tendencia (versión preliminar)"]);
  assert.equal(names("keyinf")[2], "Expandir por");
  assert.equal(names("decomp")[2], "Información sobre herramientas");
  assert.equal(names("arcgis").length, 9);
  assert.deepEqual(names("goals"), []);
  assert.deepEqual(names("smart"), []);
  assert.deepEqual(names("slicer", { pbi: { visualType: "advancedSlicerVisual" } }), ["Valor", "Etiqueta de resaltado", "Información sobre herramientas"]);
});

test("una medida marcada no cae en las coordenadas ni en un pozo heredado", () => {
  assert.equal(api.wellFor({ type: "filledmap", fields: {} }, { kind: "measure" })[0], "tooltips");
});

test("un .pbix con el tema base CY y sin colores usa los de Desktop (R156)", () => {
  ctx.S.report = { pbi: { baseTheme: { name: "CY24SU10" } } };
  assert.equal(api.themeColors()[0], "#118DFF");
  ctx.S.report = {};
  assert.equal(api.themeColors(), null);
});

test("se lee el orden guardado por una columna agregada (R155)", () => {
  const sort = { direction: "Descending", field: { Aggregation: { Expression: { Column: { Expression: { SourceRef: { Entity: "V" } }, Property: "n" } } } } };
  const v = { pbi: { qextra: { sortDefinition: { sort: [sort] } } }, fields: { groups: [{ table: "V", column: "a" }], values: [{ type: "agg", table: "V", column: "n" }] } };
  assert.deepEqual({ ...api.pbiTableOrder(v) }, { col: 1, desc: true });
});
