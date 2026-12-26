import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
const read = (file) => readFileSync(new URL("../web/" + file, import.meta.url), "utf8");

test("los valores numéricos genéricos agrupan miles", () => {
  const source = read("app.js");
  const fn = source.slice(source.indexOf("const nloc"), source.indexOf("/* ---------- report helpers"));
  assert.equal(runInNewContext(fn + "fmt(6000)", { NUM_LOC: "es-ES" }), "6.000");
});

test("el porcentaje de un sector usa espacio incluso en visuales importados", () => {
  const source = read("viz.js");
  const start = source.indexOf("  const pctOf", source.indexOf("function drawPie("));
  const sandbox = { total: 1000, v: { pbi: { visualType: "pieChart" } }, visualCulture: () => "es-ES" };
  runInNewContext(read("fmtval.js"), sandbox);
  assert.equal(runInNewContext(source.slice(start, source.indexOf("  const labText", start)) + "pctOf([null, 376])", sandbox), "37,6%");
});
