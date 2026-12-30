// Cinta 3: Diseño para móviles, Analizador de rendimiento, Sincronización de segmentaciones, Botones y formato de forma/imagen: node ui_ribbon3.mjs <url> [outdir]
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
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
const fire = async (sel, val) => { await p.fill(sel, val); await p.locator(sel).dispatchEvent("change"); await settle(300); };

/* ---- Analizador de rendimiento ---- */
await p.click('#menutabs [data-tab="Ver"]');
await p.click('#ribbon .rbtn[aria-label="Analizador de rendimiento"]'); await settle(300);
check(await p.locator("#pane-perf:not(.off)").count() === 1, "Ver > Analizador de rendimiento abre el panel");
check((await p.locator("#perfbody").innerText()).includes("Empiece a supervisar un informe"), "texto explicativo medido");
await p.click("#perf-start"); await p.click("#perf-refresh"); await settle(2500);
const nrows = await p.locator("#perf-tbl tr").count();
check(nrows > 1, "Actualizar objetos visuales registra tiempos por visual (" + (nrows - 1) + ")");
check(await p.evaluate(() => R3.PF.rows.length > 0 && R3.PF.rows.every((r) => r.ms >= 0 && r.visual)), "tiempos reales medidos con performance.now");
await p.click("#perf-stop"); const n1 = await p.evaluate(() => R3.PF.rows.length); await p.evaluate(() => renderCanvas()); await settle(800);
check(n1 === await p.evaluate(() => R3.PF.rows.length), "Detener deja de grabar");
await p.evaluate(() => { window.__sf = null; window.saveFile = async (n, m, t) => { window.__sf = [n, t]; return true; }; });
await p.click("#perf-export"); await settle(200);
check(await p.evaluate(() => { try { const j = JSON.parse(window.__sf[1]); return window.__sf[0] === "rendimiento.json" && j.events.length > 0; } catch { return false; } }), "Exportar genera rendimiento.json con los eventos");

/* ---- Sincronización de segmentaciones ---- */
await p.click('#ribbon .rbtn[aria-label="Sincronización de segmentaciones"]'); await settle(300);
check((await p.locator("#syncbody").innerText()).includes("Seleccione una segmentación en una de las páginas"), "sin segmentación: texto medido");
const setup = await p.evaluate(() => {
  const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")); const col = t.columns.find((c) => c.type === "text").name;
  const sl = addVisual("slicer"); sl.fields.groups = [{ type: "col", table: t.name, column: col }]; sl.fields.values = []; sl.selected = []; saveReport();
  const first = S.page; addPage(); addVisual("card"); const last = S.page; S.page = first; renderAll();
  return { last, id: sl.id, table: t.name, col };
});
await p.evaluate((id) => { S.sel = id; renderViz(); }, setup.id); await settle(300);
check(await p.locator("#sync-tbl tr[data-page]").count() === await p.evaluate(() => S.report.pages.length), "panel lista las páginas del informe");
await p.locator(`#sync-tbl tr[data-page="${setup.last}"] .sy-on`).check(); await settle(400);
const st = await p.evaluate((id) => { const s2 = S.report.pages[S.report.pages.length - 1].visuals.find((v) => v.type === "slicer"); return { has: !!s2, g: s2 && s2.syncGroup, g0: visual(id).syncGroup }; }, setup.id);
check(st.has && st.g && st.g === st.g0, "sincronizar crea el miembro del grupo en la otra página");
await p.locator(`#sync-tbl tr[data-page="${setup.last}"] .sy-vis`).check(); await settle(200);
check(await p.evaluate(() => !S.report.pages[S.report.pages.length - 1].visuals.find((v) => v.type === "slicer").hidden), "columna Visible muestra la segmentación");
await p.evaluate((id) => { const v = visual(id); v.selected = ["ValorX"]; saveReport(); }, setup.id); await settle(500);
const eff = await p.evaluate((t) => { const pg = S.report.pages[S.report.pages.length - 1], card = pg.visuals.find((v) => v.type === "card"); card._pg = pg; const f = filtersFor(card); return { sel: pg.visuals.find((v) => v.type === "slicer").selected, f: f.some((x) => x.table === t.table && x.column === t.col && x.values[0] === "ValorX") }; }, setup);
check(eff.sel[0] === "ValorX" && eff.f, "la selección se propaga y filtra los visuales de la otra página");
check(await p.evaluate(async () => { const j = await (await fetch("/api/project")).json(); return j.report.pages[S.report.pages.length - 1].visuals.some((v) => v.type === "slicer" && v.syncGroup && v.selected[0] === "ValorX"); }), "el grupo y la selección se guardan en el proyecto");
await p.evaluate((id) => { visual(id).selected = []; saveReport(); }, setup.id); await settle(300);
await p.locator(`#sync-tbl tr[data-page="${setup.last}"] .sy-on`).uncheck(); await settle(300);
check(await p.evaluate(() => !S.report.pages[S.report.pages.length - 1].visuals.some((v) => v.type === "slicer")), "desmarcar quita el miembro clonado");

