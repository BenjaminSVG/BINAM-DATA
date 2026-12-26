import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const source = readFileSync(new URL("../web/viz.js", import.meta.url), "utf8");
const slice = (a, b) => source.slice(source.indexOf(a), source.indexOf(b));
const number = { type: "agg", table: "Ventas", column: "Importe", agg: "sum" };

test("un gráfico con leyenda conserva el formato del campo de valores", () => {
  const output = runInNewContext(slice("function cartModel", "function drawCart") + `
    const v = { type: "bar", fields: { series: [{table: "Ventas", column: "Canal"}], values: [number] } };
    catRows(v, cartModel(v, { columns: ["Categoría", "Canal", "Importe"], rows: [["A", "Web", 19144.5]] }), 0)[0][1]
  `, {
    number, CARTCFG: {}, S: { model: {} }, bl: String, dualAxis: () => false,
    fvd: (_, value, label, format, how, magnitude, field) => value.toLocaleString("es-ES",
      field === number ? { minimumFractionDigits: 2 } : {}),
  });
  assert.equal(output, "19.144,50");
});

test("la información sobre herramientas identifica el panel", () => {
  const listeners = {};
  let rows;
  runInNewContext(slice("function tip(", "/* cat:") + `
    tip({ _panelTip: ["Región", "Sur"] }, node, () => ["Categoría", [["Importe", "20"]]]);
  `, {
    fo: (_, __, key) => key === "show", window: {},
    TIP: { show: (_, __, shown) => { rows = shown; } },
    node: { addEventListener: (event, fn) => { listeners[event] = fn; } },
  });
  listeners.mouseenter({});
  assert.ok(rows.some(([key, value]) => key === "Región" && value === "Sur"));
});
