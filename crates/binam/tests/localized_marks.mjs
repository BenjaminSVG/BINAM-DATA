import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const read = (file) => readFileSync(new URL("../web/" + file, import.meta.url), "utf8");
const viz = read("viz.js");
const gantt = viz.slice(viz.indexOf("DRAW.gantt ="), viz.indexOf("/* ---------- gauge"));
const maps = read("maps.js");

test("el cronograma localiza las fechas de las etiquetas emergentes", () => {
  const marks = [];
  const DRAW = {};
  runInNewContext(gantt, {
    DRAW, NUM_LOC: "es-ES", fo: () => true, inner: () => [300],
    extent: ([x]) => [x, x], svg: (_, __, text) => ({ append(...args) { marks.push(...args.map(a => a?.text)); }, text }),
    tx() {}, VZ: { cut: (x) => x }, h() {},
    mk: (...args) => { marks.push(...args[5]()[1].map(([, value]) => value)); return { append: (x) => marks.push(x.text) }; },
  });
  DRAW.gantt({}, { append() {} }, { rows: [["Plan", "2026-12-24", "2026-12-25"]] });
  assert.ok(marks.includes("24/12/26"), JSON.stringify(marks));
  assert.ok(marks.includes("Plan · 24/12/26 – 25/12/26"), JSON.stringify(marks));
});

test("las coordenadas del mapa usan el separador decimal de la interfaz", () => {
  const start = maps.indexOf('    ...(x.lat != null ?');
  const items = maps.slice(start, maps.indexOf("...x.ex.map", start));
  const rows = runInNewContext("[" + items + "]", {
    x: { lat: -25.35, lon: -57.51 },
    nloc: (x, opts) => x.toLocaleString("es-ES", opts),
  });
  assert.equal(rows[0][1], "-25,35");
  assert.equal(rows[1][1], "-57,51");
});
