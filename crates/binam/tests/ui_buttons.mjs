// Botones: Aplicar todas, Navegador, acciones Drill / P y R / Obtención de detalles / Información sobre herramientas, modo lectura, tooltip de página.
// node ui_buttons.mjs <url> <outdir>. Medido en Desktop 2.159 solo la galería (notes/23-medicion-final.md); el resto es comportamiento propio «no medido».
import { createRequire } from "node:module";
import fs from "node:fs";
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

/* ---- segmentación pendiente + Aplicar todas ---- */
const sl = await p.evaluate(() => {
  const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")); const col = t.columns.find((c) => c.type === "text").name;
  const s = addVisual("slicer"); s.fields.groups = [{ type: "col", table: t.name, column: col }]; s.fields.values = []; s.selected = []; saveReport(); renderCanvas();
  return { id: s.id };
});
await settle(800);
await p.evaluate((id) => { S.sel = id; renderViz(); }, sl.id); await settle(400);
await p.evaluate((id) => { const v = visual(id); v.pending = true; R3.applyOne(v); v.selected = ["X"]; saveReport(); renderCanvas(); }, sl.id); await settle(600);
check(await p.evaluate((id) => slicerFilters(visual(id)).length === 0, sl.id), "segmentación pendiente: la selección sin aplicar no filtra");
check(await p.locator(`.visual[data-id="${sl.id}"] .sl-apply.pend`).count() === 1, "la segmentación pendiente muestra «Aplicar» activo");
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await settle(200);
check(await p.locator('.btn-menu button[data-btn="applyall"]:not(.dis)').count() === 1, "«Aplicar todas las segmentaciones» está habilitado en la galería");
const n0 = await nv(); await p.click('.btn-menu button[data-btn="applyall"]'); await settle(400);
check(await nv() === n0 + 1 && await p.evaluate(() => page().visuals.at(-1).action.type === "applyall"), "inserta un botón con acción «Aplicar todas»");
await p.evaluate(() => R3.runAction(page().visuals.at(-1))); await settle(600);
check(await p.evaluate((id) => { const f = slicerFilters(visual(id)); return f.length === 1 && f[0].values[0] === "X"; }, sl.id), "ejecutar la acción aplica la selección pendiente");
check(await p.locator(`.visual[data-id="${sl.id}"] .sl-apply[disabled]`).count() === 1, "tras aplicar, «Aplicar» queda desactivado");
await p.evaluate((id) => { visual(id).selected = ["Y"]; saveReport(); }, sl.id);
check(await p.evaluate(() => R3.applyAll() === 1), "applyAll devuelve el número de segmentaciones aplicadas");
check(await p.evaluate(() => R3.applyAll() === 0), "sin pendientes no hace nada");
await p.evaluate(() => R3.runAction({ action: { type: "clear" } })); await settle(300);
check(await p.evaluate((id) => { const v = visual(id); return !v.selected.length && slicerFilters(v).length === 0; }, sl.id), "Borrar todas las segmentaciones limpia también lo aplicado");
await p.evaluate((id) => { const v = visual(id); delete v.pending; delete v.applied; saveReport(); renderCanvas(); }, sl.id);

// El botón visible también controla segmentaciones sin configuración pendiente individual.
await p.evaluate((id) => { visual(id).selected = ["Z"]; saveReport(); renderCanvas(); }, sl.id);
check(await p.evaluate((id) => slicerFilters(visual(id)).length === 0, sl.id), "Aplicar todas visible difiere las selecciones de la página");
await p.evaluate(() => R3.runAction(page().visuals.find((v) => v.action?.type === "applyall")));
check(await p.evaluate((id) => slicerFilters(visual(id))[0]?.values[0] === "Z", sl.id), "Aplicar todas confirma la selección diferida automáticamente");
await p.evaluate(() => R3.runAction({ action: { type: "clear" } }));

/* ---- Optimizar > Botón Aplicar todas habilitado ---- */
await p.click('#menutabs [data-tab="Ver"]'); await p.click('#menutabs [data-tab="Optimizar"]').catch(() => {}); await settle(300);
check(await p.locator('#ribbon .rbtn[data-act="applyall"]').count() === 1, "Optimizar > «Botón Aplicar todas las segmentaciones» ya no es un marcador desactivado");
await p.click('#menutabs [data-tab="Inicio"]').catch(() => {});

