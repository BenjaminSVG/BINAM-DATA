// «Mostrar valor como» en el pozo de valores: menú por tipo de visual, cálculo en el motor y compatibilidad con show:"pct": node ui_showas.mjs <url> <outdir>
// NO medido contra Desktop: texto exacto de las entradas del menú y qué visuales las ofrecen (notes/16-mostrar-valor-como.md).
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
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 600) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const MEAS = { type: "measure", name: "Ventas" };
const mkv = (type, groups, values, series = []) => p.evaluate(([type, groups, values, series]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; v.fields.series = series; v.x = 0; v.y = 0; v.w = 12; v.h = 8; saveReport(); renderCanvas(); S.sel = v.id; renderViz(); return v.id; }, [type, groups, values, series]);
const chipMenu = async (id) => {
  await p.evaluate((id) => { S.sel = id; renderViz(); }, id); await settle(300);
  await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" }); await settle(300);
};
const menuTxt = async (id) => {
  await chipMenu(id);
  const t = (await p.locator(".ix-menu button").allInnerTexts()).filter((x) => x.includes("Mostrar valor como")).map((x) => x.replace(/^✓ /, "").replace("Mostrar valor como: ", "")).filter((x) => x !== "Ningún cálculo");
  await p.keyboard.press("Escape"); await p.mouse.click(5, 5); await settle(200);
  return t;
};
const Q = (id) => p.evaluate(async (id) => { const v = visual(id); const q = queryFor(v); const r = await api("POST", "/api/query", q); return { q, r }; }, id);

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(500);

const M = await mkv("matrix", [G("Productos", "Categoria")], [MEAS], [G("Calendario", "Año")]); await settle(800);
const T = await mkv("table", [G("Productos", "Categoria")], [MEAS]); await settle(800);
const PI = await mkv("pie", [G("Productos", "Categoria")], [MEAS]); await settle(800);
const mm = await menuTxt(M), mt = await menuTxt(T), mp = await menuTxt(PI);
check(mm.length === 3 && mm.join("|") === "Porcentaje de total general|Porcentaje del total de columna|Porcentaje del total de fila", "matriz: 3 modos medidos en Desktop (" + mm.join("|") + ")");
check(mt.join("|") === "Porcentaje de total general", "tabla: solo Porcentaje de total general (" + mt.join("|") + ")");
check(mp.join("|") === "Porcentaje de total general", "circular: solo Porcentaje de total general (" + mp.join("|") + ")");

/* aplicar desde el menú y comprobar que el motor lo calcula */
await chipMenu(M);
await p.locator(".ix-menu button", { hasText: "Porcentaje del total de columna" }).first().click(); await settle(900);
let { q, r } = await Q(M);
check(await p.evaluate((id) => visual(id).fields.values[0].show === "pctcol", M) && q.measures[0].show === "pctcol" && q.nrow === 1, "menú: «% del total de columna» se guarda y viaja en la consulta (nrow=" + q.nrow + ")");
const years = [...new Set(r.rows.map((x) => x[1]))];
const colSum = (y) => r.rows.filter((x) => x[1] === y).reduce((s, x) => s + x[2], 0);
check(years.length >= 1 && years.every((y) => Math.abs(colSum(y) - 1) < 1e-9), "matriz: cada columna suma 100 % (" + years.length + " años)");
check(await p.evaluate((id) => IX.shownName(visual(id).fields.values[0], "Ventas"), M) === "%TC Ventas", "el nombre de columna lleva el prefijo medido %TC");

/* % de fila: cada fila suma 100 % entre sus columnas */
await p.evaluate((id) => { visual(id).fields.values[0].show = "pctrow"; saveReport(); }, M);
({ q, r } = await Q(M));
const cats = [...new Set(r.rows.map((x) => x[0]))];
check(cats.every((c) => Math.abs(r.rows.filter((x) => x[0] === c).reduce((s, x) => s + x[2], 0) - 1) < 1e-9), "matriz: cada fila suma 100 %");

/* equivalente DAX en el propio motor */
await p.evaluate((id) => { visual(id).fields.values[0].show = "pct"; saveReport(); }, M);
({ q, r } = await Q(M));
const dax = await p.evaluate(async () => (await api("POST", "/api/query", { groups: [["Productos", "Categoria"], ["Calendario", "Año"]], measures: [{ dax: "DIVIDE([Ventas], CALCULATE([Ventas], ALL(Productos[Categoria]), ALL(Calendario[Año])))" }] })).rows);
check(r.rows.length === dax.length && r.rows.every((x, i) => Math.abs(x[2] - dax[i][2]) < 1e-12), "% del total general = DIVIDE(m, CALCULATE(m, ALL)) en el motor");

/* compatibilidad: visual guardado con show:"pct" */
const legacy = await p.evaluate(async () => { const v = addVisual("pie"); v.fields.groups = [{ table: "Productos", column: "Categoria" }]; v.fields.values = [{ type: "measure", name: "Ventas", show: "pct" }]; const r = await api("POST", "/api/query", queryFor(v)); return r.rows.reduce((s, x) => s + x[1], 0); });
check(Math.abs(legacy - 1) < 1e-9, "visual guardado con show:\"pct\" suma 100 %");

/* rango y sin cálculo */
await p.evaluate((id) => { visual(id).fields.values[0].show = "rank"; saveReport(); }, T); // el menú ya no lo ofrece (Desktop no), el motor sí lo calcula
({ q, r } = await Q(T));
check(r.rows.map((x) => x[1]).sort().join() === r.rows.map((_, i) => i + 1).join(), "motor: «rank» da 1..n");
await chipMenu(T);
await p.locator(".ix-menu button", { hasText: "Ningún cálculo" }).first().click(); await settle(500);
check(await p.evaluate((id) => visual(id).fields.values[0].show === undefined, T), "«Ningún cálculo» quita show");
/* medido (notes/21): resultado 0.00 % por defecto; Primero/Último solo en columnas de texto */
check(/^8[,.]33s?%$/.test(await p.evaluate((id) => fv(visual(id), 0.0833333, "%TG Ventas"), T)), "«Mostrar valor como» da formato 0.00 % por defecto");
const ag = await p.evaluate(() => { const cols = S.model.tables.flatMap((t) => t.columns.map((c) => ({ table: t.name, column: c.name, type: c.type }))); const tx = cols.find((c) => c.type === "text"), nu = cols.find((c) => c.type !== "text" && c.type !== "date" && c.type !== "datetime"); return { tx: aggWellFor({ ...tx, agg: "COUNT" }), nu: aggWellFor({ ...nu, agg: "SUM" }), keep: aggWellFor({ ...nu, agg: "FIRST" }) }; });
check(ag.tx.includes("FIRST") && ag.tx.includes("LAST") && !ag.nu.includes("FIRST") && !ag.nu.includes("LAST") && ag.keep.includes("FIRST"), "Primero/Último solo en columnas de texto (AGG_WELL)");
check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 2).join(" | "));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
