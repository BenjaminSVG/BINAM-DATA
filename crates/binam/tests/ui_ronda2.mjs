// Ronda manual contra Desktop, segunda tanda (notes/68): node ui_ronda2.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge)
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
ctx.setDefaultTimeout(10000);
const errors = [];
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const eq = (got, want, msg) => check(JSON.stringify(got) === JSON.stringify(want), msg + " " + JSON.stringify(got));
const p = await ctx.newPage();
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch { /* sin almacenamiento */ } });
p.on("pageerror", (e) => errors.push(String(e)));
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]');
await Promise.all([p.waitForResponse((r) => r.url().endsWith("/api/report")), p.click('[data-act="sample"]')]);
await p.waitForSelector(".visual .card-val", { timeout: 20000 });

/* ---------- R119: orden por defecto ---------- */
const order = (type, groups) => p.evaluate(([type, groups]) => queryFor({ type, fields: { groups, values: [{ type: "measure", name: "Ventas" }] }, format: {} }).order ?? null, [type, groups]);
for (const type of ["column", "stackcol", "pctcol"])
  eq(await order(type, [{ table: "Productos", column: "Categoria" }]), { col: 1, desc: true }, `R119 ${type} nuevo: valor descendente`);
eq(await order("column", [{ table: "Ventas", column: "Fecha" }]), null, "R119 columnas sobre fechas: eje continuo, sin reordenar");
const reopened = (type, qextra = {}) => p.evaluate(([type, qextra]) => queryFor({ type, pbi: { visualType: type, qextra }, fields: { groups: [{ table: "Productos", column: "Categoria" }], values: [{ type: "measure", name: "Ventas" }] }, format: {} }).order ?? null, [type, qextra]);
for (const type of ["bar", "column"])
  eq(await reopened(type), null, `R119 ${type} reabierto sin orden guardado: por categoría`);
eq(await reopened("bar", { sortDefinition: { sort: [{ field: { Measure: { Expression: { SourceRef: { Entity: "Ventas" } }, Property: "Ventas" } }, direction: "Descending" }] } }), { col: 1, desc: true }, "R119 reabierto con orden guardado: se respeta");

/* ---------- R82: Aplicar y Vista previa desactivados también a la vista ---------- */
await p.click('#leftnav [data-view="tmdl"]'); await p.waitForSelector("#tmdl-text");
for (const id of ["#tmdl-apply", "#tmdl-prev"])
  eq(await p.locator(id).evaluate((e) => [e.disabled, getComputedStyle(e).color]), [true, "rgb(161, 159, 157)"], `R82 ${id} en gris con solo comentarios`);
await p.click('#leftnav [data-view="report"]');

/* ---------- R121: página nueva ---------- */
await p.evaluate(() => { S.report.pages = [S.report.pages[0], { id: "enie", name: "Enie", visuals: [] }]; S.report.pages[0].name = "Página 1"; addPage(); });
eq(await p.evaluate(() => page().name), "Página 2", "R121 primer número libre");
check(await p.getByText("Creación de objetos visuales con sus datos").isVisible(), "R121 la página vacía explica cómo crear visuales");
await p.evaluate(() => { S.page = 0; renderAll(); });
eq(await p.getByText("Creación de objetos visuales con sus datos").count(), 0, "R121 con visuales no hay ayuda");

/* ---------- R102: obtención de detalles en el panel, no en el menú de página ---------- */
await p.locator("#pagebar .pg").first().click({ button: "right" });
await p.waitForSelector(".ix-menu");
eq(await p.locator(".ix-menu").getByText("Usar como obtención de detalles").count(), 0, "R102 el menú de página no la ofrece");
await p.keyboard.press("Escape");
await p.evaluate(() => { S.sel = null; S.vtab = "build"; renderAll(); });
const drop = (f) => p.evaluate((f) => { const dt = new DataTransfer(); dt.setData("text/plain", JSON.stringify(f)); document.querySelector('[data-well="drillthrough"]').dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true })); }, f);
await drop({ kind: "column", table: "Productos", column: "Categoria" });
eq(await p.evaluate(() => [page().drillthrough?.table, page().drillthrough?.column]), ["Productos", "Categoria"], "R102 soltar un campo en el pozo crea la obtención de detalles");
await p.click('[data-well="drillthrough"] [title="Quitar"]');
eq(await p.evaluate(() => page().drillthrough ?? null), null, "R102 quitar el último campo la desactiva");