/* ---- Navegador ---- */
await p.evaluate(() => { addPage(); S.report.pages.at(-1).name = "Dos"; addPage(); S.report.pages.at(-1).name = "Oculta"; S.report.pages.at(-1).hidden = true; addPage(); const t = S.report.pages.at(-1); t.name = "Tip"; t.tooltip = true; t.size = { type: "tooltip", w: 400, h: 300, va: "mid" }; t.pbi = { width: 400, height: 300 }; S.page = 0; saveReport(); renderAll(); });
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await settle(200);
await p.click('.btn-menu button[data-btn="navigator"]'); await settle(200);
check((await p.locator(".nav-sub button").allInnerTexts()).join("|") === "Navegador de páginas|Navegador de marcadores", "submenú Navegador: páginas y marcadores");
await p.click('.btn-menu button[data-btn="nav-pages"]'); await settle(600);
const nid = await p.evaluate(() => { const v = page().visuals.at(-1); return v.type === "navigator" && v.nav.kind === "pages" ? v.id : null; });
check(!!nid, "inserta un navegador de páginas");
const names = await p.locator(`.visual[data-id="${nid}"] .nav-b`).allInnerTexts();
check(!names.includes("Oculta") && !names.includes("Tip") && names.includes("Dos"), "el navegador omite páginas ocultas y de información sobre herramientas: " + names.join(","));
check(await p.locator(`.visual[data-id="${nid}"] .nav-b.on`).innerText() === await p.evaluate(() => page().name), "el botón de la página actual está activo");
await p.locator(`.visual[data-id="${nid}"] .nav-b`, { hasText: "Dos" }).click({ force: true }); await settle(400);
check(await p.evaluate(() => S.page === 0), "en edición, un clic sin Ctrl no navega");
await p.locator(`.visual[data-id="${nid}"] .nav-b`, { hasText: "Dos" }).click({ modifiers: ["Control"], force: true }); await settle(600);
check(await p.evaluate(() => page().name === "Dos"), "Ctrl+clic navega a la página");
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(500);
// modo lectura
await p.click('#menutabs [data-tab="Ver"]'); await p.click('#ribbon .rbtn[data-act="reading"]'); await settle(300);
check(await p.evaluate(() => S.reading === true && document.body.classList.contains("reading")), "Ver > Vista de lectura activa el modo lectura");
check(await p.locator("#pane-viz").isHidden() && await p.locator("#pane-data").isHidden(), "la lectura oculta los paneles de edición");
const antesLectura = await nv();
await p.keyboard.press("Control+a");
await p.keyboard.press("Delete");
check(await nv() === antesLectura, "Ctrl+A y Supr no modifican el informe en lectura");
await p.locator(`.visual[data-id="${nid}"] .nav-b`, { hasText: "Dos" }).click({ force: true }); await settle(600);
check(await p.evaluate(() => page().name === "Dos"), "en modo lectura un clic normal navega");
check(await p.evaluate(() => S.sel === null), "en modo lectura no se selecciona el visual");
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(400);
// botón de página y marcador en lectura
await p.evaluate(() => { const v = addVisual("button", true); v.btn = "blank"; v.text = "IrDos"; v.action = { type: "page", target: S.report.pages.find((x) => x.name === "Dos").id }; saveReport(); renderCanvas(); }); await settle(700);
await p.locator(".btn-vb", { hasText: "IrDos" }).dispatchEvent("click"); await settle(500);
check(await p.evaluate(() => page().name === "Dos"), "botón con acción de página funciona en lectura con un clic");
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(400);
await p.click('#menutabs [data-tab="Ver"]'); await p.click('#ribbon .rbtn[data-act="reading"]'); await settle(300);
check(await p.evaluate(() => !S.reading), "se vuelve a edición");
check(await p.locator("#pane-viz").isVisible() && await p.locator("#pane-data").isVisible(), "volver a editar recupera los paneles");

