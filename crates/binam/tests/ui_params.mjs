// Parámetro nuevo (Intervalo numérico / Campos), medido en Desktop 2.159 (notes/14-parametros-medido.md): node ui_params.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { if (/\/(hier)\.js/.test(e.stack || "")) return; /* script ajeno en curso */ errors.push(String(e)); console.log("PAGEERR", e.stack); });
const bodies = [];
p.on("request", (r) => { if (r.method() === "POST" && /\/api\/query$/.test(r.url())) bodies.push(JSON.parse(r.postData() || "{}")); });
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const model = async () => (await p.request.get(url + "/api/model")).json();

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
const nVis0 = await p.evaluate(() => page().visuals.length);

/* ---- cinta y menú ---- */
await p.click('#menutabs [data-tab="Modelado"]');
const btn = p.locator('#ribbon [data-act="newparam"]');
check((await btn.count()) === 1 && /Parámetro\s*nuevo/.test(await btn.innerText()), "Modelado > Parámetros: «Parámetro nuevo» con acción propia (ya no es stub)");
check(/actúen como variables/.test((await btn.getAttribute("title")) || ""), "tooltip medido en Desktop");
await btn.click();
await p.waitForSelector('.mdl-menu[data-menu="newparam"]');
check(JSON.stringify(await p.locator('.mdl-menu[data-menu="newparam"] button').allInnerTexts()) === JSON.stringify(["Intervalo numérico", "Campos"]), "menú: «Intervalo numérico» y «Campos» (textos de Desktop)");

/* ---- diálogo Intervalo numérico: valores por defecto de Desktop ---- */
await p.click('.mdl-menu[data-menu="newparam"] >> text=Intervalo numérico');
await p.waitForSelector(".pm-dlg");
const t0 = await p.locator(".pm-dlg").innerText();
check(/Parámetros/.test(t0) && /Agregue parámetros a objetos visuales y expresiones DAX/.test(t0) && /Más información/.test(t0) && /¿Qué ajustará la variable\?/.test(t0), "diálogo «Parámetros»: título, descripción y pregunta");
check((await p.inputValue("#pm-name")) === "Parámetro" && (await p.inputValue("#pm-min")) === "0" && (await p.inputValue("#pm-max")) === "20" && (await p.inputValue("#pm-step")) === "1" && (await p.inputValue("#pm-def")) === "", "valores por defecto: Parámetro, 0, 20, 1, valor predeterminado vacío");
check(JSON.stringify(await p.locator("#pm-type option").allInnerTexts()) === JSON.stringify(["Número entero", "Número decimal", "Número decimal fijo"]) && (await p.locator("#pm-type").inputValue()) === "int", "Tipo de datos: entero (por defecto), decimal, decimal fijo");
check(await p.locator("#pm-slicer").isChecked() && /Agregar segmentación en esta página/.test(t0) && /Crear/.test(t0) && /Cancelar/.test(t0), "«Agregar segmentación en esta página» marcada; botones Crear / Cancelar");

/* ---- crear decimal con segmentador ---- */
await p.selectOption("#pm-type", "float");
await p.fill("#pm-name", "Descuento");
await p.fill("#pm-max", "1"); await p.fill("#pm-step", "0.1"); await p.fill("#pm-def", "0.5");
await p.click("#pm-create");
await p.waitForSelector(".pm-dlg", { state: "detached" });
await settle(800);
let m = await model();
const tb = m.tables.find((x) => x.name === "Descuento");
check(!!tb && tb.columns.length === 1 && tb.columns[0].name === "Descuento", "tabla «Descuento» con una columna «Descuento»");
const ms = m.measures.find((x) => x.name === "Valor de Descuento");
check(!!ms && ms.expression === "SELECTEDVALUE('Descuento'[Descuento], 0.5)", "medida «Valor de Descuento» = SELECTEDVALUE('Descuento'[Descuento], 0.5) (como Desktop)");
let vis = await p.evaluate(() => page().visuals.filter((v) => v.type === "slicer" && v.fields.groups[0] && v.fields.groups[0].table === "Descuento").map((v) => ({ style: v.format.slicer.style, title: v.format.title.text })));
check(vis.length === 1 && vis[0].style === "slider" && vis[0].title === "Descuento", "segmentador de control deslizante añadido a la página");
await p.waitForSelector('.visual .slicer.slider input[type=range]');
check((await p.locator(".visual .slicer.slider input[type=range]").count()) === 1, "el segmentador se dibuja con un solo control");

