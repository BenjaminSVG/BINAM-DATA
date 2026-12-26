// Formato dinámico de grupos de cálculo en gráficos, tablas y matrices + subtotales de fila de la matriz (medido en Desktop 2.159, notes/25 §4):
//  - tooltip: cadena dinámica tal cual; etiquetas de datos: cadena + unidades automáticas («9,6 mill.», % tras la unidad); el eje de valores NO cambia
//  - total sobre varios elementos: en blanco; grupo en columnas: sin columna Total (la fila Total conserva el formato de cada columna)
//  - grupo en filas: filas de subtotal y total en blanco
//  - matriz: filas de subtotal por categoría (jerarquía de filas), +/- y totales, con cálculos visuales
// NO medido: orden de los elementos en el total de una tabla con un solo elemento; subtotales con vcalcs de COLUMNS en cada nivel. node ui_fmtdyn.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d|Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const CAT = G("Productos", "Categoria"), PROD = G("Productos", "Producto"), CG = G("Formatos", "Formato");
const mkv = (type, fields, format = {}) => p.evaluate(([type, fields, format]) => { const v = addVisual(type); Object.assign(v.fields, fields); v.format = format; v.x = 0; v.y = 0; v.w = 14; v.h = 9; saveReport(); renderCanvas(); S.sel = v.id; renderViz(); return v.id; }, [type, fields, format]);
const dfv = (x, f) => p.evaluate(([x, f]) => window.dfv(x, f), [x, f]);

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(500);
const cgr = await p.request.post(url + "/api/calcgroup", { data: { name: "Formatos", column: "Formato", discourage: true, items: [{ name: "Four", expr: "SELECTEDMEASURE()", fmt: '"0.0000"' }, { name: "Pct", expr: "SELECTEDMEASURE()", fmt: '"0.0%"' }] } });
check(cgr.ok(), "grupo de cálculo «Formatos» (Four 0.0000, Pct 0.0%) creado");
await p.reload(); await p.waitForSelector("#menutabs .mt"); await settle(1500);
const MEAS = { type: "measure", name: "Ventas" };
const total = (await (await p.request.post(url + "/api/dax", { data: { query: 'EVALUATE ROW("v", [Ventas])' } })).json()).results[0].rows[0][0];

/* ---- helpers de lectura ---- */
const tableOf = (id) => p.evaluate((id) => { const t = document.querySelector('.visual[data-id="' + id + '"] table'); return t ? { head: [...t.querySelectorAll("thead tr")].map((r) => [...r.cells].map((c) => c.innerText.trim())), body: [...t.tBodies[0].rows].map((r) => ({ cls: r.className, cells: [...r.cells].map((c) => c.innerText.trim()) })), foot: t.tFoot ? [...t.tFoot.rows[0].cells].map((c) => c.innerText.trim()) : null } : null; }, id);

/* ---- 1. gráfico de columnas: grupo como serie ---- */
const BAR = await mkv("column", { groups: [CAT], series: [CG], values: [MEAS] }, { labels: { show: true, fontSize: 10 } });
await settle(1500);
const mdl = await p.evaluate(async (id) => { const v = visual(id), r = await api("POST", "/api/query", queryFor(v)); const m = cartModel(v, r, null); return { f: m.series.map((s) => ({ n: s.name, f: [...new Set(s.fmts)], v: s.values.find((x) => x != null) })), nf: (r.fmts || []).length }; }, BAR);
check(mdl.nf > 0 && mdl.f.some((s) => s.n === "Four" && s.f.includes('"0.0000"') || s.f.includes("0.0000")) && mdl.f.some((s) => s.n === "Pct" && s.f.some((x) => /0\.0%/.test(x))), "cartModel lleva los formatos por punto y serie " + JSON.stringify(mdl.f));
const f1 = await p.evaluate(() => { const v = visual(S.sel); return { tip: [fvd(v, 9634772, "Ventas", "0.0000", "tip"), fvd(v, 9634772, "Ventas", "0.0%", "tip")], lab: [fvd(v, 9634772, "Ventas", "0.0000", "lab"), fvd(v, 9634772, "Ventas", "0.0%", "lab"), fvd(v, 500, "Ventas", "0.0000", "lab"), fvd(v, 9634772, "Ventas", null, "lab")] }; });
check(f1.tip[0] === await dfv(9634772, "0.0000") && f1.tip[1] === await dfv(9634772, "0.0%"), "tooltip: cadena dinámica tal cual " + JSON.stringify(f1.tip));
check(f1.lab[0] === "9,6 mill." && f1.lab[1] === "963,5 mill.%" && f1.lab[2] === await dfv(500, "0.0000") && f1.lab[3] === "9,6 mill.", "etiquetas: formato + unidades («9,6 mill.», «963,5 mill.%»), sin unidad bajo 1000, sin formato dinámico = habitual " + JSON.stringify(f1.lab));
// etiquetas reales dibujadas
const labs = await p.evaluate((id) => [...document.querySelectorAll('.visual[data-id="' + id + '"] svg text')].map((t) => t.textContent), BAR);
const hasMill = labs.some((t) => /mill\.%?$/.test(t)), axisTxt = labs.filter((t) => /\d/.test(t) && !/mill\./.test(t));
check(hasMill || total < 1e5, "las etiquetas del gráfico usan unidades «mill.» con el formato dinámico (" + labs.slice(0, 8).join(" | ") + ")");
// tooltip real
const bars = p.locator('.visual[data-id="' + BAR + '"] rect.bar'); const nb = await bars.count();
let tipTxt = ""; for (let i = 0; i < nb && !(/\d[,.]\d{4}/.test(tipTxt) && /\d%/.test(tipTxt)); i++) { await bars.nth(i).hover({ force: true }); await settle(120); tipTxt += " " + (await p.locator(".vtip").innerText()); }
check(/\d[,.]\d{4}/.test(tipTxt) && /\d%/.test(tipTxt), "tooltip real: cada serie con su formato dinámico (" + tipTxt.replace(/\s+/g, " ") + ")");
const axisTicks = await p.evaluate((id) => [...document.querySelectorAll('.visual[data-id="' + id + '"] svg text')].map((t) => t.textContent).filter((t) => /^[\d.,\s]+( k| M)?$/.test(t)), BAR);
check(!axisTicks.some((t) => /,\d{4}$/.test(t)), "eje: marcas sin los 4 decimales del formato dinámico (" + axisTicks.slice(0, 4).join(" | ") + ")");