/* ---- Botones ---- */
await p.click('#menutabs [data-tab="Insertar"]'); await p.click('#ribbon .rbtn[aria-label="Botones"]'); await settle(200);
const items = await p.locator(".btn-menu button").allInnerTexts();
check(["Flecha izquierda", "Flecha derecha", "Restablecer", "Atrás", "Información", "Ayuda", "Marcador", "En blanco", "Aplicar todas las segmentaciones", "Borrar todas las segmentaciones", "Navegador"].every((t) => items.some((i) => i.includes(t))), "galería de Botones medida");
const b0 = await nv(); await p.click('.btn-menu button[data-btn="back"]'); await settle(300);
check(await nv() === b0 + 1 && await p.evaluate(() => page().visuals.at(-1).type === "button" && page().visuals.at(-1).action.type === "back"), "Botón Atrás inserta un botón con acción Atrás");
check(await p.locator(".btn-vb svg").count() >= 1, "el botón se dibuja con su icono");
await p.evaluate(() => { const v = page().visuals.at(-1); v.action = { type: "page", target: S.report.pages[S.report.pages.length - 1].id }; saveReport(); renderCanvas(); }); await settle(300);
await p.evaluate(() => R3.runAction(page().visuals.at(-1))); await settle(300);
check(await p.evaluate(() => S.page === S.report.pages.length - 1), "acción de navegación de página cambia de página");
await p.evaluate(() => R3.runAction({ action: { type: "back" } })); await settle(300);
check(await p.evaluate(() => S.page === 0), "acción Atrás vuelve a la página anterior");
await p.evaluate(() => { const s = page().visuals.find((v) => v.type === "slicer"); s.selected = ["A"]; saveReport(); R3.runAction({ action: { type: "clear" } }); }); await settle(300);
check(await p.evaluate(() => page().visuals.filter((v) => v.type === "slicer").every((v) => !v.selected.length)), "acción Borrar todas las segmentaciones");

/* ---- Panel de formato de forma e imagen ---- */
await p.evaluate(() => { setView("report"); const s = addVisual("shape"); s.shape = "rect"; saveReport(); renderCanvas(); S.vtab = "format"; S.fsub = "visual"; renderViz(); }); await settle(400);
check(await p.locator("#r3fmt #shp-fill").count() === 1 && await p.locator("#shp-kind").count() === 1 && await p.locator("#shp-rot").count() === 1, "forma: panel propio con tipo, relleno y rotación");
await fire("#shp-rot", "45"); await fire("#shp-sw", "3");
check(await p.evaluate(() => { const v = page().visuals.at(-1); return v.rotation === 45 && v.strokeWidth === 3; }), "rotación y línea se aplican al visual");
await fire("#alt-text", "Mi forma");
check(await p.evaluate(() => document.querySelector(".visual.sel")?.getAttribute("aria-label") === "Mi forma"), "texto alternativo en el visual");
await p.evaluate(() => { addVisual("image"); saveReport(); renderCanvas(); S.vtab = "format"; S.fsub = "visual"; renderViz(); }); await settle(400);
await p.selectOption("#img-src-kind", "url"); await settle(200);
await fire("#img-url", "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>");
check(await p.evaluate(() => page().visuals.at(-1).src.startsWith("data:image/svg") && !!document.querySelector(".image-vb img")), "imagen: origen URL de imagen se muestra");
await fire("#img-rot", "90");
check(await p.evaluate(() => document.querySelector(".image-vb img").style.transform === "rotate(90deg)"), "imagen: rotación");

/* ---- Diseño para móviles ---- */
await p.evaluate(() => { S.page = 0; S.sel = null; renderAll(); }); await settle(300);
await p.click('#menutabs [data-tab="Ver"]'); await p.click('#ribbon .rbtn[aria-label="Diseño para móviles"]'); await settle(500);
check(await p.evaluate(() => S.mobile === true) && await p.locator("#canvas.mobile").count() === 1, "Diseño para móviles abre el lienzo móvil");
const tabs = await p.locator("#menutabs .mt").allInnerTexts();
check(tabs.join("|") === "Ver|Optimizar|Ayuda", "cinta reducida a Ver/Optimizar/Ayuda (medido)");
check(await p.locator("#mob-intro").count() === 1 && (await p.locator("#mob-intro").innerText()).includes("Página Optimizar para dispositivos móviles"), "primera vez: explicación y botón medidos");
const dsk = await p.evaluate(() => JSON.stringify(page().visuals.map((v) => [v.x, v.y, v.w, v.h])));
await p.click("#mob-opt-canvas"); await settle(800);
check(await p.locator("#canvas.mobile .visual").count() > 0, "Optimizar apila los visuales en el lienzo móvil");
check(await p.evaluate(() => Object.values(page().mobile.layout).every((q) => q.w === 304 && q.x === 8)), "visuales apilados a ancho completo");
check((await p.locator("#pane-mobile").innerText()).includes("Objetos visuales de la página") && (await p.locator("#mob-opt").count()) === 1, "panel «Objetos visuales de la página» con Optimizar diseño");
const vid = await p.evaluate(() => Object.keys(page().mobile.layout)[0]);
await p.click(`#pane-mobile .sp-item[data-id="${vid}"] .bm-del`); await settle(300);
check(await p.evaluate((i) => !page().mobile.layout[i], vid), "borrar quita el visual del diseño móvil");
check(dsk === await p.evaluate(() => JSON.stringify(page().visuals.map((v) => [v.x, v.y, v.w, v.h]))), "la vista de escritorio no cambia");
await settle(600);
check(await p.evaluate(async () => { const j = await (await fetch("/api/project")).json(); return !!j.report.pages[0].mobile && Object.keys(j.report.pages[0].mobile.layout).length > 0; }), "el diseño móvil se guarda por página en el proyecto");
await p.click('.pg-dev button[aria-label="Vista de escritorio"]'); await settle(500);
check(await p.evaluate(() => !S.mobile) && await p.locator("#menutabs .mt").count() > 3, "volver a escritorio restaura la cinta");

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
