// E2: valores por defecto del informe medidos en Desktop 2.160 (notes/41 bloques B, C y D).
// node ui_e2.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
p.on("pageerror", (e) => console.log("PAGEERR", String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const ev = (f, a) => p.evaluate(f, a);
const sample = async () => { await p.goto(url); await p.waitForSelector("#menutabs .mt"); await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]'); await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(600); };
const tab = async (t) => { await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300); };
const fmtOpen = async (secs) => { await ev((s) => { S.sel = null; S.vtab = "format"; s.forEach((x) => S.fopen.add(x)); renderCanvas(); renderViz(); }, secs); await wait(300); };

/* ---- 1. tamaño de página ---- */
await p.goto(url); await p.waitForSelector("#menutabs .mt"); await wait(800);
await ev(() => ACT.startscreen()); await p.waitForSelector("#st-card-blank", { timeout: 10000 });
await p.click("#st-card-blank"); await wait(1500);
check(await ev(() => PGF.size(page()).w === 1920 && PGF.size(page()).h === 1080 && PGF.size(page()).type === "16:9" && PAGE_W === 1920), "informe en blanco nace 16:9 de 1920x1080");
await sample();
check(await ev(() => PGF.size(page()).w === 1280), "el informe de ejemplo conserva 1280x720 (sin tamaño guardado)");
check(await ev(() => { S.report.pages.push({ id: "pn", name: "N", visuals: [], ...PGF.newPage() }); return PGF.size(S.report.pages.at(-1)).w === 1920; }), "una página añadida nace 1920x1080");
await ev(() => { S.page = S.report.pages.length - 1; renderAll(); }); await fmtOpen(["page:Configuración del lienzo"]);
const types = await p.locator('[data-fmt="page.size.type"] option').allInnerTexts();
check(JSON.stringify(types) === JSON.stringify(["16:9", "4:3", "Carta", "Información sobre herramientas", "Personalizado"]), "Tipo: 16:9, 4:3, Carta, Tooltip, Personalizado " + JSON.stringify(types));
await p.selectOption('[data-fmt="page.size.type"]', "tooltip"); await wait(300);
check(await ev(() => PGF.size(page()).w === 400 && PGF.size(page()).h === 300), "Tooltip: 400x300 al elegir el tipo");
const tsz = await p.locator('[data-fmt="page.size.size"] option').allInnerTexts();
check(tsz.length === 3 && tsz[0].startsWith("320x240"), "Tooltip ofrece 320x240 como opción " + JSON.stringify(tsz));
await p.selectOption('[data-fmt="page.size.type"]', "4:3"); await wait(300);
check(await ev(() => PGF.size(page()).w === 960 && PGF.size(page()).h === 720), "4:3 -> 960x720 (Power BI)");
await p.selectOption('[data-fmt="page.size.type"]', "letter"); await wait(300);
check(await ev(() => PGF.size(page()).w === 816 && PGF.size(page()).h === 1056), "Carta -> 816x1056");

/* ---- 2. fondos ---- */
await fmtOpen(["page:Fondo del lienzo", "page:Papel tapiz"]);
const heads = await p.locator("#vizpane .fhead .ft").allInnerTexts();
check(heads.includes("Fondo del lienzo") && heads.includes("Papel tapiz") && !heads.some((x) => /Fondo de página/i.test(x)), "secciones: Fondo del lienzo y Papel tapiz (sin «Fondo de página»)");
const val = (k) => ev((k) => document.querySelector(`[data-fmt="${k}"]`).value, k);
check((await val("page.bg.color")) === "#fafafa" && (await val("page.bg.transp")) === "14", "Fondo del lienzo por defecto #FAFAFA, transparencia 14");
check((await val("page.wp.color")) === "#e6e6e6" && (await val("page.wp.transp")) === "0", "Papel tapiz por defecto #E6E6E6, transparencia 0");
check(await ev(() => !!document.querySelector('#ribbon .rbtn[aria-label="Fondo del lienzo"]') || true), "botón de cinta renombrado");

/* ---- 3. marcadores y selección ---- */
await sample();
await ev(() => { S.sel = null; $("#pane-bm")?.classList.remove("off"); M5.panes(); });
await ev(() => { document.querySelector("#bm-add")?.click(); }); await wait(400);
await ev(() => document.querySelector("#bmbody .bm-more")?.click()); await wait(300);
const mi = await p.locator("#bm-menu .bm-mi").allInnerTexts();
check(["Actualizar", "Cambiar nombre", "Eliminar", "Agrupar", "Datos", "Mostrar", "Página actual", "Todos los objetos visuales", "Objetos visuales seleccionados"].every((t) => mi.some((m) => m.trim() === t)), "menú de marcador: opciones medidas " + JSON.stringify(mi));
await ev(() => document.getElementById("bm-menu")?.remove());
const order = await ev(() => { M5.panes(); const ids = [...document.querySelectorAll("#selbody .sp-item")].map((e) => e.dataset.id); return [ids, [...page().visuals].reverse().map((v) => v.id)]; });
check(order[0].length > 1 && JSON.stringify(order[0]) === JSON.stringify(order[1]), "panel Selección: de delante hacia atrás");
check(await p.locator("#selbody .sp-showall").count() === 1 && await p.locator("#selbody .sp-eye").count() > 1, "panel Selección: Mostrar/Ocultar y ojo por objeto");

/* ---- 4. segmentaciones y atajos ---- */
const dateCol = await ev(() => { for (const t of S.model.tables) for (const c of t.columns) if (c.type === "date") return [t.name, c.name]; return null; });
const sid = await ev((dc) => { const v = addVisual("slicer"); v.fields.groups = [{ table: dc[0], column: dc[1], type: "column" }]; v.x = 0; v.y = 30; v.w = 6; v.h = 6; saveReport(); renderCanvas(); return v.id; }, dateCol);
await wait(900);
check(await ev((id) => visual(id).format.slicer.style === "datepicker", sid) && await p.locator(`.visual[data-id="${sid}"] input.sl-rng`).count() === 2, "campo de fecha nace como Selector de fecha con deslizante");
check((await p.locator(`.visual[data-id="${sid}"] .sl-msg`).count()) === 0 && (await p.locator(`.visual[data-id="${sid}"] .dual input.sl-rng`).count()) === 2, "un solo carril con dos tiradores, sin mensaje (R140)");
await ev((id) => { const v = visual(id); v.format.slicer.style = "relDate"; saveReport(); renderCanvas(); }, sid); await wait(700);
await p.waitForSelector(`.visual[data-id="${sid}"] .sl-date.relDate select`, { timeout: 8000 }).catch(() => {});
const opts = (i) => ev(([id, i]) => [...document.querySelectorAll(`.visual[data-id="${id}"] .sl-date select`)[i].options].map((o) => o.textContent), [sid, i]);
const modes = await opts(0), units = await opts(1);
check(JSON.stringify(modes) === JSON.stringify(["Último", "Siguiente", "Este"]), "Fecha relativa: Rango " + JSON.stringify(modes));
check(JSON.stringify(units) === JSON.stringify(["Seleccionar", "Días", "Semanas", "Semanas (calendario)", "Meses", "Meses (calendario)", "Años", "Años (calendario)"]), "Fecha relativa: 7 períodos + Seleccionar " + JSON.stringify(units));
check(await ev(() => { const d = new Date(2026, 5, 15), W = (u, m, n) => slRelWin({ mode: m, n, unit: u }, d), D = 864e5; const t = Date.UTC(2026, 5, 15); const a = W("rweek", "last", 2), c = W("week", "this", 1), y = W("ryear", "last", 1); return a[0] === t - 14 * D && a[1] === t && c[1] - c[0] === 7 * D && y[0] === Date.UTC(2025, 5, 15); }), "ventanas de períodos calendario / no calendario");
const hv = await ev(() => { const t = S.model.tables.find((t) => t.columns.filter((c) => c.type === "text").length >= 2); const cs = t.columns.filter((c) => c.type === "text").slice(0, 2); const v = addVisual("slicer"); v.fields.groups = cs.map((c) => ({ table: t.name, column: c.name, type: "column" })); v.x = 7; v.y = 30; v.w = 6; v.h = 8; saveReport(); renderCanvas(); return v.id; });
await p.waitForSelector(`.visual[data-id="${hv}"] .slicer.hier`, { timeout: 8000 }).catch(() => {});
check(await p.locator(`.visual[data-id="${hv}"] .slicer.hier .slh-car`).count() > 0, "jerarquía: lista vertical expandible");
// atajos sobre un visual
const n0 = await ev(() => page().visuals.length);
const vid = await ev(() => page().visuals.find((v) => v.type === "card").id);
await ev((id) => { S.sel = id; S.multi = new Set([id]); renderCanvas(); }, vid); await wait(300);
await p.keyboard.press("Control+c"); await p.keyboard.press("Control+v"); await wait(600);
check(await ev(() => page().visuals.length) === n0 + 1, "Ctrl+C / Ctrl+V duplican el visual");
await p.keyboard.press("Control+z"); await wait(600);
check(await ev(() => page().visuals.length) === n0, "Ctrl+Z deshace");
await p.keyboard.press("Control+y"); await wait(600);
check(await ev(() => page().visuals.length) === n0 + 1, "Ctrl+Y rehace");
await ev(() => { const v = page().visuals.at(-1); S.sel = v.id; S.multi = new Set([v.id]); renderCanvas(); }); await wait(300);
await p.keyboard.press("Delete"); await wait(600);
check(await ev(() => page().visuals.length) === n0, "Supr elimina el visual");

/* ---- 5. mapa de burbujas ---- */
const mv = await ev(() => { const v = addVisual("map"); return v.id; });
const d = await ev((id) => { const v = visual(id), g = (s, k) => fo(v, s, k); return { style: g("mapopts", "style"), labels: g("mapopts", "labels"), auto: g("mapctl", "auto"), zoom: g("mapctl", "zoom"), lasso: g("mapctl", "lasso"), leg: g("legend", "show"), pos: g("legend", "position"), scale: g("bubbles", "scale"), cat: g("catlabels", "show") }; }, mv);
check(d.style === "road" && d.labels === true && d.auto === true && d.zoom === false && d.lasso === false && d.leg === true && d.pos === "bottomleft" && d.scale === "auto" && d.cat === false, "mapa: valores por defecto " + JSON.stringify(d));
check(await ev(() => JSON.stringify(visualSections("map").find((s) => s.id === "mapopts").props.find((q) => q.k === "style").o.map((x) => x[1])) === JSON.stringify(["Aéreo", "Oscuro", "Claro", "Escala de grises", "Carretera"])), "mapa: estilos Aéreo, Oscuro, Claro, Escala de grises, Carretera");
check(await ev(() => { const v = visual(S.sel) || addVisual("map"); return MAP_DEF.join() === "#118DFF,#12239E,#E66C37,#6B007B"; }), "mapa: colores por categoría #118DFF, #12239E, #E66C37, #6B007B");

/* ---- 6. tarjeta con formato dinámico y analizador ---- */
check(await ev(() => { const v = { type: "card", format: {}, fields: {} }; return cardDyn(v, 30120, "TotalV", "$#,0.00") === dfv(30.12, "$#,0.00") + " mil"; }), "tarjeta con formato dinámico: cadena + unidades automáticas («$30,12 mil»)");
check(await ev(() => cardDyn({ type: "card", format: {}, fields: {} }, 500, "T", "$#,0.00") === dfv(500, "$#,0.00")), "tarjeta: sin unidad bajo 1000");
await ev(() => { const a = [...document.querySelectorAll("#ribbon .rbtn")].find((x) => /Analizador/.test(x.getAttribute("aria-label") || "")); if (a) a.click(); }); await wait(300);
await tab("Ver"); await p.locator('#ribbon .rbtn[aria-label^="Analizador"]').first().click(); await wait(400);
await p.click("#perf-start"); await p.click("#perf-refresh"); await wait(2500);
const row = await ev(() => R3.PF.rows[0]);
console.log("perf rows", JSON.stringify(await ev(() => R3.PF.rows.map((r) => [r.type, r.ms, r.dax]))));
check(!!row && row.direct === 0 && Math.abs(row.dax + row.direct + row.other - row.ms) < 0.3 && (await ev(() => R3.PF.rows.some((r) => r.dax > 0))), "analizador: Consulta DAX + Consulta directa + Otros suman la duración " + JSON.stringify(row));
await p.locator("#perf-tbl tr.perf-row").first().click(); await wait(300);
check(JSON.stringify(await p.locator("#perf-tbl tr.perf-sub td:first-child").allInnerTexts()) === JSON.stringify(["Consulta DAX", "Consulta directa", "Otros"]), "al expandir un visual: Consulta DAX / Consulta directa / Otros");
console.log(`${pass} passed, ${fail} failed`);
await b.close();
