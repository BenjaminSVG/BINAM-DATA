// Interaction test, part 4 (cell menu, tooltip drill footer, visual header) (real mouse events): node ui_interact4.mjs <url> <outdir>
// free positions, drill through, matrix +/-, field/well menus + drag, slicer, Power Query drags, Model view.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } }); // skip the first-launch privacy notice
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith("js") ? "text/javascript" : "text/css" }) : r.continue(); }); // DEV_WEB=<web dir> serves assets from disk
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const SUM = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const mkv = (type, groups, values, x, y, w = 8, h = 7, extra = {}) => p.evaluate(([type, groups, values, x, y, w, h, extra]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; Object.assign(v, extra); v.format.title = { text: type }; v.x = x; v.y = y; v.w = w; v.h = h; saveReport(); renderCanvas(); return v.id; }, [type, groups, values, x, y, w, h, extra]);
const st = (id) => p.evaluate((id) => { const v = visual(id); return v ? { x: v.x, y: v.y, w: v.w, h: v.h } : null; }, id);
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const ctr = (r) => [r.x + r.width / 2, r.y + r.height / 2];
const drag = async (x0, y0, x1, y1, steps = 10, mods = []) => { for (const m of mods) await p.keyboard.down(m); await p.mouse.move(x0, y0); await p.mouse.down(); await p.mouse.move(x1, y1, { steps }); await p.mouse.up(); for (const m of mods) await p.keyboard.up(m); await settle(400); };
const menuTxt = () => p.locator(".ix-menu button").allInnerTexts();
const clickMenu = async (t) => { await p.locator(".ix-menu button", { hasText: t }).first().click(); await settle(500); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; addPage(); window.__clip = []; navigator.clipboard.writeText = (s) => { window.__clip.push(String(s)); return Promise.resolve(); }; });
await settle(500);