/* ---- 2. gráfico apilado con el grupo como serie: etiqueta de total en blanco ---- */
const STK = await mkv("stackcol", { groups: [CAT], series: [CG], values: [MEAS] }, { total: { show: true, fontSize: 11 } });
await settle(1500);
const tl = await p.evaluate((id) => [...document.querySelectorAll('.visual[data-id="' + id + '"] .totlabel')].map((t) => t.textContent), STK);
check(tl.length > 0 && tl.every((t) => t === ""), "total sobre varios elementos del grupo: etiqueta en blanco (" + tl.length + " etiquetas)");

/* ---- 3. tabla con el grupo en filas: total en blanco ---- */
const TB = await mkv("table", { groups: [CAT, CG], values: [MEAS] });
await settle(1500);
const tb = await tableOf(TB);
check(tb.foot && tb.foot[0] === "Total" && tb.foot.slice(1).every((x) => x === ""), "tabla con el grupo en filas: fila Total en blanco " + JSON.stringify(tb.foot));
const tf = tb.body.find((r) => r.cells[1] === "Four"), tp = tb.body.find((r) => r.cells[1] === "Pct");
check(tf && /,\d{4}$/.test(tf.cells[2]) && tp && /,\d%$/.test(tp.cells[2]), "celdas con el formato dinámico de su elemento (" + (tf && tf.cells[2]) + ", " + (tp && tp.cells[2]) + ")");

/* ---- 4. matriz con el grupo en columnas: sin columna Total; la fila Total usa el formato de cada columna ---- */
const MX = await mkv("matrix", { groups: [CAT], series: [CG], values: [MEAS] });
await settle(1500);
let mx = await tableOf(MX);
check(!mx.head[0].includes("Total"), "grupo en columnas: no hay columna Total " + JSON.stringify(mx.head[0]));
const fi = mx.head[0].indexOf("Four"), pi = mx.head[0].indexOf("Pct");
check(mx.foot && mx.foot[0] === "Total" && /,\d{4}$/.test(mx.foot[fi]) && /,\d%$/.test(mx.foot[pi]), "fila Total: cada columna con su formato dinámico " + JSON.stringify(mx.foot));
check(mx.body.every((r) => r.cells.length === mx.head[0].length), "filas con el mismo número de celdas que los encabezados");

/* ---- 5. matriz con el grupo en filas: subtotales y total en blanco ---- */
const MR = await mkv("matrix", { groups: [CAT, CG], values: [MEAS] });
await settle(1500);
mx = await tableOf(MR);
check(mx.body.every((r) => r.cls !== "subtotal") && mx.foot && mx.foot.slice(1).every((x) => x === ""), "grupo en filas: sin filas de subtotal con valores y fila Total en blanco");

