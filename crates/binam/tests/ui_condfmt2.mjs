// Formato condicional F4a: gráficos (Color de datos: degradado, reglas, valor de campo), reglas de texto y de fecha en tablas, y textClasses del panel Tema. node ui_condfmt2.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
// OBI_WEB_DIR (opcional): sirve m5.js y pagefmt.js desde disco cuando el binario embebido aún no los lleva (compilación en curso de otros agentes)
if (process.env.OBI_WEB_DIR) for (const f of ["m5.js", "pagefmt.js"]) await p.route("**/" + f, (r) => r.fulfill({ contentType: "text/javascript", body: fs.readFileSync(path.join(process.env.OBI_WEB_DIR, f), "utf8") }));
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await settle(2500);

/* ---------- gráficos ---------- */
const mkChart = (type) => p.evaluate((type) => {
  addPage(); S.page = S.report.pages.length - 1; renderAll();
  const v = addVisual(type);
  Object.assign(v.fields, { groups: [{ table: "Productos", column: "Categoria" }], values: [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }] });
  v.x = 0; v.y = 0; v.w = 12; v.h = 9; saveReport(); renderCanvas(); S.sel = v.id; S.vtab = "build"; renderViz(); return v.id;
}, type);
const fills = (id) => p.evaluate((id) => [...document.querySelectorAll(`.visual[data-id="${id}"] .cf-chart`)].map((e) => e.getAttribute("fill")), id);
const total = (id) => p.evaluate((id) => document.querySelectorAll(`.visual[data-id="${id}"] rect.mk[data-cat], .visual[data-id="${id}"] path.mk[data-cat]`).length, id);
const setCf = (id, cf) => p.evaluate((a) => { const v = visual(a.id); v.cf = a.cf; saveReport(); redrawVisual(v); }, { id, cf });
const colName = "Suma de Cantidad";