/* ---- Navegador de marcadores ---- */
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(500);
await p.evaluate(() => { document.querySelector('.rbtn[data-act="pane2:bm"]')?.click(); }); await settle(300);
const bm = await p.evaluate(() => { S.report.bookmarks = []; return typeof M5 === "object"; });
await p.evaluate(() => { const b = [...document.querySelectorAll("#bmbody button")].find((x) => /Agregar|Añadir|Nuevo/i.test(x.textContent + x.title + x.getAttribute("aria-label"))); b && b.click(); }); await settle(500);
const bn = await p.evaluate(() => (S.report.bookmarks || []).length);
check(bm && bn >= 1, "hay un marcador para el navegador (" + bn + ")");
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await p.click('.btn-menu button[data-btn="navigator"]'); await p.click('.btn-menu button[data-btn="nav-bookmarks"]'); await settle(700);
const bid = await p.evaluate(() => { const v = page().visuals.at(-1); return v.type === "navigator" && v.nav.kind === "bookmarks" ? v.id : null; });
check(!!bid && await p.locator(`.visual[data-id="${bid}"] .nav-b`).count() === bn, "navegador de marcadores: un botón por marcador");
await p.locator(`.visual[data-id="${bid}"] .nav-b`).first().click({ modifiers: ["Control"], force: true }); await settle(700);
check(await p.evaluate(() => !!S.bmActive) && await p.locator(`.nav-vb .nav-b.on`).count() >= 1, "Ctrl+clic aplica el marcador y lo marca activo");
// formato y persistencia
await p.evaluate((id) => { S.sel = id; renderViz(); }, bid); await settle(300);
await p.evaluate((id) => { const v = visual(id); v.nav.orient = "v"; v.nav.sel = "#112233"; saveReport(); renderCanvas(); }, bid); await settle(600);
check(await p.locator(`.visual[data-id="${bid}"] .nav-vb.v`).count() === 1, "formato: orientación vertical");
const saved = await p.evaluate(async () => (await (await fetch("/api/report")).json()).pages.flatMap((pg) => pg.visuals).filter((v) => v.type === "navigator").map((v) => v.nav.kind + ":" + v.nav.orient));
check(saved.join() === "pages:h,bookmarks:v", "el navegador persiste en el informe: " + saved.join());

