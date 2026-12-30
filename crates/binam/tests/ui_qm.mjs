// Medida rápida (panel lateral de Inicio > Cálculos y menú de tabla/campo): categorías, zonas, DAX medido, errores de fecha, evaluación.  node ui_qm.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 250) => p.waitForTimeout(ms);
let known = new Set();
const names = () => p.evaluate(() => S.model.measures.map((x) => x.name));
const newest = async () => { const all = await p.evaluate(() => S.model.measures); const m = all.find((x) => !known.has(x.name)); known = new Set(all.map((x) => x.name)); return m; };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.click('#menutabs [data-tab="Inicio"]');

check(await p.locator('.rbtn[data-act="qm"]').count() === 1, "Inicio > Cálculos: Medida rápida es un botón activo");
check(await p.locator("#pane-qm").count() === 0 || await p.locator("#pane-qm").isHidden(), "el panel está cerrado al inicio");
await p.click('.rbtn[data-act="qm"]'); await settle();
check(await p.locator("#pane-qm").isVisible() && await p.locator("#pane-qm h2").innerText() === "Medida rápida", "abre el PANEL lateral «Medida rápida» (no un diálogo)");
check(await p.evaluate(() => document.querySelector("#pane-qm").nextElementSibling.id === "pane-viz"), "el panel queda a la izquierda de Visualizaciones");
check((await p.locator(".qm-copilot").innerText()).includes("AI Chat puede ayudar") && (await p.locator(".qm-hint").innerText()) === "Seleccione un cálculo para crear una medida.", "aviso de AI Chat y texto «Seleccione un cálculo…»");
check((await p.locator("#qm-calc").innerText()).includes("Seleccionar un cálculo") && await p.locator("#qm-go").isDisabled(), "desplegable «Seleccionar un cálculo» y Agregar desactivado");

known = new Set(await names());
await p.click("#qm-calc"); await settle(100);
const cats = await p.locator(".qm-cat").allInnerTexts(), items = await p.locator(".qm-it").allInnerTexts();
check(cats.join("|") === "Agregado por categoría|Filtros|Inteligencia de tiempo|Totales|Operaciones matemáticas|Texto", "6 categorías en el orden medido: " + cats.join("|"));
check(items.length === 27 && items.slice(0, 5).join("|") === "Promedio por categoría|Varianza por categoría|Valor máximo por categoría|Valor mínimo por categoría|Media ponderada por categoría", "27 cálculos (los listados en la nota; la nota dice 24); primeros 5 de Agregado por categoría");
check(items.slice(5, 9).join("|") === "Valor filtrado|Diferencia respecto al valor filtrado|Diferencia porcentual respecto al valor filtrado|Ventas de los nuevos clientes" && items.slice(9, 16).join("|") === "Total anual hasta la fecha|Total trimestral hasta la fecha|Total mensual hasta la fecha|Cambio de año a año|Cambio de trimestre a trimestre|Cambio mes a mes|Media acumulada", "Filtros e Inteligencia de tiempo en orden");
check(items.slice(16).join("|") === "Total acumulado|Total de la categoría (filtros aplicados)|Total de la categoría (filtros no aplicados)|Suma|Resta|Multiplicación|División|Diferencia porcentual|Coeficiente de correlación|Clasificación por estrellas|Lista concatenada de valores", "Totales, Operaciones matemáticas y Texto en orden");

