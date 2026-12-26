// Ronda manual contra Desktop, visuales R129-R142 (notes/68): node ui_ronda3.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge)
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

const G = (table, column) => ({ table, column }), M = { type: "measure", name: "Ventas" };
const CAT = G("Productos", "Categoria"), PROD = G("Productos", "Producto");
const mk = (type, fields, extra = {}) => p.evaluate(([type, fields, extra]) => { const v = addVisual(type); Object.assign(v.fields, fields); Object.assign(v, extra); renderCanvas(); return v.id; }, [type, fields, extra]);
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const fresh = () => p.evaluate(() => { addPage(); });

/* ---------- R133: reabierto sin orden guardado, por categoría (y colores en ese orden) ---------- */
const order = (type, pbi, series = []) => p.evaluate(([type, pbi, series]) => queryFor({ type, pbi, fields: { groups: [{ table: "Productos", column: "Categoria" }], series, values: [{ type: "measure", name: "Ventas" }] }, format: {} }).order ?? null, [type, pbi, series]);
for (const type of ["pie", "donut", "treemap"]) {
  eq(await order(type, { visualType: type }), null, `R133 ${type} reabierto: por categoría`);
  eq(await order(type, undefined), { col: 1, desc: true }, `R133 ${type} nuevo: por valor`);
  eq(await order(type, { visualType: type, qextra: { sortDefinition: { sort: [{ field: { Measure: { Expression: { SourceRef: { Entity: "Ventas" } }, Property: "Ventas" } }, direction: "Descending" }] } } }), { col: 1, desc: true }, `R133 ${type} con orden guardado: se respeta`);
}
const legend = async (id) => (await vis(id).locator(".vlegend .li").allInnerTexts()).map((s) => s.trim()).filter(Boolean);
const sorted = (a) => [...a].sort((x, y) => x.localeCompare(y, "es"));
await fresh();
const fake = (route) => route.fulfill({ json: { columns: ["Producto", "Categoria", "Ventas", "Ventas2"], rows: [["a", "Ropa", 1, 2], ["b", "Muebles", 2, 3], ["c", "Audio", 3, 4]] } });
{
  await p.route("**/api/query", fake);
  const id = await mk("scatter", { groups: [PROD], series: [G("Ventas", "Canal")], x: [M], y: [M] }, { w: 8, h: 9 });
  await vis(id).locator("svg.vz").first().waitFor();
  eq(await legend(id), ["Audio", "Muebles", "Ropa"], "R133 scatter: leyenda y colores por categoría");
  await p.unroute("**/api/query", fake);
}
for (const [type, fields] of [["treemap", { groups: [CAT], series: [PROD], values: [M] }]]) {
  const id = await mk(type, fields, { pbi: { visualType: "treemap" }, format: { legend: { show: true } }, w: 8, h: 9 });
  await vis(id).locator("svg.vz").first().waitFor();
  const names = await legend(id);
  check(names.length > 1 && JSON.stringify(names) === JSON.stringify(sorted(names)), `R133 ${type}: leyenda y colores por categoría ${JSON.stringify(names)}`);
}

