// El pozo Progreso del Gantt llega a la consulta y se pinta dentro de la barra: `node --test crates/binam/tests/gantt.mjs`
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const web = (f) => readFileSync(new URL("../web/" + f, import.meta.url), "utf8");
const viz = web("viz.js");

test("la barra pinta la parte hecha, venga el progreso como 0,25 o como 25", () => {
  const rects = [], node = (tag, attrs) => ({ tag, attrs, append() {} });
  const DRAW = {};
  runInNewContext(viz.slice(viz.indexOf("DRAW.gantt ="), viz.indexOf("/* ---------- gauge")), {
    DRAW, NUM_LOC: "es-ES", bl: (x) => String(x ?? "(En blanco)"), inner: () => [500], fo: () => "#000", extent: (a) => [Math.min(...a), Math.max(...a)],
    tx: () => node(), h: () => node(), VZ: { cut: (s) => s },
    svg: (tag, attrs) => { const n = node(tag, attrs); if (tag === "rect") rects.push(n); return n; },
    mk: () => node(),
  });
  DRAW.gantt({ fields: { values: [{}] } }, { append() {} }, { rows: [["a", "2026-01-01", "2026-01-11", 0.25], ["b", "2026-01-01", "2026-01-11", 25], ["c", "2026-01-01", "2026-01-11", null]] });
  assert.equal(rects.length, 2);
  for (const r of rects) assert.equal(r.attrs.width, (480 - 150) * 0.25);
});

test("la consulta pide la medida del progreso", () => {
  assert.match(web("charts.js"), /date\("startDate", "min"\), \.\.\.date\("endDate", "max"\), \.\.\.vals\.slice\(0, 1\)/);
});

test("sin Fin cada tarea es un rombo, en orden alfabético", () => {
  const marks = [], node = () => ({ append() {} });
  const DRAW = {};
  runInNewContext(viz.slice(viz.indexOf("DRAW.gantt ="), viz.indexOf("/* ---------- gauge")), {
    DRAW, NUM_LOC: "es-ES", bl: (x) => String(x ?? "(En blanco)"), inner: () => [500], fo: () => "#000", extent: (a) => [Math.min(...a), Math.max(...a)],
    tx: node, h: node, VZ: { cut: (s) => s }, svg: node,
    mk: (v, chart, tag, attrs, name) => { marks.push([tag, name]); return node(); },
  });
  DRAW.gantt({ fields: { endDate: [] } }, node(), { rows: [["b", "2026-01-01"], ["a", "2026-02-01"]] });
  assert.deepEqual(marks, [["path", "a"], ["path", "b"]]);
});

test("el eje del Gantt titula los tramos de cada año", () => {
  const years = [], node = () => ({ append() {} });
  const DRAW = {};
  runInNewContext(viz.slice(viz.indexOf("DRAW.gantt ="), viz.indexOf("/* ---------- gauge")), {
    DRAW, NUM_LOC: "es-ES", bl: (x) => String(x ?? "(En blanco)"), inner: () => [500], fo: () => "#000", extent: (a) => [Math.min(...a), Math.max(...a)],
    tx: (x, y, label, options) => { if (options?.cls === "gantt-year") years.push([x, label]); return node(); },
    h: node, VZ: { cut: (s) => s }, svg: node, mk: node,
  });
  DRAW.gantt({}, node(), { rows: [["Tarea", "2025-10-01", "2026-04-01"]] });
  assert.deepEqual(years.map(([, label]) => label), ["2025", "2026"]);
  assert.ok(years[0][0] < years[1][0]);
});