const pick = async (calc) => { if (!await p.locator(".qm-list").count()) await p.click("#qm-calc"); await p.click(`.qm-it[data-calc="${calc}"]`); await settle(80); };
const zone = async (id, f) => { await p.click(`.qm-zone[data-p="${id}"] .qm-add`); await p.click(`.qm-pop [data-f="${f}"]`); await settle(60); };
const dax = (q) => p.evaluate(async (q) => { const r = await fetch("/api/dax", { method: "POST", body: JSON.stringify({ query: q }) }); return { ok: r.ok, j: await r.json() }; }, q);
const evalM = async (name) => { const r = await dax(`EVALUATE ROW("v", [${name}])`); return r.ok && r.j.results?.[0]?.rows?.length === 1 ? { ok: true, v: r.j.results[0].rows[0][0] } : { ok: false, e: JSON.stringify(r.j).slice(0, 200) }; };
const make = async (calc, zones, expect) => {
  await pick(calc);
  for (const [id, f] of Object.entries(zones.z || {})) await zone(id, f);
  for (const [id, v] of Object.entries(zones.n || {})) await p.fill(`.qm-num[data-p="${id}"]`, String(v));
  for (const [id, v] of Object.entries(zones.s || {})) await p.selectOption(`.qm-sel[data-p="${id}"]`, { index: v });
  if (zones.f) { await p.selectOption('.qm-sel[data-p="fltv"]', { label: zones.f }); await settle(60); }
  if (!(await p.locator("#qm-go").isEnabled())) { check(false, `${calc}: Agregar quedó desactivado`); return null; }
  await p.click("#qm-go"); await settle(400);
  const m = await newest();
  const fb = await p.locator("#fb-expr").inputValue().catch(() => "");
  if (expect) { check(m.name === expect.name && m.expression === expect.expr, `${calc}: nombre y DAX medidos (${m.name})`); if (m.expression !== expect.expr) console.log(m.expression); }
  check(fb === m.expression && await p.locator("#fb-name").inputValue() === m.name, `${calc}: fórmula visible y editable en la barra de fórmulas`);
  await p.click("#fb-cancel").catch(() => {});
  const r = await evalM(m.name);
  check(r.ok, `${calc}: EVALUATE devuelve valor sin error (${r.ok ? r.v : r.e})`);
  return m;
};
const V = "Ventas[Descuento]", C = "Productos[Categoria]", Q = "Ventas[Cantidad]";
const T = (s) => s.replace(/\$/g, "'");
await make("Promedio por categoría", { z: { base: V, cat: C } }, { name: "Promedio de Descuento por Categoria", expr: T("AVERAGEX(\n    KEEPFILTERS(VALUES($Productos$[Categoria])),\n    CALCULATE(SUM($Ventas$[Descuento]))\n)") });
await make("Varianza por categoría", { z: { base: V, cat: C } }, { name: "desviación de Descuento por Categoria", expr: T("VARX.P(\n    KEEPFILTERS(VALUES($Productos$[Categoria])),\n    CALCULATE(SUM($Ventas$[Descuento]))\n)") });
await make("Valor máximo por categoría", { z: { base: V, cat: C } }, { name: "Descuento máx. por Categoria", expr: T("MAXX(\n    KEEPFILTERS(VALUES($Productos$[Categoria])),\n    CALCULATE(SUM($Ventas$[Descuento]))\n)") });
await make("Valor mínimo por categoría", { z: { base: V, cat: C } }, { name: "Descuento mín. por Categoria", expr: T("MINX(\n    KEEPFILTERS(VALUES($Productos$[Categoria])),\n    CALCULATE(SUM($Ventas$[Descuento]))\n)") });
await make("Total acumulado", { z: { base: Q, fld: "Ventas[Fecha]" } }, { name: "Total acumulado de Cantidad en Fecha", expr: T("CALCULATE(\n    SUM($Ventas$[Cantidad]),\n    FILTER(\n        ALLSELECTED($Ventas$[Fecha]),\n        ISONORAFTER($Ventas$[Fecha], MAX($Ventas$[Fecha]), DESC)\n    )\n)") });
await make("Total de la categoría (filtros aplicados)", { z: { base: Q, cat: C } }, { name: "Total de Cantidad para Categoria", expr: T("CALCULATE(\n    SUM($Ventas$[Cantidad]),\n    ALLSELECTED($Productos$[Categoria])\n)") });
await make("Suma", { z: { base: Q, b: V } }, { name: "Cantidad más Descuento", expr: T("SUM($Ventas$[Cantidad]) + SUM($Ventas$[Descuento])") });
await make("Resta", { z: { base: Q, b: V } }, { name: "Cantidad menos Descuento", expr: T("SUM($Ventas$[Cantidad]) - SUM($Ventas$[Descuento])") });
await make("Multiplicación", { z: { base: Q, b: V } }, { name: "Cantidad x Descuento", expr: T("SUM($Ventas$[Cantidad]) * SUM($Ventas$[Descuento])") });
await make("División", { z: { base: Q, b: V } }, { name: "Cantidad dividido por Descuento", expr: T("DIVIDE(\n    SUM($Ventas$[Cantidad]),\n    SUM($Ventas$[Descuento])\n)") });
await make("Diferencia porcentual", { z: { base: V, cmp: Q } }, { name: "% de diferencia entre Cantidad y Descuento", expr: T("VAR __BASELINE_VALUE = SUM($Ventas$[Descuento])\nVAR __VALUE_TO_COMPARE = SUM($Ventas$[Cantidad])\nRETURN\n    IF(\n        NOT ISBLANK(__VALUE_TO_COMPARE),\n        DIVIDE(__VALUE_TO_COMPARE - __BASELINE_VALUE, __BASELINE_VALUE)\n    )") });

/* ---- nombre repetido: sufijo numérico; agregación elegida con > ---- */
await pick("Suma");
await zone("base", Q); await zone("b", V);
await p.click('.qm-zone[data-p="base"] .qm-opt'); await p.click('.qm-pop [data-agg="AVERAGE"]');
await p.click("#qm-go"); await settle(300);
const dupM = await newest();
check(dupM.name === "Cantidad más Descuento 2" && dupM.expression.startsWith("AVERAGE('Ventas'[Cantidad])"), "nombre repetido recibe sufijo y la agregación elegida con > se usa en el DAX");
await p.click("#fb-cancel").catch(() => {});

/* ---- validaciones ---- */
await pick("Promedio por categoría");
check(await p.locator('.qm-zone[data-p="base"] .qm-add').innerText() === "Agregar datos", "zonas vacías muestran «Agregar datos»");
await zone("base", V); await p.click('.qm-zone[data-p="base"] .qm-x');
check((await p.locator(".qm-err").first().innerText()) === "Este parámetro es obligatorio." && await p.locator("#qm-go").isDisabled(), "campo obligatorio vacío: mensaje medido y Agregar desactivado");