/* ---------- R138: matriz de dos niveles, compacta y contraída ---------- */
await fresh();
const MX = await mk("matrix", { groups: [CAT, PROD], values: [M] }, { w: 8, h: 12 });
const rows = () => vis(MX).locator("table.matrix tbody tr").evaluateAll((t) => t.map((r) => [...r.cells].map((c) => c.textContent)));
await vis(MX).locator(".ix-pm").first().waitFor();
const closed = await rows();
eq(await vis(MX).locator("table.matrix thead th").count(), 2, "R138 una sola columna de filas");
check(closed.every((r) => r.length === 2 && r[0].startsWith("+") && r[1] !== "") , "R138 abre contraída con el subtotal en la fila del grupo " + JSON.stringify(closed[0]));
eq(await vis(MX).locator("tfoot td").first().innerText(), "Total", "R138 total general");
await vis(MX).locator(".ix-pm").first().click();
await p.waitForTimeout(1500);
const opened = await rows();
check(opened.length > closed.length && opened[0][0].startsWith("−") && opened[0][1] === closed[0][1] && opened.every((r) => r[0] !== "Total"), "R138 al expandir salen los hijos, sin fila «Total» de grupo");
await vis(MX).locator("tbody tr").nth(1).locator("td").first().click({ button: "right" });
await p.locator(".ix-menu > button", { hasText: "Contraer" }).click();
await p.locator(".ix-menu button", { hasText: "Esta fila" }).click();
await p.waitForTimeout(1500);
eq((await rows()).length, closed.length, "R138 Contraer desde el menú de celda");
const TB = await mk("matrix", { groups: [CAT, PROD], values: [M] }, { format: { tbl: { stepped: false } }, w: 8, h: 12 });
await vis(TB).locator("tr.subtotal").first().waitFor();
eq(await vis(TB).locator("table.matrix thead th").count(), 3, "R138 sin diseño compacto: una columna por nivel");