/* ---- 6. matriz con jerarquía de filas: subtotales por categoría ---- */
const MH = await mkv("matrix", { groups: [CAT, PROD], values: [MEAS] });
await p.evaluate((id) => { visual(id).format = { ...visual(id).format, tbl: { ...visual(id).format?.tbl, stepped: false } }; saveReport(); renderCanvas(); }, MH); // diseño tabular (R138: el compacto se prueba en ui_ronda3)
await settle(1500);
mx = await tableOf(MH);
const subs = mx.body.filter((r) => r.cls.includes("subtotal")), leaf = mx.body.filter((r) => !r.cls.includes("subtotal"));
check(subs.length >= 1 && subs.every((r) => r.cells[1] === "Total" && r.cells[0] === ""), "una fila «Total» por categoría (" + subs.length + ")");
// el subtotal de cada categoría = suma de sus productos (cada texto va con sufijo " M" si procede: comparamos con los valores del motor)
const sums = await p.evaluate(async () => { const r = await api("POST", "/api/query", { groups: [["Productos", "Categoria"]], measures: [{ name: "Ventas" }], filters: [], limit: 100 }); return r.rows.map((x) => [x[0], x[1]]); });
check(sums.length === subs.length, "tantas filas de subtotal como categorías (" + sums.length + ")");
const fvs = await p.evaluate((rows) => rows.map((x) => fv(visual(S.sel), x[1], "Ventas")), sums);
check(subs.every((r, i) => r.cells[2] === fvs[i]), "el subtotal de cada categoría es el valor de la categoría (" + subs.map((r) => r.cells[2]).join(", ") + ")");
check(mx.foot && mx.foot[0] === "Total", "la fila Total final sigue");
// formato de visual: «Subtotales de fila» desactivado quita las filas
await p.evaluate((id) => { const v = visual(id); v.format = { ...(v.format || {}), tbl: { ...((v.format || {}).tbl || {}), rowSub: false } }; saveReport(); renderCanvas(); }, MH);
await settle(1500);
mx = await tableOf(MH);
check(mx.body.every((r) => !r.cls.includes("subtotal")), "«Subtotales de fila» = No: sin filas de subtotal");
await p.evaluate((id) => { const v = visual(id); v.format.tbl.rowSub = true; saveReport(); renderCanvas(); }, MH);
await settle(1500);

/* ---- 7. +/-: contraer una categoría oculta sus productos y su subtotal ---- */
const vis0 = await p.evaluate((id) => [...document.querySelectorAll('.visual[data-id="' + id + '"] table.matrix tbody tr')].filter((r) => r.style.display !== "none").length, MH);
await p.locator('.visual[data-id="' + MH + '"] .ix-pm').first().click(); await settle(1500);
const vis1 = await p.evaluate((id) => [...document.querySelectorAll('.visual[data-id="' + id + '"] table.matrix tbody tr')].filter((r) => r.style.display !== "none").length, MH);
check(vis1 < vis0 && vis1 >= 1, `contraer (−) oculta los productos y el subtotal de la categoría (${vis0} → ${vis1} filas visibles)`);
await p.evaluate((id) => { visual(id).collapsed = []; saveReport(); renderCanvas(); }, MH); await settle(1200);

/* ---- 8. matriz con jerarquía, columnas y cálculo visual: subtotales calculados por el motor ---- */
const MC = await mkv("matrix", { groups: [CAT, PROD], series: [G("Calendario", "Año")], values: [MEAS] });
await p.evaluate((id) => { visual(id).format = { ...visual(id).format, tbl: { ...visual(id).format?.tbl, stepped: false } }; saveReport(); renderCanvas(); }, MC); // diseño tabular (R138: el compacto se prueba en ui_ronda3)
await settle(1500);
await p.evaluate((id) => { const v = visual(id); v.vcalcs = [{ label: "Acum", expr: "RUNNINGSUM([Ventas], COLUMNS)" }]; saveReport(); renderCanvas(); renderViz(); }, MC);
await settle(2000);
mx = await tableOf(MC);
const sc = mx.body.filter((r) => r.cls.includes("subtotal"));
check(sc.length >= 1 && sc.every((r) => r.cells.length === mx.head[0].length - 1 + (mx.head.length > 1 ? 0 : 1) || r.cells.length > 2) && sc.every((r) => r.cells.slice(2).some((x) => x !== "")), "con columnas y cálculo visual los subtotales traen valores del motor (" + sc.length + " filas)");
const accLast = sc[0] && sc[0].cells.filter((x) => x !== "");
check(!!accLast && accLast.length >= 3, "el subtotal rellena las columnas del cálculo " + JSON.stringify(sc[0] && sc[0].cells));

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
await p.screenshot({ path: out + "/fmtdyn.png" });
console.log(`\n${pass} pass, ${fail} fail`);
await b.close();