/* ---- cálculos de tiempo: fecha no principal -> error medido ---- */
await pick("Cambio mes a mes");
check((await p.locator(".qm-desc").innerText()).startsWith("Permite calcular el cambio mes a mes del valor base."), "descripción medida de Cambio mes a mes");
await zone("base", Q); await zone("date", "Calendario[Fecha]");
// Texto visible actualizado por el cambio de marca.
const DERR = "Solo se admiten jerarquías de fechas automáticas o columnas de fecha principales.";
check((await p.locator(".qm-err.red").innerText()).includes(DERR) && await p.locator("#qm-go").isDisabled(), "fecha sin tabla de fechas marcada: error medido y Agregar desactivado");
check(await p.locator('.qm-num[data-p="n"]').inputValue() === "1" && (await p.locator(".qm-lab", { hasText: "Número de períodos" }).count()) === 1, "Número de períodos (1 por defecto)");

/* ---- marcar tabla de fechas y repetir ---- */
await p.evaluate(() => { MDL.setMeta("tables", "Calendario", { date: "Fecha" }); });
await p.click('.qm-zone[data-p="date"] .qm-x');
await zone("date", "Calendario[Fecha]");
check(await p.locator(".qm-err").count() === 0 && await p.locator("#qm-go").isEnabled(), "con una tabla de fechas marcada la columna principal se acepta");
await p.click("#qm-go"); await settle(400);
const m = await newest();
check(/DATEADD\('Calendario'\[Fecha\], -1, MONTH\)/.test(m.expression), "Cambio mes a mes genera DATEADD (DAX no medido)");
await p.click("#fb-cancel").catch(() => {});
const r = await evalM(m.name); check(r.ok, "Cambio mes a mes: EVALUATE sin error (" + (r.ok ? r.v : r.e) + ")");

/* ---- resto de cálculos (DAX no medido o parcialmente medido): deben evaluarse ---- */
const DT = "Calendario[Fecha]";
await make("Total anual hasta la fecha", { z: { base: Q, date: DT } });
await make("Total trimestral hasta la fecha", { z: { base: Q, date: DT } });
await make("Total mensual hasta la fecha", { z: { base: Q, date: DT } });
await make("Cambio de año a año", { z: { base: Q, date: DT } });
await make("Cambio de trimestre a trimestre", { z: { base: Q, date: DT }, n: { n: 2 } });
await make("Media acumulada", { z: { base: Q, date: DT } });
await make("Media ponderada por categoría", { z: { base: V, w: Q, cat: C } });
await make("Valor filtrado", { z: { base: Q, flt: C }, f: "Accesorios" });
await make("Diferencia respecto al valor filtrado", { z: { base: Q, flt: C }, f: "Accesorios" });
await make("Diferencia porcentual respecto al valor filtrado", { z: { base: Q, flt: C }, f: "Accesorios", s: { blank: 1 } });
await make("Ventas de los nuevos clientes", { z: { amt: Q, cust: "Ventas[ClienteID]", date: DT } });
await make("Total de la categoría (filtros no aplicados)", { z: { base: Q, cat: C } });
await make("Coeficiente de correlación", { z: { cat: C, x: Q, y: V } });
await make("Clasificación por estrellas", { z: { base: Q }, n: { stars: 5, lo: 0, hi: 100000 } });
await make("Lista concatenada de valores", { z: { fld: C } });

/* ---- menú de tabla / campo del panel Datos ---- */
await p.click("#qm-close"); await settle(100);
check(await p.locator("#pane-qm").isHidden(), "el botón » cierra el panel");
await p.locator("#fieldtree .thead", { hasText: "Productos" }).click({ button: "right" });
await p.locator(".ix-menu button", { hasText: "Nueva medida rápida" }).click(); await settle(150);
check(await p.locator("#pane-qm").isVisible() && await p.evaluate(() => QM.state.table) === "Productos", "menú de tabla: Nueva medida rápida abre el panel con esa tabla como destino");
await pick("Suma"); await zone("base", Q); await zone("b", V); await p.click("#qm-go"); await settle(300);
check((await newest()).home === "Productos", "la medida se crea en la tabla seleccionada");
await p.click("#fb-cancel").catch(() => {});
await pick("Suma");
const dropped = await p.evaluate(() => { const dt = new DataTransfer(); dt.setData("text/plain", JSON.stringify({ kind: "column", table: "Ventas", column: "Cantidad", type: "number" })); const z = document.querySelector('.qm-zone[data-p="base"]'); z.dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true })); return document.querySelector('.qm-zone[data-p="base"] .qm-fname')?.textContent; });
check(dropped === "Cantidad", "arrastrar un campo desde Datos a la zona lo coloca");
await p.locator("#fieldtree .field").first().click({ button: "right" });
check(await p.locator(".ix-menu button", { hasText: "Nueva medida rápida" }).isEnabled(), "menú de campo: Nueva medida rápida activo");
await p.keyboard.press("Escape");

check(errors.length === 0, "sin errores de consola (" + errors.slice(0, 3).join(" | ") + ")");
await p.screenshot({ path: out + "/qm.png" });
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