/* ---- Drill / P y R ---- */
// Drill sigue activo en informes previos. Q&A sigue en Acción, aunque ya no es una entrada de Insertar > Botones en 2.160.
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(500);
const drill = await p.evaluate(() => {
  const v = addVisual("column"); const t = S.model.tables.find((x) => x.columns.filter((c) => c.type === "text").length >= 2) || S.model.tables[0]; const cs = t.columns.filter((c) => c.type === "text");
  v.fields.groups = cs.slice(0, 2).map((c) => ({ type: "col", table: t.name, column: c.name })); v.fields.values = [{ type: "agg", agg: "COUNT", table: t.name, column: cs[0].name }]; saveReport(); renderCanvas();
  return { id: v.id, ok: M5.hasHier(v) };
});
await settle(1200);
if (drill.ok) {
  await p.evaluate((id) => R3.runAction({ action: { type: "drill", target: id, dir: "next" } }), drill.id); await settle(500);
  check(await p.evaluate((id) => (visual(id).drill?.level || 0) === 1, drill.id), "acción Drill: baja un nivel de la jerarquía");
  await p.evaluate((id) => R3.runAction({ action: { type: "drill", target: id, dir: "up" } }), drill.id); await settle(500);
  check(await p.evaluate((id) => (visual(id).drill?.level || 0) === 0, drill.id), "acción Drill: sube un nivel");
} else check(true, "Drill: el modelo de ejemplo no ofrece jerarquía (omitido)");
const qa = await p.evaluate(() => { const v = addVisual("qa"); const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")); v.fields.groups = [{ type: "col", table: t.name, column: t.columns.find((c) => c.type === "text").name }]; v.fields.values = [{ type: "measure", name: S.model.measures[0].name }]; saveReport(); renderCanvas(); return v.id; }); await settle(1200);
await p.evaluate((id) => R3.runAction({ action: { type: "qna", target: id, question: "total" } }), qa); await settle(500);
check(await p.locator(`.visual[data-id="${qa}"] .qa-a`).count() === 1, "acción Preguntas y respuestas: enfoca el visual y lanza la pregunta");
await p.evaluate(() => { page().visuals = page().visuals.filter((v) => v.type !== "qa"); saveReport(); renderCanvas(); });
check(await p.evaluate(() => { let m = ""; const t = window.toast; window.toast = (x) => { m = x; }; R3.runAction({ action: { type: "qna" } }); window.toast = t; return /no tiene un objeto visual de Preguntas y respuestas/.test(m); }), "P y R sin visual: aviso honesto");

/* ---- Obtención de detalles como acción ---- */
const dt = await p.evaluate(() => {
  const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")); const col = t.columns.find((c) => c.type === "text").name;
  addPage(); const pg = S.report.pages.at(-1); pg.name = "Detalle"; pg.drillthrough = { table: t.name, column: col }; S.page = 0; saveReport(); renderAll();
  return { id: pg.id, table: t.name, col };
});
await settle(500);
await p.evaluate(() => { S.cross = null; });
let msg = await p.evaluate((id) => { let m = ""; const t = window.toast; window.toast = (x) => { m = x; }; R3.runAction({ action: { type: "drillthrough", target: id } }); window.toast = t; return m; }, dt.id);
check(/Seleccione un valor/.test(msg) && await p.evaluate(() => S.page === 0), "obtención de detalles sin contexto: aviso y no navega");
await p.evaluate((d) => { S.cross = { vid: "x", page: 0, table: d.table, column: d.col, values: ["Z"] }; R3.runAction({ action: { type: "drillthrough", target: d.id } }); }, dt); await settle(600);
check(await p.evaluate((d) => S.report.pages[S.page].id === d.id && S.cross.values[0] === "Z" && S.cross.vid === "_dt", dt), "obtención de detalles: navega a la página filtrada por el valor de contexto");
await p.evaluate(() => { S.page = 0; S.cross = null; renderAll(); }); await settle(400);

/* ---- Información sobre herramientas: tooltip de página tipo Tooltip, filtrado por el punto ---- */
const tp = await p.evaluate((d) => {
  const pg = S.report.pages.find((x) => x.name === "Tip");
  const c = { id: uid(), type: "card", x: 0, y: 0, w: 5, h: 4, fields: { groups: [], series: [], values: [{ type: "measure", name: S.model.measures[0].name }] }, format: { title: { text: "Tip card" } }, filters: [], interactions: {} };
  pg.visuals.push(c); saveReport(); return pg.id;
}, dt);
const bar = await p.evaluate((d) => {
  const v = addVisual("column"); v.fields.groups = [{ type: "col", table: d.table, column: d.col }]; v.fields.values = [{ type: "measure", name: S.model.measures[0].name }]; v.format.tooltip = { show: true, page: S.report.pages.find((x) => x.name === "Tip").id }; saveReport(); renderCanvas(); return v.id;
}, dt);
await settle(1500);
await p.locator(`.visual[data-id="${bar}"] rect.bar`).first().hover(); await p.waitForSelector(".vtip .tipcanvas .card-val", { timeout: 8000 });
const tw = await p.evaluate(() => { const e = document.querySelector(".vtip .tipcanvas"); return [e.offsetWidth, e.offsetHeight]; });
check(tw[0] === 400 && tw[1] === 300, "tooltip de página con tipo Tooltip: se dibuja el lienzo de 400x300");
await p.mouse.move(5, 5); await settle(300);
// botón con acción «Información sobre herramientas»
await p.evaluate((id) => { const v = addVisual("button", true); v.btn = "info"; v.action = { type: "tooltip", target: id }; saveReport(); renderCanvas(); }, tp); await settle(800);
await p.locator(".btn-vb").last().dispatchEvent("mouseenter"); await p.waitForSelector(".vtip .tipcanvas .card-val", { timeout: 8000 });
check(true, "botón con acción de tooltip muestra la página de tooltip al pasar el ratón");
await p.mouse.move(5, 5);
check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