/* ---------- R63: barras de desplazamiento sobrantes ---------- */
await p.evaluate(() => { S.report.pages[0].name = "Página 1"; S.page = 0; addPage(); });
const mk = (type, fields, extra) => p.evaluate(([type, fields, extra]) => { const v = addVisual(type); Object.assign(v.fields, fields); Object.assign(v, extra); renderCanvas(); return v.id; }, [type, fields, extra]);
{
  const rows = Array.from({ length: 5 }, (_, i) => ["Día " + i, 10 + i]);
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows } });
  await p.route("**/api/query", fake);
  const id = await mk("column", { groups: [{ table: "Productos", column: "Categoria" }], values: [{ type: "measure", name: "Ventas" }] }, { w: 1.7, h: 3, format: { xAxis: { show: false }, yAxis: { show: false }, title: { show: false } } });
  await p.locator(`.visual[data-id="${id}"] svg.vz rect`).first().waitFor();
  eq(await p.locator(`.visual[data-id="${id}"] .xscroll`).count(), 0, "R63 minigráfico sin eje de categorías: sin barra de desplazamiento");
  await p.unroute("**/api/query", fake);
}
{
  const id = await mk("table", { groups: [{ table: "Productos", column: "Categoria" }], values: [{ type: "measure", name: "Ventas" }] }, { w: 6, h: 9 });
  const body = p.locator(`.visual[data-id="${id}"] .vb`);
  await body.locator("tbody td").first().waitFor();
  // alto justo: la tabla cabe, pero no con todo el relleno inferior
  await p.evaluate((id) => { const v = visual(id), e = document.querySelector(`.visual[data-id="${id}"]`), vb = e.querySelector(".vb"); const need = vb.querySelector("table").offsetHeight + parseFloat(getComputedStyle(vb).paddingTop) + 2; v.h += (need - vb.clientHeight) / ROW_H; renderCanvas(); }, id);
  await p.waitForTimeout(1500);
  eq(await body.evaluate((e) => e.scrollHeight - e.clientHeight), 0, "R63 matriz que cabe: el relleno no provoca barra");
}

/* ---------- R62: imagen de red que no se carga ---------- */
eq(await p.evaluate(() => EL.remoteImage("https://ejemplo.invalid/a.png", "x").title), "Imagen externa no cargada: la red está desactivada", "R62 el hueco dice por qué está gris");

/* ---------- R68: «Ajustar a la página» nunca deja barras ---------- */
await p.evaluate(() => { S.page = 0; page().visuals = []; page().size = { type: "custom", w: 1920, h: 1080 }; S.z = null; renderAll(); });
const sobra = [];
for (const [width, height] of [[1600, 1000], [1536, 824], [1536, 830], [1280, 702], [1366, 768], [1920, 1003]]) {
  await p.setViewportSize({ width, height }); await p.waitForTimeout(300);
  const o = await p.evaluate(() => { const w = document.querySelector("#canvaswrap"); return [w.scrollWidth - w.clientWidth, w.scrollHeight - w.clientHeight]; });
  if (o[0] > 0 || o[1] > 0) sobra.push([width, height, ...o]);
}
eq(sobra, [], "R68 sin barras a ningún tamaño de ventana");
await p.setViewportSize({ width: 1600, height: 1000 });

/* ---------- R93: color condicional sin caso que cumplir ---------- */
{
  const fake = (route) => route.fulfill({ json: { columns: ["M"], rows: [] } });
  await p.route("**/api/query", fake);
  const id = await p.evaluate(() => { addPage(); const lit = (Value) => ({ Literal: { Value } }); const v = addVisual("shape"); delete v.fill;
    v.pbi = { visualType: "shape", objects: { shape: [{ properties: { tileShape: { expr: lit("'rectangle'") } } }], fill: [{ properties: { transparency: { expr: lit("43D") }, fillColor: { solid: { color: { expr: { Conditional: { Cases: [{ Condition: { Comparison: { ComparisonKind: 3, Left: { Measure: { Property: "Ventas" } }, Right: lit("0D") } }, Value: lit("'#efb5b9'") }] } } } } } } }] } }; renderCanvas(); return v.id; });
  await p.waitForTimeout(1500);
  const got = await p.evaluate((id) => [document.querySelector(`.visual[data-id="${id}"] g[fill]`).getAttribute("fill"), hexA(themeColors()?.[0] || "#2F80ED", 1 - 43 / 100)], id);
  eq(got[0], got[1], "R93 medida en blanco: color por defecto del tema, no transparente");
  await p.unroute("**/api/query", fake);
}

eq(errors, [], "sin errores de consola");
console.log(`${pass} passed, ${fail} failed`);
await b.close();
