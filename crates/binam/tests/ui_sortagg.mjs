// Ordenar por columna + Resumen (summarize) + formato de columna en agregaciones implicitas: node ui_sortagg.mjs <url> <outdir>
// Medido contra Desktop: ver notes/11-auditoria-modelo.md filas 1, 6a, 7a. NO medido: texto exacto de la lista «Resumen» en la cinta,
// definicion de Primero/Ultimo, valor de «No resumir» al soltar en un pozo de valores, redondeo de GENERATESERIES de Desktop.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const A = (method, path, body) => p.evaluate(async ([m, u, bd]) => { const r = await fetch(u, { method: m, body: bd == null ? undefined : JSON.stringify(bd) }); let j = null; try { j = await r.json(); } catch {} return { s: r.status, j }; }, [method, path, body]);
const colMeta = (k) => p.evaluate((k) => ((S.model.meta || {}).cols || {})[k] || {}, k);

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(500);

/* ---- motor: clave de orden 1:1 ---- */
let r = await A("POST", "/api/sortby", { table: "Productos", column: "Producto", by: "ProductoID" });
check(r.s === 200, "motor: Producto por ProductoID (1:1) se acepta");
r = await A("POST", "/api/sortby", { table: "Productos", column: "Categoria", by: "Subcategoria" });
check(r.s === 400 && /uno a uno/.test(JSON.stringify(r.j)), "motor: Categoria por Subcategoria (no 1:1) se rechaza con 400");
r = await A("POST", "/api/sortby", { table: "Productos", column: "Subcategoria", by: "Categoria" });
check(r.s === 400, "motor: Subcategoria por Categoria (no 1:1, otro sentido) se rechaza");
r = await A("POST", "/api/sortby", { table: "Productos", column: "Producto", by: "" });
check(r.s === 200, "motor: «Ninguna» limpia la clave");

/* ---- motor: agregaciones nuevas del pozo ---- */
for (const [agg, ok] of [["MEDIAN", 1], ["STDEV", 1], ["VAR", 1], ["FIRST", 1], ["LAST", 1], ["BOGUS", 0]]) {
  const q = await A("POST", "/api/query", { groups: [], measures: [{ agg, table: "Productos", column: "Precio" }] });
  const v = ok && q.s === 200 ? q.j.rows[0][0] : null;
  check(ok ? q.s === 200 && v != null : q.s !== 200, `motor: agregacion ${agg} ${ok ? "= " + v : "rechazada"}`);
}
const med = await A("POST", "/api/query", { groups: [], measures: [{ agg: "MEDIAN", table: "Productos", column: "Precio" }] });
const med2 = await A("POST", "/api/query", { groups: [], measures: [{ dax: "MEDIAN(Productos[Precio])" }] });
check(med.j.rows[0][0] === med2.j.rows[0][0], "motor: MEDIAN del pozo = MEDIAN DAX");

/* ---- what-if: serie redondeada al decimal del incremento ---- */
r = await A("POST", "/api/parameter/whatif", { name: "Desc", min: 0, max: 1, step: 0.1, default: 0.3 });
const sv = await A("POST", "/api/query", { groups: [["Desc", "Desc"]], measures: [] });
const vals = ((sv.j && sv.j.rows) || []).map((x) => x[0]);
check(r.s === 200 && vals.includes(0.3) && vals.every((x) => String(x).length <= 4), "what-if: incremento 0,1 da 0.3 y no 0.30000000000000004 (" + vals.join(",") + ")");

/* ---- UI: Herramientas de columna ---- */
await p.click('#leftnav [data-view="data"]'); await wait(500);
await p.evaluate(() => { S.dataTable = "Productos"; renderAll(); }); await wait(300);
await p.locator("#datapreview th", { hasText: /^Producto$/ }).first().click(); await wait(400);
await p.locator("#menutabs .mt", { hasText: "Herramientas de columna" }).click(); await wait(300);
const btn = (l) => p.locator(`#ribbon .rbtn[aria-label="${l}"]`);
check(await btn("Ordenar por columna").count() === 1 && await btn("Resumen").count() === 1, "cinta: botones «Ordenar por columna» y «Resumen»");
await btn("Ordenar por columna").click(); await wait(200);
let items = await p.locator(".mdl-menu button").allInnerTexts();
check(items[0].startsWith("Ninguna") && items.some((x) => x === "ProductoID") && !items.some((x) => x === "Producto"), "Ordenar por columna: «Ninguna» + columnas de la tabla sin la propia (" + items.join("|") + ")");
await p.locator(".mdl-menu button", { hasText: /^ProductoID$/ }).click(); await wait(500);
check((await colMeta("Productos[Producto]")).sortby === "ProductoID", "Ordenar por columna aplica sortby=ProductoID en el motor");
await btn("Ordenar por columna").click(); await wait(200);
check((await p.locator(".mdl-menu button", { hasText: /^ProductoID/ }).innerText()).includes("✓"), "el menu marca la clave actual");
await p.locator(".mdl-menu button", { hasText: /^Ninguna/ }).click(); await wait(500);
check(!(await colMeta("Productos[Producto]")).sortby, "«Ninguna» quita sortby");
// clave no 1:1 desde la UI: error, sin cambio
await p.locator("#datapreview th", { hasText: /^Categoria$/ }).first().click(); await wait(300);
await btn("Ordenar por columna").click(); await wait(200);
await p.locator(".mdl-menu button", { hasText: /^Subcategoria$/ }).click(); await wait(600);
check(!(await colMeta("Productos[Categoria]")).sortby, "UI: clave no 1:1 no se aplica (el motor responde 400)");

