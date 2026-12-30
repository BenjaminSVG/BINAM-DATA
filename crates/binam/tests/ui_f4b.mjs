// F4b: Navegador de botones (páginas y marcadores), «Aplicar todas las segmentaciones», cuadrícula/ajuste y tamaño de página persistidos (informe y .pbip/.pbit),
// obtención de detalles con varios campos. node ui_f4b.mjs <url> <outdir>.
// Solo la galería de Botones está medida en Desktop 2.159 (notes/23); el resto es comportamiento propio «no medido» (PARITY.md).
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith(".js") ? "text/javascript" : "text/css" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 400) => p.waitForTimeout(ms);
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(600);
const nv = () => p.evaluate(() => page().visuals.length);
const OUT = process.env.F4B_OUT || "D:/obi-build/f4b_out";
fs.rmSync(OUT, { recursive: true, force: true }); fs.mkdirSync(OUT, { recursive: true });
const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
const flush = () => settle(1000);
const reportApi = () => p.evaluate(async () => (await fetch("/api/report")).json());

/* ---- 1. Navegador de páginas y de marcadores ---- */
await p.evaluate(() => { addPage(); S.report.pages.at(-1).name = "Dos"; addPage(); const o = S.report.pages.at(-1); o.name = "Oculta"; o.hidden = true; S.page = 0; saveReport(); renderAll(); });
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await settle(200);
await p.click('.btn-menu button[data-btn="navigator"]');
check((await p.locator(".nav-sub button").allInnerTexts()).join("|") === "Navegador de páginas|Navegador de marcadores", "Botones > Navegador ofrece páginas y marcadores");
await p.click('.btn-menu button[data-btn="nav-pages"]'); await settle(600);
const nid = await p.evaluate(() => { const v = page().visuals.at(-1); return v.type === "navigator" && v.nav.kind === "pages" ? v.id : null; });
const names = await p.locator(`.visual[data-id="${nid}"] .nav-b`).allInnerTexts();
check(!!nid && names.includes("Dos") && !names.includes("Oculta"), "navegador de páginas: omite las ocultas (" + names.join(",") + ")");
await p.locator(`.visual[data-id="${nid}"] .nav-b`, { hasText: "Dos" }).click({ modifiers: ["Control"], force: true }); await settle(500);
check(await p.evaluate(() => page().name === "Dos"), "Ctrl+clic en el navegador cambia de página");
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(300);
await p.evaluate(() => { S.report.bookmarks = []; document.querySelector('.rbtn[data-act="pane2:bm"]')?.click(); }); await settle(300);
await p.evaluate(() => { const x = [...document.querySelectorAll("#bmbody button")].find((e) => /Agregar|Añadir|Nuevo/i.test(e.textContent + e.title + e.getAttribute("aria-label"))); x && x.click(); }); await settle(500);
const bn = await p.evaluate(() => (S.report.bookmarks || []).length);
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await p.click('.btn-menu button[data-btn="navigator"]'); await p.click('.btn-menu button[data-btn="nav-bookmarks"]'); await settle(700);
const bid = await p.evaluate(() => { const v = page().visuals.at(-1); return v.type === "navigator" && v.nav.kind === "bookmarks" ? v.id : null; });
check(bn >= 1 && !!bid && await p.locator(`.visual[data-id="${bid}"] .nav-b`).count() === bn, "navegador de marcadores: un botón por marcador");
await p.locator(`.visual[data-id="${bid}"] .nav-b`).first().click({ modifiers: ["Control"], force: true }); await settle(600);
check(await p.evaluate(() => !!S.bmActive), "Ctrl+clic aplica el marcador");
await flush();
check((await reportApi()).pages.flatMap((pg) => pg.visuals).filter((v) => v.type === "navigator").map((v) => v.nav.kind).join() === "pages,bookmarks", "los navegadores persisten en el informe");

/* ---- 2. Aplicar todas las segmentaciones ---- */
const sl = await p.evaluate(() => {
  S.page = 0; renderAll(); const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")); const col = t.columns.find((c) => c.type === "text").name;
  const out = [];
  for (let i = 0; i < 2; i++) { const s = addVisual("slicer"); s.fields.groups = [{ type: "col", table: t.name, column: col }]; s.fields.values = []; s.selected = []; s.pending = true; R3.applyOne(s); s.selected = ["V" + i]; out.push(s.id); }
  saveReport(); renderCanvas(); return out;
});
await settle(800);
check(await p.evaluate((ids) => ids.every((id) => slicerFilters(visual(id)).length === 0), sl), "dos segmentaciones con cambios sin aplicar: no filtran");
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]');
const n0 = await nv(); await p.click('.btn-menu button[data-btn="applyall"]'); await settle(400);
check(await nv() === n0 + 1 && await p.evaluate(() => page().visuals.at(-1).action.type === "applyall"), "«Aplicar todas las segmentaciones» inserta un botón con esa acción");
await p.evaluate(() => R3.runAction(page().visuals.at(-1))); await settle(600);
check(await p.evaluate((ids) => ids.every((id, i) => { const f = slicerFilters(visual(id)); return f.length === 1 && f[0].values[0] === "V" + i; }), sl), "ejecutar la acción aplica las dos segmentaciones a la vez");
check(await p.evaluate(() => R3.applyAll() === 0), "sin pendientes no hace nada");
await p.evaluate(() => { S.report.pages[0].visuals = S.report.pages[0].visuals.filter((v) => !(v.type === "slicer" || (v.type === "button" && v.action && v.action.type === "applyall"))); saveReport(); renderCanvas(); });