/* ---- panel Datos: el parámetro como en Desktop ---- */
await p.click("#fieldsearch").catch(() => {});
const tbl = p.locator('#fieldtree .tbl.param', { hasText: "Descuento" });
check((await tbl.count()) === 1, "panel Datos: la tabla del parámetro se marca como parámetro");
await tbl.locator(".thead").click();
check((await tbl.locator(".field .fname").allInnerTexts()).join("|") === "Descuento|Valor de Descuento", "panel Datos: columna «Descuento» y medida «Valor de Descuento» dentro de la tabla");

/* ---- el valor del segmentador gobierna la medida (0.3 coincide gracias al redondeo de la serie) ---- */
await p.evaluate(() => { const v = addVisual("card"); addField({ kind: "measure", name: "Valor de Descuento" }, v); });
await settle(800);
check((await p.locator(".visual .card-val").last().innerText()).replace(",", ".") === "0.5", "sin selección la medida da el valor predeterminado (0,5)");
await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "slicer" && x.fields.groups[0].table === "Descuento"); v.selected = [0.3]; saveReport(); renderCanvas(); });
await settle(800);
check((await p.locator(".visual .card-val").last().innerText()).replace(",", ".") === "0.3", "con el segmentador en 0,3 la medida devuelve 0,3 (filtro por flotante exacto)");

/* ---- entero sin segmentador; el valor predeterminado vacío no inventa nada ---- */
await p.click('#menutabs [data-tab="Modelado"]'); await p.click('#ribbon [data-act="newparam"]'); await p.click('.mdl-menu[data-menu="newparam"] >> text=Intervalo numérico');
await p.waitForSelector(".pm-dlg");
check((await p.inputValue("#pm-name")) === "Parámetro", "el nombre propuesto sigue siendo «Parámetro»");
await p.uncheck("#pm-slicer"); await p.click("#pm-create");
await p.waitForSelector(".pm-dlg", { state: "detached" }); await settle(500);
m = await model();
const mi = m.measures.find((x) => x.name === "Valor de Parámetro");
check(!!m.tables.find((x) => x.name === "Parámetro") && mi && mi.expression === "SELECTEDVALUE('Parámetro'[Parámetro])" && m.meta.measures["Valor de Parámetro"].fmt.s === "0", "entero: SELECTEDVALUE sin valor predeterminado y formato «0»");
check((await p.evaluate(() => page().visuals.filter((v) => v.type === "slicer" && v.fields.groups[0].table === "Parámetro").length)) === 0, "sin marcar la casilla no se crea segmentador");
await p.click('#menutabs [data-tab="Modelado"]'); await p.click('#ribbon [data-act="newparam"]'); await p.click('.mdl-menu[data-menu="newparam"] >> text=Intervalo numérico');
await p.waitForSelector(".pm-dlg");
check((await p.inputValue("#pm-name")) === "Parámetro 2", "un segundo parámetro propone «Parámetro 2»");
await p.fill("#pm-min", "5"); await p.fill("#pm-max", "1"); await p.click("#pm-create");
check(/mínimo debe ser menor/i.test(await p.locator(".pm-err").innerText()), "mínimo mayor que máximo: mensaje de error en el diálogo");
await p.click("#pm-cancel");
await p.waitForSelector(".pm-dlg", { state: "detached" });