/* ---- menú de celda: lista y orden de Desktop ---- */
const M = await mkv("matrix", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUM], 0, 0, 14, 8, {});
await p.evaluate((id) => { visual(id).format = { ...visual(id).format, tbl: { ...visual(id).format?.tbl, stepped: false } }; saveReport(); renderCanvas(); }, M); // diseño tabular (R138: el compacto se prueba en ui_ronda3)
await settle(2500);
await vis(M).locator("tbody td").nth(1).click({ button: "right" }); await settle(300);
const top = () => p.locator(".ix-menu").last().locator("> button").allInnerTexts().then((a) => a.map((s) => s.replace(/[\n▸].*$/s, "").trim()));
const EXP = ["Copia", "Expandir", "Contraer", "Mostrar como tabla", "Resumir", "Incluir", "Excluir", "Agrupar", "Resumir", "Liberar encabezados de fila", "Nuevo cálculo visual", "Configurar una respuesta comprobada (versión preliminar)", "Personalización del cálculo total"];
const lst = await top();
check(JSON.stringify(lst) === JSON.stringify(EXP), "menú de celda de matriz: lista y orden de Desktop (" + lst.join(" | ") + ")");
const dis = await p.locator(".ix-menu > button").evaluateAll((b) => b.map((x) => x.disabled));
check(dis[1] === true && dis[2] === false && dis[3] === false && dis[10] === false && dis[12] === true, "estados: Expandir off, Contraer on, Mostrar como tabla on, no soportados off");
await p.locator(".ix-menu > button", { hasText: "Copia" }).click(); await settle(200);
await p.locator(".ix-menu button", { hasText: "Copiar valor" }).click(); await settle(200);
check(await p.evaluate(() => window.__clip.length === 1 && window.__clip[0].length > 0), "Copia ▸ Copiar valor copia el texto de la celda");
/* Contraer / Expandir en matriz */
const nrows = () => vis(M).locator("tbody tr").evaluateAll((t) => t.filter((x) => x.style.display !== "none").length);
const r0 = await nrows();
await vis(M).locator("tbody td").nth(1).click({ button: "right" }); await settle(300);
await p.locator(".ix-menu > button", { hasText: "Contraer" }).click(); await settle(200);
await p.locator(".ix-menu button", { hasText: "Esta fila" }).click(); await settle(2200);
const r1 = await nrows();
check(r1 < r0 && (await p.evaluate((id) => (visual(id).collapsed || []).length, M)) === 1, `Contraer ▸ Esta fila (${r0} -> ${r1})`);
await vis(M).locator("tbody td").nth(1).click({ button: "right" }); await settle(300);
check(!(await p.locator(".ix-menu > button", { hasText: "Expandir" }).first().isDisabled()), "Expandir activo con la fila contraída");
await p.locator(".ix-menu > button", { hasText: "Expandir" }).first().click(); await settle(2200);
check((await nrows()) === r0, "Expandir restablece las filas");
/* Incluir / Excluir */
const TB = await mkv("table", [G("Productos", "Categoria")], [SUM], 15, 0, 8, 8, {});
await settle(1500);
await vis(TB).locator("tbody td").first().click({ button: "right" }); await settle(300);
const cat = (await vis(TB).locator("tbody td").first().innerText()).trim();
await clickMenu("Excluir"); await settle(800);
check(await p.evaluate(([id, c]) => (visual(id).filters || []).some((f) => f.column === "Categoria" && (f.conds || []).some((k) => k.op === "ne" && k.value === c)), [TB, cat]), "Excluir en celda de tabla añade filtro de visual (" + cat + ")");
await vis(TB).locator("tbody td").first().click({ button: "right" }); await settle(300);
check(await p.locator(".ix-menu > button", { hasText: "Incluir" }).isEnabled(), "Incluir activo en columna de grupo");
await p.keyboard.press("Escape"); await p.mouse.click(5, 5);
await vis(TB).locator("tbody tr").first().locator("td.num").first().click({ button: "right" }); await settle(300);
check(await p.locator(".ix-menu > button", { hasText: "Incluir" }).isDisabled(), "Incluir desactivado en celda de medida");
await clickMenu("Mostrar como tabla");
check(await p.evaluate((id) => !!visual(id)._asTable, TB), "Mostrar como tabla funciona desde la celda");
await p.locator(".ix-back").click(); await settle(600); // abre en modo de enfoque (notes/68 R85)

/* ---- pie del tooltip: Explorar en profundidad ---- */
const H = await mkv("column", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUM], 0, 9, 8, 7, {});
const N = await mkv("column", [G("Productos", "Categoria")], [SUM], 9, 9, 8, 7, {});
await settle(1500);
await vis(H).locator(".mk[data-cat]").first().hover({ force: true }); await settle(300);
check(/Explorar en profundidad/.test(await p.locator(".vtip").innerText()), "tooltip de visual con jerarquía lleva «Explorar en profundidad»");
await vis(N).locator(".mk[data-cat]").first().hover({ force: true }); await settle(300);
check(!/Explorar en profundidad/.test(await p.locator(".vtip").innerText()), "sin jerarquía no hay pie de drill");