/* ---- 3. Cuadrícula, ajuste y tamaño de página persistidos ---- */
await p.evaluate(() => { S.grid = false; S.snap = false; });
await p.click('#menutabs [data-tab="Ver"]'); await settle(200);
await p.locator('#ribbon .rbtn[data-act="grid"]').click(); await p.locator('#ribbon .rbtn[data-act="snap"]').click(); await flush();
check(await p.evaluate(() => S.grid === true && S.snap === true), "Ver: cuadrícula y ajuste activados");
const view = (await reportApi()).view;
check(!!view && view.grid === true && view.snap === true, "la cuadrícula y el ajuste se guardan en el informe: " + JSON.stringify(view));
await p.evaluate(async () => { S.grid = false; S.snap = false; S.report = await api("GET", "/api/report"); renderAll(); }); await settle(400);
check(await p.evaluate(() => S.grid === true && S.snap === true && document.querySelector("#canvas").classList.contains("grid")), "al volver a cargar el informe se restauran cuadrícula y ajuste");
await p.locator('#ribbon .rbtn[data-act="grid"]').click(); await flush();
check((await reportApi()).view.grid === false, "desactivar la cuadrícula también se guarda");
await p.evaluate(() => { const pg = page(); pg.size = { type: "custom", w: 1111, h: 777, va: "top" }; pg.pbi = { ...(pg.pbi || {}), width: 1111, height: 777 }; saveReport(); renderAll(); }); await flush();
check(await p.evaluate(async () => { const pg = (await (await fetch("/api/report")).json()).pages[0]; return pg.size.type === "custom" && pg.size.w === 1111 && pg.pbi.width === 1111 && pg.pbi.height === 777; }), "tamaño de página personalizado 1111x777 guardado en el informe");
const ex = await p.evaluate(async (dir) => { try { const r = await fetch("/api/export_pbip", { method: "POST", body: JSON.stringify({ dir, name: "F4b" }) }); return { st: r.status, t: (await r.text()).slice(0, 200) }; } catch (e) { return { st: 0, t: String(e) }; } }, OUT + "/pbip");
if (ex.st !== 200) check(false, "export .pbip falló: " + ex.t);
else {
  const pj = walk(OUT + "/pbip").filter((f) => /page\.json$/.test(f)).map((f) => JSON.parse(fs.readFileSync(f, "utf8")));
  check(pj.some((x) => x.width === 1111 && x.height === 777), "el .pbip (PBIR) conserva el tamaño de página personalizado 1111x777");
}
const ex2 = await p.evaluate(async (pt) => { const r = await fetch("/api/export_pbit", { method: "POST", body: JSON.stringify({ path: pt, replace: true }) }); return { st: r.status, t: (await r.text()).slice(0, 160) }; }, OUT + "/f4b.pbit");
check(ex2.st === 200 && fs.existsSync(OUT + "/f4b.pbit") && fs.statSync(OUT + "/f4b.pbit").size > 1000, "exporta .pbit con el informe (" + ex2.st + " " + ex2.t.slice(0, 80) + ")");

