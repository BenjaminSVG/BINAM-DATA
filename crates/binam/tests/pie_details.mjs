// Circular con «Detalles»: el resaltado distingue pares con el mismo texto. `node --test crates/binam/tests/pie_details.mjs`
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const source = readFileSync(new URL("../web/viz.js", import.meta.url), "utf8");
const slice = (a, b) => source.slice(source.indexOf(a), source.indexOf(b));

test("si dos etiquetas exteriores se pisan, se conserva la del sector mayor", () => {
  const fit = runInNewContext(slice("function fitPieLabels", "/* ---------- treemap") + "fitPieLabels", {});
  const small = { y: 102, lines: 2, sweep: 1, text: "Ropa" };
  const large = { y: 100, lines: 2, sweep: 2, text: "Alimentación" };
  assert.equal(Array.from(fit([small, large], 10, 180), (it) => it.text).join(), "Alimentación");
  assert.equal(fit([{ ...small, y: 130 }, large], 10, 180).length, 2);
});

test("un filtro cruzado solo resalta la porción de su par categoría/detalle", () => {
  const parts = runInNewContext(slice("const hlRatio", "const HL_FADE") + slice("const hlRows", "function catRows") + slice("function pieDetails", "function drawPie") + `
    const q = (rows) => ({ columns: ["Categoría", "Detalle", "Importe"], rows });
    const r = pieDetails(q([["A · B", "C", 10], ["A", "B · C", 20]])), hr = pieDetails(q([["A", "B · C", 20]]));
    const of = hlRows(hr, 1);
    Object.fromEntries(r.rows.map((x) => [x[1], of(x, x[1])]));
  `, { bl: String });
  assert.deepEqual({ ...parts }, { 10: 0, 20: 1 });
});