/* ---- cabecera del visual ---- */
const order = (id) => vis(id).locator(".vicons button").evaluateAll((b) => b.map((x) => x.dataset.t || x.dataset.i));
await vis(H).locator(".vh").click({ force: true }); await settle(300);
const oh = await order(H);
check(JSON.stringify(oh.filter((x) => x !== "table")) === JSON.stringify(["up", "mode", "next", "expand", "filter", "focus", "more"]), "cabecera: 4 flechas, filtro, foco, … (" + oh.join(",") + ")");
check((await vis(H).locator('.vicons [data-t="up"]').isDisabled()) === false, "flechas de drill activas con jerarquía");
const on = await order(N);
check(JSON.stringify(on.filter((x) => x !== "table")) === JSON.stringify(["up", "mode", "next", "expand", "filter", "focus", "more"]), "cabecera sin jerarquía conserva las 4 flechas");
check(await vis(N).locator('.vicons [data-t]').evaluateAll((b) => b.filter((x) => ["up", "mode", "next", "expand"].includes(x.dataset.t)).every((x) => x.disabled)), "flechas desactivadas sin jerarquía");
/* ---- 2.159: menú de celda de tabla, «…», textos de la cabecera, Ctrl+D ---- */
await p.keyboard.press("Escape");
const TB2 = await mkv("table", [G("Productos", "Categoria")], [SUM], 15, 9, 8, 7, {});
await settle(1500);
await vis(TB2).locator("tbody td").first().click({ button: "right" }); await settle(300);
const tl = await top();
check(JSON.stringify(tl) === JSON.stringify(["Copia", "Mostrar como tabla", "Resumir", "Incluir", "Excluir", "Agrupar", "Resumir", "Nuevo cálculo visual", "Configurar una respuesta comprobada (versión preliminar)", "Personalización del cálculo total"]), "menú de celda de tabla sin Expandir/Contraer/Liberar (" + tl.join(" | ") + ")");
await p.locator(".ix-menu > button", { hasText: "Copia" }).click(); await settle(200);
check(JSON.stringify(await p.locator(".ix-menu").last().locator("button").allInnerTexts()) === JSON.stringify(["Copiar valor", "Copiar selección", "Copiar objeto visual"]), "Copia ▸ Copiar valor / selección / objeto visual");
await p.keyboard.press("Escape"); await p.mouse.click(5, 5);
await p.locator("#pagebar").click({ position: { x: 2, y: 2 }, force: true }).catch(() => {});
await vis(H).locator(".vh").click({ force: true }); await settle(300);
const tips = await vis(H).locator(".vicons button").evaluateAll((b) => b.map((x) => x.dataset.tip));
check(["Resumir", "Haga clic para activar Explorar en profundidad.", "Ir al siguiente nivel de la jerarquía", "Expandir todo un nivel en la jerarquía", "Filtros y segmentaciones que afectan a este objeto visual", "Modo de enfoque", "Más opciones"].every((t) => tips.includes(t)), "textos de globo de la cabecera");
await vis(H).locator('.vicons [data-i="more"]').click({ force: true }); await settle(300);
const mm = await top();
check(JSON.stringify(mm) === JSON.stringify(["Mostrar como tabla", "Exportar datos", "Nuevo cálculo visual", "Destacados", "Ordenar por", "Configurar una respuesta comprobada (versión preliminar)", "Quitar"]), "menú «…»: " + mm.join(" | "));
await p.locator(".ix-menu > button", { hasText: "Nuevo cálculo visual" }).click({ force: true }); await settle(200);
check((await p.locator(".ix-menu").last().locator("button").count()) === 12, "Nuevo cálculo visual ▸ tiene 12 opciones");
await p.keyboard.press("Escape"); await p.mouse.click(5, 5);
const LN = await mkv("line", [G("Calendario", "Año")], [SUM], 18, 0, 8, 7, {}); await settle(1500);
await vis(LN).locator(".band[data-cat]").first().click({ button: "right", force: true }); await settle(300);
const ll = await top();
check(JSON.stringify(ll) === JSON.stringify(["Copia", "Mostrar como tabla", "Incluir", "Excluir", "Analizar", "Agrupar", "Resumir", "Nuevo cálculo visual", "Configurar una respuesta comprobada (versión preliminar)", "Obtener detalles"]), "menú de punto de línea (" + ll.join(" | ") + ")");
await p.keyboard.press("Escape"); await p.mouse.click(5, 5);
await vis(H).locator(".vh").click({ force: true });
const cn = await p.evaluate(() => page().visuals.length); await p.keyboard.press("Control+d"); await settle(400);
check((await p.evaluate(() => page().visuals.length)) === cn, "Ctrl+D no duplica");
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