/* ---- 4. Obtención de detalles con varios campos ---- */
const dt = await p.evaluate(() => {
  const t = S.model.tables.find((x) => x.columns.length >= 3) || S.model.tables[0]; const c = t.columns.map((x) => x.name);
  S.page = 0; renderAll();
  const s = addVisual("slicer"); s.fields.groups = [{ type: "col", table: t.name, column: c[2] }]; s.fields.values = []; s.selected = ["S1"]; saveReport();
  addPage(); const pg = S.report.pages.at(-1); pg.name = "Detalle"; pg.drillthrough = { table: t.name, column: c[0] }; S.page = 0; saveReport(); renderAll();
  return { t: t.name, c, pid: pg.id, sid: s.id };
});
await settle(600);
const pi = await p.evaluate((d) => S.report.pages.findIndex((x) => x.id === d.pid), dt);
check(await p.evaluate((d) => IX.dtFields(S.report.pages.find((x) => x.id === d.pid)).length === 1 && IX.dtOk({ table: d.t, column: d.c[1] }).length === 0, dt), "con un solo campo, un punto de otro campo no ofrece «Obtener detalles»");
await p.locator("#pagebar .pg").nth(pi).click({ button: "right" }); await settle(300);
check(await p.locator('.ix-menu [data-dt="add"]').count() === 1 && await p.locator('.ix-menu [data-dt="keep"]').innerText() === "Mantener todos los filtros: Sí", "menú de la página: «Agregar campo…» y «Mantener todos los filtros: Sí»");
await p.click('.ix-menu [data-dt="add"]'); await p.waitForSelector(".ix-dlg");
await p.selectOption('.ix-dlg [data-k="table"]', dt.t); await p.selectOption('.ix-dlg [data-k="column"]', dt.c[1]); await p.click(".ix-dlg [data-ok]"); await settle(400);
check(await p.evaluate((d) => IX.dtFields(S.report.pages.find((x) => x.id === d.pid)).map((f) => f.column).join() === d.c[0] + "," + d.c[1], dt), "el diálogo agrega un segundo campo");
await flush();
const savedFields = (await reportApi()).pages.find((pg) => pg.id === dt.pid).drillthrough.fields;
check(savedFields?.length === 2 && savedFields.every((f, i) => f.table === dt.t && f.column === dt.c[i]), "los dos campos se guardan al agregar el segundo");
check(await p.evaluate((d) => IX.dtOk({ table: d.t, column: d.c[1] }).length === 1 && IX.dtOk({ table: d.t, column: d.c[0] }).length === 1 && IX.dtOk({ table: d.t, column: d.c[2] }).length === 0, dt), "la página es destino de un punto de cualquiera de sus campos");
check(await p.evaluate((d) => !IX.dtAddField(S.report.pages.find((x) => x.id === d.pid), d.t, d.c[1]), dt), "un campo repetido se rechaza");
await p.evaluate((d) => IX.act.drill(S.report.pages.findIndex((x) => x.id === d.pid), { table: d.t, column: d.c[1] }, "Z"), dt); await settle(400);
const cr = await p.evaluate(() => ({ pg: page().name, col: S.cross.column, v: S.cross.values[0], more: (S.cross.more || []).map((m) => m.column + "=" + m.values[0]).join() }));
check(cr.pg === "Detalle" && cr.col === dt.c[1] && cr.v === "Z", "navega a la página de detalles filtrada por el campo del punto");
check(cr.more === dt.c[2] + "=S1", "Mantener todos los filtros: arrastra la segmentación de la página de origen (" + cr.more + ")");
check(await p.evaluate((d) => { const v = addVisual("column"); v.fields.groups = [{ type: "col", table: d.t, column: d.c[0] }]; v.fields.values = []; const f = filtersFor(v); page().visuals.pop(); return f.length === 2 && f.some((x) => x.column === d.c[2]); }, dt), "los filtros arrastrados llegan a los visuales de la página de detalles");
await p.evaluate(() => { IX.back = null; S.cross = null; S.page = 0; renderAll(); }); await settle(300);
await p.evaluate((d) => { S.report.pages.find((x) => x.id === d.pid).drillthrough.keepAll = false; IX.act.drill(S.report.pages.findIndex((x) => x.id === d.pid), { table: d.t, column: d.c[0] }, "Q"); }, dt); await settle(300);
check(await p.evaluate(() => !S.cross.more), "con «Mantener todos los filtros» en No no se arrastra nada");
await p.evaluate(() => { IX.back = null; S.cross = null; S.page = 0; renderAll(); }); await settle(300);
await p.evaluate((d) => { S.cross = { vid: "x", page: 0, table: d.t, column: d.c[1], values: ["W"] }; R3.runAction({ action: { type: "drillthrough", target: d.pid } }); }, dt); await settle(400);
check(await p.evaluate((d) => page().id === d.pid && S.cross.column === d.c[1] && S.cross.values[0] === "W", dt), "la acción «Obtención de detalles» acepta el contexto de cualquiera de los campos");
await p.evaluate(() => { IX.back = null; S.cross = null; S.page = 0; renderAll(); }); await settle(300);
check(await p.evaluate((d) => { const g = S.report.pages.find((x) => x.id === d.pid); return IX.dtRemoveField(g, d.t, d.c[0]) && g.drillthrough.column === d.c[1] && IX.dtFields(g).length === 1 && !IX.dtRemoveField(g, d.t, d.c[1]); }, dt), "quitar campo: el primero pasa a ser el otro y el último no se puede quitar");
await flush();
check(await p.evaluate(async (d) => { const g = (await (await fetch("/api/report")).json()).pages.find((x) => x.id === d.pid); return g.drillthrough.column === d.c[1] && g.drillthrough.keepAll === false && g.drillthrough.fields.length === 1; }, dt), "los campos y «Mantener todos los filtros» persisten en el informe");

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