/* ---------- R129: títulos de eje, pocas marcas y «160 mil» ---------- */
await fresh();
{
  const rows = [["a", 52000], ["b", 158000]];
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows } });
  await p.route("**/api/query", fake);
  const id = await mk("column", { groups: [CAT], values: [M] }, { pbi: { visualType: "clusteredColumnChart" }, w: 8, h: 9 });
  await vis(id).locator("svg.vz rect").first().waitFor();
  const texts = await vis(id).locator("svg.vz text").allTextContents();
  check(texts.includes("Categoria") && texts.includes("Ventas"), "R129 título en los dos ejes " + JSON.stringify(texts));
  const ticks = texts.filter((t) => /^0$| mil$/.test(t));
  check(ticks.length >= 3 && ticks.length <= 6 && texts.every((t) => !t.includes("mill.")), "R129 pocas marcas y en miles " + JSON.stringify(ticks));
  await p.unroute("**/api/query", fake);
}
/* ---------- R130: etiquetas largas giradas y enteras ---------- */
await fresh();
{
  const rows = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"].map((m, i) => [m, 10 + i]);
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows } });
  await p.route("**/api/query", fake);
  const id = await mk("line", { groups: [CAT], values: [M] }, { w: 7, h: 9 });
  await vis(id).locator("svg.vz text").first().waitFor();
  check((await vis(id).locator('svg.vz text[transform^="rotate(-40"]').allTextContents()).includes("septiembre"), "R130 «septiembre» girada y entera");
  await p.unroute("**/api/query", fake);
}
/* ---------- R131: área sin marcadores y sin forzar el cero ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows: [["a", 207000], ["b", 326000]] } });
  await p.route("**/api/query", fake);
  const id = await mk("area", { groups: [CAT], values: [M] }, { w: 8, h: 9 });
  await vis(id).locator("svg.vz polygon").first().waitFor();
  eq(await vis(id).locator("circle.pt").count(), 0, "R131 sin marcadores");
  const texts = await vis(id).locator("svg.vz text").allTextContents();
  check(texts.includes("200 mil") && !texts.includes("0"), "R131 el eje empieza en 200 mil " + JSON.stringify(texts));
  await p.unroute("**/api/query", fake);
}
/* ---------- R132: nombre del campo en la leyenda; circular a la derecha ---------- */
await fresh();
{
  const id = await mk("pie", { groups: [CAT], values: [M] }, { pbi: { visualType: "pieChart" }, w: 9, h: 9 });
  await vis(id).locator(".vlegend .lt").waitFor();
  eq([await vis(id).locator(".vlegend .lt").innerText(), await vis(id).locator(".vlegend").evaluate((e) => e.classList.contains("side"))], ["Categoria", true], "R132 título de leyenda y posición");
}
/* ---------- R134: etiquetas de circular, cascada y embudo ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows: [["a", 5278], ["b", 251]] } });
  await p.route("**/api/query", fake);
  const pie = await mk("pie", { groups: [CAT], values: [M] }, { w: 8, h: 9 }), wf = await mk("waterfall", { groups: [CAT], values: [M] }, { x: 8, w: 8, h: 9 }), fn = await mk("funnel", { groups: [CAT], values: [M] }, { y: 9, w: 8, h: 9 });
  await vis(fn).locator("svg.vz text").first().waitFor();
  check((await vis(pie).locator("svg.vz text").allTextContents()).some((t) => /\(.*%\)/.test(t)), "R134 circular: valor y porcentaje");
  check((await vis(wf).locator("svg.vz text").allTextContents()).every((t) => !t.startsWith("+")), "R134 cascada sin etiquetas");
  check((await vis(fn).locator("svg.vz text").allTextContents()).some((t) => /^5[.,]28 mil/.test(t)), "R134 embudo en miles " + JSON.stringify(await vis(fn).locator("svg.vz text").allTextContents()));
  await p.unroute("**/api/query", fake);
}
/* ---------- R135: treemap de un color por grupo, sin leyenda ni valores ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Producto", "Ventas"], rows: [["E", "Comp", 1360], ["E", "Audio", 650], ["M", "Ofi", 727], ["M", "Salon", 380], ["R", "Adultos", 113], ["R", "Ninos", 86], ["A", "Desp", 29], ["A", "Beb", 27]] } });
  await p.route("**/api/query", fake);
  const id = await mk("treemap", { groups: [CAT], series: [PROD], values: [M] }, { w: 5.5, h: 9 });
  await vis(id).locator("svg.vz rect").first().waitFor();
  eq(await vis(id).locator(".vlegend").count(), 0, "R135 sin leyenda");
  eq(await vis(id).locator("svg.vz rect[fill-opacity]:not([fill-opacity='1'])").count(), 0, "R135 sin tonos por detalle");
  check((await vis(id).locator("svg.vz text").allTextContents()).every((t) => !/\d/.test(t)), "R135 sin valores");
  // medidas del treemap de Desktop en cmp5: 305x247, cuatro grupos
  const boxes = await p.evaluate(() => squarify([2007, 1107, 199, 56], 0, 0, 305, 247).map((r) => r.slice(0, 4).map(Math.round)));
  check(boxes[1][0] === 0 && boxes[1][1] === boxes[0][3] && boxes[2][0] === boxes[0][2] && boxes[3][1] === boxes[2][3], "R135 segundo grupo debajo del primero y los dos pequeños en columna, como en Desktop " + JSON.stringify(boxes));
  await p.unroute("**/api/query", fake);
}
/* ---------- R136: medidor con título, unidades y objetivo junto a la marca ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Ventas", "Objetivo"], rows: [[3369267, 2100000]] } });
  await p.route("**/api/query", fake);
  const id = await mk("gauge", { values: [M], target: [{ type: "measure", name: "Objetivo" }] }, { pbi: { visualType: "gauge" }, w: 8, h: 9 });
  await vis(id).locator(".gauge-val").waitFor();
  eq(await vis(id).locator(".vh").innerText(), "Ventas y Objetivo", "R136 título con todos los valores");
  check(/mill/.test(await vis(id).locator(".gauge-val").textContent()) && /mill/.test(await vis(id).locator(".gauge-target").textContent()), "R136 unidades y objetivo junto a la marca");
  check((await vis(id).locator("svg.vz text").allTextContents()).every((t) => !t.startsWith("Destino")), "R136 sin «Destino:»");
  await p.unroute("**/api/query", fake);
}
/* ---------- R137: KPI con la tendencia a todo el alto y sin nombre de medida ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas", "Objetivo"], rows: [["2025", 900000, 800000], ["2026", 1270505, 1151521]] } });
  await p.route("**/api/query", fake);
  const id = await mk("kpi", { groups: [CAT], values: [M], target: [{ type: "measure", name: "Objetivo" }] }, { w: 8, h: 9 });
  await vis(id).locator(".kpi-val").waitFor();
  eq(await vis(id).locator(".card-lab").count(), 0, "R137 sin nombre de medida");
  check(/mill/.test(await vis(id).locator(".kpi-val").textContent()) && /10[.,]33 %/.test(await vis(id).locator(".kpi-goal").textContent()), "R137 valor en millones y variación con dos decimales");
  check(await vis(id).locator(".kpi-spark").evaluate((s) => Math.min(...[...s.querySelector("polyline").points].map((q) => q.y)) < s.clientHeight * 0.1), "R137 la tendencia llega arriba");
  await p.unroute("**/api/query", fake);
}
/* ---------- R139: columnas ajustadas y enteros sin separador ---------- */
await fresh();
{
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows: [["a", 6000]] } });
  await p.route("**/api/query", fake);
  const id = await mk("table", { groups: [CAT], values: [M] }, { w: 16, h: 6 });
  await vis(id).locator("tbody td").first().waitFor();
  check(await vis(id).locator("table.grid").evaluate((t) => t.offsetWidth < t.parentElement.clientWidth * 0.7), "R139 la tabla no se estira");
  eq(await vis(id).locator("tbody td").nth(1).innerText(), "6000", "R139 entero de medida sin formato");
  await p.unroute("**/api/query", fake);
}
/* ---------- R140: segmentaciones de fecha y de texto ---------- */
await fresh();
{
  const d = await mk("slicer", { groups: [G("Ventas", "Fecha")] }, { format: { slicer: { style: "datepicker" } }, w: 8, h: 6 }), t = await mk("slicer", { groups: [CAT] }, { x: 8, format: { slicer: { style: "input" } }, w: 8, h: 6 });
  await vis(d).locator(".dual input.sl-rng").first().waitFor();
  eq([await vis(d).locator(".dual").count(), await vis(d).locator(".sl-msg").count()], [1, 0], "R140 un carril y sin «No se han aplicado filtros»");
  await vis(t).locator("input.sl-in").waitFor();
  await p.waitForTimeout(500);
  eq(await vis(t).locator(".ix-ss").count(), 0, "R140 texto sin «Buscar»");
}
/* ---------- R141: influyentes con pestañas y pregunta; árbol solo con la raíz ---------- */
await fresh();
{
  const k = await mk("keyinf", { groups: [CAT], values: [M] }, { w: 10, h: 9 }), d = await mk("decomp", { groups: [CAT], values: [M] }, { x: 10, w: 8, h: 9 });
  await vis(k).locator(".kinf-q").waitFor();
  check(/Segmentos principales/.test(await vis(k).locator(".kinf-tabs").innerText()) && (await vis(k).locator(".kinf-q select option:checked").textContent()) === "Aumento", "R141 pestañas y pregunta con «Aumento»");
  await vis(d).locator(".dexp").waitFor();
  eq(await vis(d).locator(".dcol").count(), 1, "R141 el árbol abre solo la raíz");
}
/* ---------- R142: visual vacío con silueta ---------- */
await fresh();
{
  const a = await mk("pie", {}, { w: 6, h: 6 }), c = await mk("table", {}, { x: 6, w: 6, h: 6 });
  eq([await vis(a).locator("svg.silhouette").getAttribute("data-shape"), await vis(c).locator("svg.silhouette").getAttribute("data-shape")], ["pie", "table"], "R142 silueta por tipo");
  check(/Seleccione o arrastre campos para rellenar/.test(await vis(a).locator(".vempty").innerText()), "R142 texto de Desktop");
}
await p.screenshot({ path: `${out}/ronda3.png` });
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
