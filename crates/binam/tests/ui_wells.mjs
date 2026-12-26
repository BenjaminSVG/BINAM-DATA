// Pozos nuevos de Desktop 2.161 (notes/68 R143-R147): cada uno se dibuja. node ui_wells.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith("js") ? "text/javascript" : "text/css" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 900) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const SUM = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const MEA = (name) => ({ type: "measure", name });
const PAIS = G("Clientes", "Pais"), CIU = G("Clientes", "Ciudad"), CAT = G("Productos", "Categoria"), MES = G("Calendario", "AñoMes");

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; });
await settle(2500); // el ejemplo acaba de cargar: un visual creado antes se pierde

/* new page with one visual; returns its id */
let n = 0;
const mkv = async (type, fields, format = {}, size = [14, 11], extra = {}) => {
  const id = await p.evaluate(([type, fields, format, size, extra]) => {
    addPage(); S.page = S.report.pages.length - 1; renderAll();
    const v = addVisual(type);
    Object.assign(v.fields, fields); Object.assign(v, extra);
    for (const [k, o] of Object.entries(format)) v.format[k] = { ...v.format[k], ...o };
    v.format.title = { text: type }; v.x = 0; v.y = 0; v.w = size[0]; v.h = size[1];
    saveReport(); renderCanvas(); renderViz();
    return v.id;
  }, [type, fields, format, size, extra]);
  await settle(1400);
  return id;
};
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const cnt = (id, sel) => vis(id).locator(sel).count();
const until = async (id, sel, k) => { for (let i = 0; i < 25; i++) { if ((await cnt(id, sel)) >= k) break; await settle(200); } return cnt(id, sel); };
const shot = async (id, name) => { await vis(id).screenshot({ path: `${out}/wells-${name}.png` }); };
const on = async (id) => { await p.evaluate((id) => { const i = S.report.pages.findIndex((pg) => pg.visuals.some((v) => v.id === id)); if (i >= 0 && S.page !== i) { S.page = i; renderAll(); } }, id); await settle(900); };
const fmtSet = async (id, sec, o) => { await on(id); await p.evaluate(([id, sec, o]) => { const v = visual(id); v.format[sec] = { ...v.format[sec], ...o }; saveReport(); redrawVisual(v); }, [id, sec, o]); await settle(1100); };

const AVG = { type: "agg", agg: "AVERAGE", table: "Ventas", column: "Cantidad" };
const FECHA = G("Calendario", "Fecha");

const L = await mkv("line", { groups: [MES], values: [SUM], y2: [AVG] });
check((await until(L, ".ln", 2)) === 2 && (await vis(L).locator("svg.vz").first().textContent()).length > 0, `Líneas con eje Y secundario: ${await cnt(L, ".ln")} líneas`);
const LS = await mkv("area", { groups: [MES], values: [SUM], series: [CAT], y2: [AVG] });
check((await until(LS, ".ln", 2)) >= 2, "Áreas con leyenda y eje secundario");
const LSM = await mkv("line", { groups: [MES], values: [SUM], series: [CAT], y2: [AVG], smallmult: [PAIS] });
const perPanel = (await until(LSM, ".smp .ln", 4)) && (await vis(LSM).locator(".smp").evaluateAll((l) => l.map((e) => e.querySelectorAll(".ln").length)));
check(perPanel.length >= 2 && perPanel.every((k) => k >= 3) && (await cnt(LSM, ".vlegend .li")) >= 3, `Líneas con leyenda, eje secundario y múltiplos: líneas por panel ${perPanel}`);
const R = await mkv("ribbon", { groups: [MES], values: [SUM], series: [CAT], smallmult: [PAIS] });
check((await until(R, ".smp", 2)) >= 2 && (await cnt(R, ".ribbon-band")) > 0, `Cintas con múltiplos: ${await cnt(R, ".smp")} paneles`);
const P1 = await mkv("pie", { groups: [CAT], values: [SUM] });
const slices = await cnt(P1, "path.mk");
const P2 = await mkv("donut", { groups: [CAT], values: [SUM], series: [PAIS] });
check((await cnt(P2, "path.mk")) > slices, `Anillo con Detalles: ${await cnt(P2, "path.mk")} porciones (${slices} sin ellos)`);
const C = await mkv("card", { values: [SUM], tooltips: [AVG], trend: [MES] });
check((await until(C, ".card-trend polyline", 1)) === 1 && /: /.test(await vis(C).locator(".vb").getAttribute("title") || ""), "Tarjeta: eje de tendencia e información sobre herramientas");
const CG = await mkv("card", { values: [SUM], groups: [CAT] });
check((await p.evaluate((id) => visual(id).type, CG)) === "multicard" && (await cnt(CG, ".vb *")) > 4, "Tarjeta con Categorías: una tarjeta por valor");
const K = await mkv("keyinf", { values: [SUM], groups: [CAT], expandBy: [PAIS] });
check((await until(K, ".ki", 1)) >= 1, "Influyentes con «Expandir por»");
const D = await mkv("decomp", { values: [SUM], groups: [CAT], tooltips: [AVG] });
await vis(D).locator(".dexp").click(); await settle(600);
check(/: /.test(await vis(D).locator(".dcol").nth(1).locator(".dn").first().getAttribute("title") || ""), "Esquema: información sobre herramientas en los nodos");
const Gt = await mkv("gantt", { groups: [CAT], startDate: [FECHA], endDate: [FECHA], category: [CAT], columns: [PAIS], tooltips: [SUM] });
check((await until(Gt, ".gantt-col", 2)) >= 2 && (await cnt(Gt, ".gantt-legend .li")) >= 2, `Gantt: columnas y categoría (${await cnt(Gt, ".gantt-task")} barras)`);
const Az = await mkv("azuremap", { groups: [CIU], values: [SUM], pathId: [PAIS], pointOrder: [CIU] });
check((await until(Az, "polyline.mroute", 1)) >= 1, `Azure: ${await cnt(Az, "polyline.mroute")} rutas`);
const Ar = await mkv("arcgis", { groups: [CIU], color: [SUM], time: [FECHA] });
check((await until(Ar, ".map-svg", 1)) === 1, "ArcGIS: se dibuja el mapa");
const Bt = await mkv("slicer", { groups: [CAT], label: [SUM], tooltips: [AVG] }, { slicer: { style: "tiles" } }, [14, 6], { pbi: { visualType: "advancedSlicerVisual" } });
check((await until(Bt, ".tile-hl", 2)) >= 2 && /: /.test(await vis(Bt).locator(".tile").first().getAttribute("title") || ""), "Botones: etiqueta de resaltado e información");
const Ls = await mkv("slicer", { groups: [CAT], tooltips: [AVG] }, { slicer: { style: "list" } }, [7, 8], { pbi: { visualType: "listSlicer" } });
check(/: /.test(await vis(Ls).locator(".sl-t").first().getAttribute("title") || ""), "Lista: información sobre herramientas");
const N = await mkv("smart", {});
check(/no tiene pozos/.test(await vis(N).innerText()), "Narrativa nueva: sin pozos, como Desktop");

check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 3).join(" | "));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