let id = await mkChart("column");
await settle(1500);
check((await fills(id)).length === 0, "sin formato condicional el gráfico conserva sus colores");
// menú del campo (pozo Valores) de un gráfico
await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" });
await settle(300);
let items = await p.locator(".ix-menu button").allInnerTexts();
check(items.some((x) => x.includes("Formato condicional: Color de datos")), "menú del campo de un gráfico: «Formato condicional: Color de datos»");
await p.keyboard.press("Escape");
// cuadro y degradado
await p.evaluate((id) => { M5.cfDialog(visual(id), visual(id).fields.values[0], "color"); }, id);
await p.waitForSelector(".ix-dlg");
const labels = await p.locator(".ix-dlg label").allInnerTexts();
check(labels.includes("Estilo de formato") && labels.some((l) => l.startsWith("Mínimo")), "cuadro Color de datos: Estilo de formato, Mínimo/Máximo");
await p.locator('.ix-dlg [data-k="c1"]').fill("#ffffff"); await p.locator('.ix-dlg [data-k="c2"]').fill("#0000ff");
await p.click(".ix-dlg [data-ok]"); await settle(1200);
check((await p.evaluate((id) => visual(id).cf[0].target + "/" + visual(id).cf[0].kind, id)) === "color/scale", "persistido en visual.cf: target color, Degradado");
let f = await fills(id), n = await total(id);
check(n > 1 && f.length === n, "Degradado pinta todas las columnas (" + f.length + "/" + n + ")");
check(new Set(f).size > 1 && f.every((x) => /^#[0-9a-f]{6}$/i.test(x)), "Degradado: colores distintos según el valor");
const mx = await p.evaluate((id) => { const r = []; document.querySelectorAll(`.visual[data-id="${id}"] rect.mk[data-cat]`).forEach((e) => r.push([+e.getAttribute("height"), e.getAttribute("fill")])); return r; }, id);
const tallest = mx.sort((a, c) => c[0] - a[0])[0], shortest = mx[mx.length - 1];
check(tallest[1].toLowerCase() === "#0000ff" && shortest[1].toLowerCase() === "#ffffff", "el valor más alto lleva el color del máximo y el más bajo el del mínimo");
// reglas
await setCf(id, [{ col: colName, kind: "rules", target: "color", empty: "zero", rules: [{ op: ">=", value: 50, unit: "pct", color: "#ff0000" }, { op: "<", value: 50, unit: "pct", color: "#00aa00" }] }]);
await settle(1000);
f = await fills(id);
check(f.length > 1 && f.every((x) => ["#ff0000", "#00aa00"].includes(x)) && new Set(f).size === 2, "Reglas (porcentaje): rojo en la mitad alta, verde en la baja");
await p.screenshot({ path: path.join(out, "condfmt2_column.png") });
// barras horizontales
const idb = await mkChart("bar"); await settle(1200);
await setCf(idb, [{ col: colName, kind: "rules", target: "color", rules: [{ op: ">", value: 0, color: "#ff00ff" }] }]); await settle(1000);
f = await fills(idb);
check(f.length > 0 && f.every((x) => x === "#ff00ff"), "gráfico de barras: Reglas pintan todas las barras");
// sectores
const idp = await mkChart("pie"); await settle(1200);
await setCf(idp, [{ col: colName, kind: "scale", target: "color", c1: "#ffff00", c2: "#ff0000", rules: [] }]); await settle(1000);
f = await fills(idp);
check(f.length > 1 && new Set(f).size > 1, "circular: los sectores se pintan por valor");
// línea: marcadores
const idl = await mkChart("line"); await settle(1200);
await p.evaluate((id) => { visual(id).format.lines = { markers: "on" }; redrawVisual(visual(id)); }, idl); await settle(900); // los marcadores van apagados por defecto (R131)
await setCf(idl, [{ col: colName, kind: "rules", target: "color", rules: [{ op: ">", value: 0, color: "#123456" }] }]); await settle(1000);
const pts = await p.evaluate((id) => [...document.querySelectorAll(`.visual[data-id="${id}"] circle.pt`)].map((e) => e.getAttribute("fill")), idl);
check(pts.length > 0 && pts.every((x) => x === "#123456"), "línea: los marcadores toman el color de la regla (" + pts.length + ")");
// valor de campo: columna base con color hexadecimal
await p.evaluate((idl) => { const v = visual(idl); v.cf = [{ col: "Suma de Cantidad", kind: "field", target: "color", basis: "Suma de Cantidad", rules: [] }]; redrawVisual(v); }, idl); await settle(900);
check((await fills(idl)).length === 0, "Valor de campo con una columna que no es un color: no pinta (sin error)");
// panel Formato: sección de formato condicional del gráfico
await p.evaluate((idl) => { S.sel = idl; S.vtab = "format"; S.fsub = "visual"; S.fopen.add("visual:bars"); S.fopen.add("visual:colors"); S.fopen.add("visual:lines"); renderViz(); /* «Columnas» contiene «Colores» (notes/68 R78) */ }, idl);
await settle(500);
const ui = await p.evaluate(() => { const q = document.querySelector('[data-cf]'); return q ? [...q.querySelectorAll("select")].map((s) => s.getAttribute("data-cf-target") != null ? [...s.options].map((o) => o.textContent).join("|") : null).filter(Boolean) : null; });
check(!!ui && ui.some((x) => x.includes("Color de datos")), "el panel Formato de un gráfico muestra Formato condicional con «Color de datos»" + (ui ? "" : " (sección ausente)"));
// quitar
await setCf(idl, [{ col: colName, kind: "rules", target: "color", rules: [{ op: ">", value: 0, color: "#ff0000" }] }]); await settle(800);
check((await fills(idl)).length > 0, "las reglas pintan antes de quitarlas");
await p.evaluate((idl) => { visual(idl).cf = []; redrawVisual(visual(idl)); }, idl); await settle(900);
check((await fills(idl)).length === 0, "sin reglas el gráfico recupera los colores del tema");

/* ---------- texto y fecha en tablas ---------- */
const tinfo = await p.evaluate(() => {
  const dt = S.model.tables.flatMap((t) => t.columns.filter((c) => c.type === "date").map((c) => [t.name, c.name]))[0] || null;
  return dt;
});
const idt = await p.evaluate((dt) => {
  addPage(); S.page = S.report.pages.length - 1; renderAll();
  const v = addVisual("table");
  Object.assign(v.fields, { groups: [{ table: "Productos", column: "Categoria" }, ...(dt ? [{ table: dt[0], column: dt[1] }] : [])], values: [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }] });
  v.x = 0; v.y = 0; v.w = 12; v.h = 9; saveReport(); renderCanvas(); S.sel = v.id; S.vtab = "build"; renderViz(); return v.id;
}, tinfo);
await settle(1500);
const firstCat = await p.evaluate((id) => document.querySelector(`.visual[data-id="${id}"] tbody tr td`)?.textContent || "", idt);
const needle = firstCat.slice(0, 2).toLowerCase();
await p.locator('#vizpane .well[data-well="groups"] .chip').first().click({ button: "right" }); await settle(300);
items = await p.locator(".ix-menu button").allInnerTexts();
check(items.some((x) => x.includes("por texto o fecha")), "menú del campo de una tabla: formato condicional por texto o fecha");
await p.keyboard.press("Escape");
await p.evaluate((id) => { M5.cfRuleDialog(visual(id), visual(id).fields.groups[0], "bg"); }, idt);
await p.waitForSelector(".ix-dlg");
await p.locator('.ix-dlg [data-k="type"]').selectOption("text"); await p.locator('.ix-dlg [data-k="op"]').selectOption("begins");
await p.locator('.ix-dlg [data-k="value"]').fill(needle); await p.locator('.ix-dlg [data-k="color"]').fill("#ffcc00");
await p.click(".ix-dlg [data-ok]"); await settle(1000);
let rr = await p.evaluate((id) => { const c = visual(id).cf[0]; return c.col + "|" + c.rules[0].type + "|" + c.rules[0].op; }, idt);
check(rr === "Categoria|text|begins", "regla de texto guardada en visual.cf (" + rr + ")");
let tds = await p.evaluate((a) => [...document.querySelectorAll(`.visual[data-id="${a.id}"] tbody tr`)].map((tr) => [tr.children[0].textContent, tr.children[0].style.background]), { id: idt });
const should = tds.filter((x) => x[0].toLowerCase().startsWith(needle)).length, hit = tds.filter((x) => x[1] && /255,\s*204,\s*0|#ffcc00/i.test(x[1])).length;
check(should > 0 && hit === should, "«comienza con»: pinta exactamente las celdas que empiezan por «" + needle + "» (" + hit + "/" + should + ")");
await setCf(idt, [{ col: "Categoria", kind: "rules", target: "font", rules: [{ op: "contains", value: needle, color: "#aa0000", type: "text" }, { op: "ncontains", value: needle, color: "#0000aa", type: "text" }] }]); await settle(900);
const fonts = await p.evaluate((id) => [...document.querySelectorAll(`.visual[data-id="${id}"] tbody tr`)].map((tr) => tr.children[0].style.color), idt);
check(fonts.length > 0 && fonts.every((x) => /rgb\(170, 0, 0\)|rgb\(0, 0, 170\)/.test(x)), "contiene / no contiene cubren todas las filas (color de fuente)");
if (tinfo) {
  const dcol = tinfo[1];
  const { dates, locale } = await p.evaluate((id) => ({
    dates: [...document.querySelectorAll(`.visual[data-id="${id}"] tbody tr`)].map((tr) => tr.children[1].textContent),
    locale: NUM_LOC,
  }), idt);
  const regional = new Intl.DateTimeFormat(locale, { timeZone: "UTC", day: "2-digit", month: "2-digit", year: "numeric" });
  const order = regional.formatToParts(new Date("2024-12-31")).filter((part) => part.type !== "literal").map((part) => part.type);
  const sample = dates.find((date) => date.match(/\d+/g)?.length === 3);
  const parts = sample?.match(/\d+/g);
  const iso = parts && ["year", "month", "day"].map((type) => parts[order.indexOf(type)]).join("-");
  const day = new Date(iso + "T00:00:00Z");
  const recognized = Number.isFinite(day.getTime()) && regional.format(day) === sample;
  check(recognized, "la tabla muestra fechas en formato regional (" + sample + ")");
  if (recognized) {
    await setCf(idt, [{ col: dcol, kind: "rules", target: "bg", empty: "none", rules: [{ type: "date", op: ">=", value: iso, op2: "<=", value2: iso, color: "#00ff00" }] }]); await settle(900);
    const res = await p.evaluate((a) => [...document.querySelectorAll(`.visual[data-id="${a.id}"] tbody tr`)].map((tr) => [tr.children[1].textContent, tr.children[1].style.background]), { id: idt });
    const want = dates.filter((date) => date === sample).length;
    const painted = res.filter((x) => /0,\s*255,\s*0|#00ff00/i.test(x[1]));
    check(want > 0 && painted.length === want && painted.every(([date]) => date === sample), "regla de fecha (entre dos fechas iguales): solo pinta " + sample + " (" + painted.length + "/" + want + ")");
  }
} else console.log("INFO sin columna de fecha en el modelo de ejemplo: regla de fecha solo cubierta por la prueba pura");
// puras: motor de reglas
const pure = await p.evaluate(() => {
  const mk = (rules, x) => { const v = { type: "table", fields: { values: [], groups: [] }, cf: [{ col: "c", kind: "rules", target: "bg", rules }] }; const body = document.createElement("div"); body.innerHTML = "<table><tbody><tr><td>x</td></tr></tbody></table>"; M5.after(v, body, { columns: ["c"], rows: [[x]] }); return body.querySelector("td").style.background; };
  return [mk([{ type: "text", op: "is", value: "ABC", color: "#112233" }], "abc"), mk([{ type: "text", op: "blank", color: "#112233" }], null), mk([{ type: "date", op: ">", value: "2024-01-01", color: "#112233" }], "2024-06-01"), mk([{ type: "date", op: ">", value: "2024-01-01", color: "#112233" }], "2023-06-01")];
});
check(/17,\s*34,\s*51|#112233/.test(pure[0]) && /17,\s*34,\s*51|#112233/.test(pure[1]) && /17,\s*34,\s*51|#112233/.test(pure[2]) && pure[3] === "", "motor: «es» sin distinguir mayúsculas, «está en blanco», fecha > y fecha fuera de rango");

/* ---------- Personalización del tema > Texto ---------- */
await p.evaluate(() => { ACT.themepane(); });
await p.waitForSelector('[data-themepane="1"]', { timeout: 5000 });
await p.evaluate(() => { S.fopen.add("theme:Texto"); renderViz(); }); await settle(400);
const tcs = await p.locator("[data-tc]").evaluateAll((es) => es.map((e) => e.getAttribute("data-tc")));
check(["callout", "title", "header", "label"].every((c) => tcs.includes(c)), "pestaña Texto: clases callout, title, header y label");
await p.locator('[data-fmt="theme.tc.callout.fontSize"]').fill("40"); await p.locator('[data-fmt="theme.tc.callout.fontSize"]').dispatchEvent("change");
await p.locator('[data-fmt="theme.tc.title.fontFace"]').fill("Segoe UI Semibold"); await p.locator('[data-fmt="theme.tc.title.fontFace"]').dispatchEvent("change");
await p.locator('[data-fmt="theme.tc.label.color"]').fill("#336699"); await p.locator('[data-fmt="theme.tc.label.color"]').dispatchEvent("change");
await settle(400);
const tc = await p.evaluate(() => JSON.parse(JSON.stringify(S.report.themeCustom.json.textClasses)));
check(tc.callout.fontSize === 40 && tc.title.fontFace === "Segoe UI Semibold" && tc.label.color === "#336699", "los campos se guardan en themeCustom.json.textClasses");
const dl = p.waitForEvent("download", { timeout: 8000 });
await p.evaluate(() => ACT.themesave());
const d = await dl; const sj = JSON.parse(fs.readFileSync(await d.path(), "utf8"));
check(sj.textClasses && sj.textClasses.callout.fontSize === 40 && sj.textClasses.label.color === "#336699", "Descargar tema exporta textClasses");
// vuelta de ida: importar ese JSON conserva las clases
const tmp = fs.mkdtempSync(path.join(out, "obi_cf2_"));
const fj = path.join(tmp, "tema.json"); fs.writeFileSync(fj, JSON.stringify({ ...sj, textClasses: { callout: { fontSize: 22, fontFace: "DIN", color: "#112233" } } }));
const fc = p.waitForEvent("filechooser"); await p.evaluate(() => ACT.themeload()); await (await fc).setFiles(fj); await settle(700);
await p.evaluate(() => { renderViz(); }); await settle(300);
check((await p.locator('[data-fmt="theme.tc.callout.fontSize"]').inputValue()) === "22", "importar un tema con textClasses rellena los campos de la pestaña Texto");
fs.rmSync(tmp, { recursive: true, force: true });
await p.evaluate(() => { const t = S.report.themeCustom; t.json.textClasses = {}; });
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