/* ---- diálogo Campos ---- */
await p.click('#menutabs [data-tab="Modelado"]'); await p.click('#ribbon [data-act="newparam"]'); await p.click('.mdl-menu[data-menu="newparam"] >> text=Campos');
await p.waitForSelector(".pm-dlg");
check((await p.locator("#pm-kind").inputValue()) === "fields", "«Campos» abre el diálogo de campos");
const t1 = await p.locator(".pm-dlg").innerText();
check(/Agregar y reordenar campos/.test(t1) && /Seleccionar campos de la sección Campos/.test(t1) && (await p.locator("#pm-q").getAttribute("placeholder")) === "Buscar", "textos: «Agregar y reordenar campos», marcador y «Buscar»");
check(await p.locator("#pm-create").isDisabled(), "Crear desactivado sin campos");
await p.click('.pm-th:has-text("Ventas")');
await p.click('.pm-fi[data-field="Ventas.Unidades"] input');
await p.click('.pm-fi[data-field="Ventas.Margen"] input');
check((await p.locator(".pm-chip").allInnerTexts()).map((x) => x.split("\n")[0].replace(/[↑↓✕\s]+$/, "")).join("|") === "Unidades|Margen", "los campos se listan en el orden de selección");
await p.locator(".pm-chip", { hasText: "Margen" }).locator(".pm-up").click();
check((await p.locator(".pm-chip").first().innerText()).startsWith("Margen"), "reordenar con ↑");
check(await p.locator("#pm-create").isEnabled(), "Crear se activa con campos");
await p.fill("#pm-name", "Medidas");
await p.click("#pm-create");
await p.waitForSelector(".pm-dlg", { state: "detached" }); await settle(800);
m = await model();
const mt = m.tables.find((x) => x.name === "Medidas");
check(!!mt && mt.columns.map((c) => c.name).join("|") === "Medidas|Medidas Campos|Medidas Orden", "tabla «Medidas» con columnas Medidas / Medidas Campos / Medidas Orden (como Desktop es-ES)");
const tr = await (await p.request.get(url + "/api/table?name=Medidas")).json();
check(JSON.stringify(tr.rows.map((r) => [r[0], r[1], r[2]])) === JSON.stringify([["Margen", "'Ventas'[Margen]", 0], ["Unidades", "'Ventas'[Unidades]", 1]]), "filas: etiqueta, NAMEOF('Ventas'[Margen]) y orden");
check(m.meta.cols["Medidas[Medidas Campos]"].hidden === true && m.meta.cols["Medidas[Medidas Orden]"].hidden === true, "columnas auxiliares ocultas");
vis = await p.evaluate(() => page().visuals.filter((v) => v.type === "slicer" && v.fields.groups[0].table === "Medidas").map((v) => v.format.slicer.style));
check(vis.length === 1 && vis[0] === "list", "segmentador de lista sobre la columna del parámetro");
const fcols = await p.locator("#fieldtree .tbl.param", { hasText: "Medidas" }).locator(".field .fname").allInnerTexts();
check(fcols.join("|") === "Medidas", "panel Datos (vista informe): solo la columna visible; las auxiliares ocultas");

await settle(800);
const slTxt = await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "slicer" && x.fields.groups[0].table === "Medidas"); return document.querySelector(`.visual[data-id="${v.id}"]`).innerText; });
check(/Margen/.test(slTxt) && /Unidades/.test(slTxt) && !/vacío/.test(slTxt), "el segmentador del parámetro lista las etiquetas (Margen, Unidades), en el orden de «Medidas Orden»");

/* ---- {param} en visuales: ya no hay «consulta inválida» ---- */
await p.evaluate(() => {
  const v = addVisual("column");
  addField({ kind: "column", table: "Productos", column: "Categoria", type: "text" }, v);
  addField({ kind: "column", table: "Medidas", column: "Medidas", type: "text" }, v);
});
await settle(1000);
const pv = await p.evaluate(() => { const v = page().visuals[page().visuals.length - 1]; return { values: v.fields.values, groups: v.fields.groups }; });
check(pv.values.length === 1 && pv.values[0].type === "param" && pv.values[0].table === "Medidas", "al soltar el campo del parámetro va a Valores como {param}");
const qb = bodies.filter((x) => (x.measures || []).some((q) => q.param === "Medidas")).pop();
check(!!qb && qb.groups[0][1] === "Categoria", "la consulta del visual lleva {param:'Medidas'}");
check(!(await p.locator(".visual", { hasText: "consulta inválida" }).count()), "ningún visual dice «consulta inválida»");
const colsAll = await p.evaluate(async (q) => { const r = await fetch("/api/query", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(q) }); return (await r.json()).columns; }, { groups: [["Productos", "Categoria"]], measures: [{ param: "Medidas" }] });
check(colsAll.join("|") === "Categoria|Margen|Unidades", "sin selección el parámetro entrega todos los campos en el orden definido");
await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "slicer" && x.fields.groups[0].table === "Medidas"); v.selected = ["Unidades"]; saveReport(); renderCanvas(); });
await settle(1000);
const colsOne = await p.evaluate(async () => { const v = page().visuals.find((x) => x.type === "column" && x.fields.values[0] && x.fields.values[0].type === "param"); const q = queryFor(v); const f = filtersFor(v); const r = await fetch("/api/query", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ...q, filters: f }) }); return (await r.json()).columns; });
check(colsOne.join("|") === "Categoria|Unidades", "el segmentador del parámetro elige el campo mostrado");
check(await p.evaluate(() => page().visuals.length) > nVis0, "los visuales y segmentadores quedan en la página");
await p.screenshot({ path: out + "/params.png" });
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} pass, ${fail} fail`);
await b.close();