/* ---- Resumen ---- */
await p.locator("#datapreview th", { hasText: /^Precio$/ }).first().click(); await wait(300);
await btn("Resumen").click(); await wait(200);
items = await p.locator(".mdl-menu button").allInnerTexts();
check(items.map((x) => x.replace(" ✓", "")).join("|") === "No resumir|Suma|Promedio|Mínimo|Máximo|Recuento|Recuento (distinto)", "Resumen: lista de opciones (" + items.join("|") + ")");
await p.locator(".mdl-menu button", { hasText: /^Promedio$/ }).click(); await wait(400);
check((await colMeta("Productos[Precio]")).summarize === "average", "Resumen > Promedio guarda summarize=average");
const agg = await p.evaluate(() => { setView("report"); const v = addVisual("card"); const k = wellsOf(v.type).find((w) => w[3] === "val")[0]; place_field(v, k, { table: "Productos", column: "Precio", type: "number" }, 1); return v.fields[k][0].agg; });
check(agg === "AVERAGE", "soltar el campo en un visual respeta summarize=average (agg=" + agg + ")");
await p.click('#leftnav [data-view="data"]'); await wait(400);
await p.locator("#datapreview th", { hasText: /^Precio$/ }).first().click(); await wait(300);
await p.click('#menutabs [data-tab="Herramientas de columna"]');
await btn("Resumen").click(); await wait(200);
await p.locator(".mdl-menu button", { hasText: /^Suma/ }).click(); await wait(300);
const agg2 = await p.evaluate(() => { const v = addVisual("card"); const k = wellsOf(v.type).find((w) => w[3] === "val")[0]; place_field(v, k, { table: "Productos", column: "Precio", type: "number" }, 1); return v.fields[k][0].agg; });
check(agg2 === "SUM", "con summarize=sum se crea SUM");
const wl = await p.evaluate(() => AGG_WELL);
check(["MEDIAN", "STDEV", "VAR", "FIRST", "LAST"].every((a) => wl.includes(a)), "el pozo ofrece Mediana, Desv. estandar, Varianza, Primero y Ultimo");

/* ---- formato de columna en agregaciones implicitas ---- */
const f1 = await p.evaluate(() => { S.model.meta.cols = S.model.meta.cols || {}; S.model.meta.cols["Productos[Precio]"] = { ...S.model.meta.cols["Productos[Precio]"], fmt: { t: "pct", d: 1 } }; return [fmt(0.256, "Suma de Precio"), fmt(0.256, "Promedio de Precio"), fmt(3, "Recuento de Precio")]; });
check(/25,6\s?%/.test(f1[0]) && /25,6\s?%/.test(f1[1]), "el formato de columna (pct) se aplica a Suma/Promedio implicitos (" + f1.slice(0, 2).join(" / ") + ")");
check(!/%/.test(f1[2]), "Recuento no hereda el formato de la columna (" + f1[2] + ")");

/* ---- panel de propiedades de Modelo ---- */
await p.click('#leftnav [data-view="model"]'); await wait(600);
const cell = p.locator('#mdl-diagram .mcard[data-t="Productos"] .mc-r[data-c="Producto"]').first();
await cell.scrollIntoViewIfNeeded().catch(() => {});
const bx = await cell.boundingBox();
if (bx) await p.mouse.click(bx.x + bx.width / 2, bx.y + bx.height / 2);
await wait(500);
check(await p.locator("#pr-sortby").count() === 1 && await p.locator("#pr-summ").count() === 1, "propiedades de columna: «Ordenar por columna» y «Resumir por»");
await p.selectOption("#pr-sortby", "ProductoID"); await wait(500);
check((await colMeta("Productos[Producto]")).sortby === "ProductoID", "propiedades: elegir clave de orden la aplica");
check(await p.evaluate(() => {
  TIP.show({ clientX: 1, clientY: 1 }, "Logistics", [["Category", "Logistics", null, true]], false);
  const ok = TIP.el.textContent === "CategoryLogistics";
  TIP.hide();
  const v = { type:"scatter", pbi:{visualType:"scatterChart"}, fields:{ groups:[{column:"Category"},{column:"Defect"}], series:[{column:"Category"}], x:[{name:"Qty"}], y:[{name:"Reports"}] } };
  return ok && M5.hasHier(v) && pbiAutoTitle(v) === "Qty y Reports por Category";
}), "Dispersión con jerarquía, título visible y tooltip sin repeticiones");
const legacy = await p.evaluate(() => {
  const v = { type: "stackbar", fields: { groups: [{column:"G"}], series:[{column:"S"}], values:[{type:"measure",name:"Total"}] }, pbi: { visualType:"barChart", qextra:{sortDefinition:{sort:[{field:{Measure:{Property:"Total"}}, direction:"Descending"}]}}} };
  const m = cartModel(v, { rows:[["A","z",2],["B","a",3]], columns:["G","S","Total"], categoryOrder:["B","A"] });
  const report = S.report;
  v._pg = page();
  const complete = queryFor(v).limit >= 10000 && m.series[0].name === "a";
  const old = S.model.meta;
  S.model.meta = {cols: {"T[S]": {sortby:"Sort"}}};
  v.fields.series[0].table = "T";
  const ordered = cartModel(v, {rows:[["A","z",2],["B","a",3]], columns:["G","S","Total"]});
  S.model.meta = old;
  if (ordered.series[0].name !== "z") return [];
  S.report = {pbi:{legacyLayout:{baseTheme:null}}};
  const palette = themeColors();
  S.report = report;
  return [complete && pbiTableOrder(v)?.desc, m.cats[0], m.series[0].values[0], hlOn({type:"line",pbi:{visualType:"lineChart"}}), palette?.[0]];
});
check(JSON.stringify(legacy) === JSON.stringify([true,"B",3,false,"#01B8AA"]), "Orden por total con series, líneas filtradas y paleta clásica");
check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 2).join(" | "));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
