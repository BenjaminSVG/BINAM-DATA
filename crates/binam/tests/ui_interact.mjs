// Interaction test (real mouse/keyboard events): node ui_interact.mjs <url> <outdir>
// needs playwright-core + Microsoft Edge; PW_FROM points at a package.json that has playwright-core
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|Target page, context or browser has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } }); // Playwright rechaza una promesa interna al cerrar (inocuo, tras el resumen)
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
const st = (id) => p.evaluate((id) => { const v = visual(id); return v ? { x: v.x, y: v.y, w: v.w, h: v.h, locked: !!v.locked } : null; }, id);
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const bb = async (loc) => loc.boundingBox();
const ctr = (r) => [r.x + r.width / 2, r.y + r.height / 2];
const drag = async (x0, y0, x1, y1, steps = 8) => { await p.mouse.move(x0, y0); await p.mouse.down(); await p.mouse.move(x1, y1, { steps }); await p.mouse.up(); await settle(350); };
const reset = async () => { await p.evaluate(([a, b, c]) => { page().visuals = page().visuals.filter((v) => [a, b, c].includes(v.id)); const L = { [a]: [0, 0, 8, 7], [b]: [10, 0, 8, 7], [c]: [0, 9, 10, 6] }; for (const v of page().visuals) { [v.x, v.y, v.w, v.h] = L[v.id]; v.locked = false; } S.sel = null; S.multi = new Set(); S.cross = null; saveReport(); renderCanvas(); }, [A, B2, C]); await settle(900); };
const count = () => p.evaluate(() => page().visuals.length);
const menuTxt = () => p.locator(".ix-menu button").allInnerTexts();
const clickMenu = async (t) => { await p.locator(".ix-menu button", { hasText: t }).first().click(); await settle(400); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
// El servidor puede mostrar ya el ejemplo antes de que termine «Cargar ejemplo».
const previousReport = await p.waitForFunction(() => S.report);
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForFunction((report) => S.report !== report, previousReport);
await previousReport.dispose();
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
// Las comprobaciones de movimiento usan celdas enteras. La acción de la cinta guarda el ajuste para que sobreviva a Ctrl+Z.
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; addPage(); if (!S.snap) ACT.snap(); });
await settle(500);

const A = await mkv("column", [G("Productos", "Categoria")], [SUM], 0, 0);
const B2 = await mkv("pie", [G("Productos", "Categoria")], [SUM], 10, 0);
const C = await mkv("table", [G("Productos", "Categoria")], [SUM], 0, 9, 10, 6);
await settle(1500);

/* ---- selection + move + guides ---- */
await vis(A).locator(".vh").click({ force: true }); await settle(200);
check(await vis(A).evaluate((e) => e.classList.contains("sel")), "click header selects visual");
check((await vis(A).locator(".rh").count()) === 8, "8 resize handles on a visual");
let r = await bb(vis(A).locator(".vh")); const s0 = await st(A);
await p.mouse.move(...ctr(r)); await p.mouse.down(); await p.mouse.move(r.x + r.width / 2 + 40, r.y + r.height / 2 + 120, { steps: 6 });
// mid-drag: move A so its left edge aligns with C (x = 0) -> guide visible
const midGuides = await p.locator(".ix-guide").count();
await p.mouse.up(); await settle(400);
const s1 = await st(A);
check(s1.y > s0.y && s1.x >= s0.x, `drag header moves visual (${s0.x},${s0.y}) -> (${s1.x},${s1.y})`);
check(midGuides > 0, "alignment guides shown while dragging (" + midGuides + ")");
await p.keyboard.press("Control+z"); await settle(600);
check((await st(A)).y === s0.y, "Ctrl+Z undoes the move");

await p.evaluate((id) => { const v = visual(id); delete v.format.title.text; renderCanvas(); }, A);
const subtitle = vis(A).locator(".pbi-subtitle");
await subtitle.waitFor();
r = await bb(subtitle);
await drag(r.x + 25, ctr(r)[1], r.x + 135, ctr(r)[1] + 75);
check((await st(A)).y > s0.y && await p.evaluate(() => getSelection().toString()) === "", "Arrastrar el subtítulo mueve el visual sin seleccionar texto");
await reset();

/* ---- resize from 8 handles ---- */
await vis(A).locator(".vh").click({ force: true }); await settle(200);
r = await bb(vis(A).locator(".rh[data-h=se]")); let w0 = (await st(A)).w;
await drag(...ctr(r), ctr(r)[0] + 60, ctr(r)[1] + 40);
let s2 = await st(A);
check(s2.w > w0 && s2.h > s0.h, `se handle resizes (${s0.w}x${s0.h} -> ${s2.w}x${s2.h})`);
await vis(A).locator(".vh").click({ force: true });
r = await bb(vis(A).locator(".rh[data-h=w]")); const x2 = (await st(A)).x, w2 = (await st(A)).w;
await drag(...ctr(r), ctr(r)[0] + 30, ctr(r)[1]);
let s3 = await st(A);
check(s3.x > x2 && s3.w < w2 && s3.x + s3.w === x2 + w2, "w handle resizes from left edge keeping right edge");
await vis(A).locator(".vh").click({ force: true });
r = await bb(vis(A).locator(".rh[data-h=n]")); const h3 = s3.h;
await drag(...ctr(r), ctr(r)[0], ctr(r)[1] + 20);
check((await st(A)).h < h3, "n handle resizes from top");
await reset();
await p.evaluate((id) => {
  const v = visual(id);
  v.y = 3;
  v.pbi = { visualType: "pieChart", container: {
    lockAspect: [{ properties: { show: { expr: { Literal: { Value: "true" } } } } }]
  } };
  renderCanvas();
  IX.select([id], id);
}, B2);
const beforeLock = await st(B2);
r = await bb(vis(B2).locator(".rh[data-h=nw]"));
await drag(...ctr(r), ctr(r)[0] - 68, ctr(r)[1] + 4);
const afterLock = await st(B2);
check(afterLock.w > beforeLock.w && Math.abs(afterLock.w / afterLock.h - beforeLock.w / beforeLock.h) < 1e-9 &&
  afterLock.x + afterLock.w === beforeLock.x + beforeLock.w && afterLock.y + afterLock.h === beforeLock.y + beforeLock.h,
  "el tirador NW conserva la relacion de aspecto importada y la esquina SE");
await p.evaluate((id) => { delete visual(id).pbi; }, B2);
await reset();

/* ---- multi select: ctrl+click, marquee, Ctrl+A ---- */
await vis(A).locator(".vh").click({ force: true });
await vis(B2).locator(".vh").click({ force: true, modifiers: ["Control"] }); await settle(200);
check((await p.locator(".visual.msel").count()) === 2, "Ctrl+click adds visual to selection");
await vis(C).locator(".vh").click({ force: true, modifiers: ["Shift"] }); await settle(200);
check((await p.locator(".visual.msel").count()) === 3, "Shift+click adds another");
await vis(C).locator(".vh").click({ force: true, modifiers: ["Control"] }); await settle(200);
check((await p.locator(".visual.msel").count()) === 2, "Ctrl+click on a selected visual removes it");
await p.mouse.click(5, 5); // outside page: deselect
await p.evaluate(() => { S.multi = new Set(); deselect(); }); await settle(200);
await reset();
const cv = await bb(p.locator("#canvas")), z = await p.evaluate(() => S.zEff);
await drag(cv.x + cv.width - 6, cv.y + 6, cv.x + 6, cv.y + 6 + 22 * 32 * z * 0.5, 10); // marquee from right edge towards left over top visuals
const nm = await p.locator(".visual.msel").count();
check(nm >= 2, `marquee selects visuals (${nm})`);
await p.keyboard.press("Escape"); await settle(200);
await p.keyboard.press("Control+a"); await settle(200);
check((await p.locator(".visual.msel").count()) === 3, "Ctrl+A selects all visuals");

/* ---- group move, align ---- */
r = await bb(vis(A).locator(".vh")); const before = await Promise.all([A, B2, C].map(st));
await drag(...ctr(r), ctr(r)[0], ctr(r)[1] + 3 * 32 * z, 6);
const after = await Promise.all([A, B2, C].map(st));
check(after.every((a, i) => a.y === before[i].y + 3), "dragging one moves the whole multi-selection");
await p.mouse.click(...ctr(await bb(vis(A).locator(".vh"))), { button: "right" }); await settle(300);
let mt = await menuTxt();
check(["Alinear a la izquierda", "Distribuir horizontalmente", "Agrupar", "Eliminar"].every((t) => mt.some((m) => m.includes(t))), "multi-select context menu has align/distribute/group");
await clickMenu("Alinear a la izquierda");
const al = await Promise.all([A, B2, C].map(st));
check(al.every((a) => a.x === 0), "align left puts all at x=0");
await reset();

/* ---- keyboard: nudge, copy/paste/duplicate, delete, undo ---- */
await vis(C).locator(".vh").click({ force: true });
const cx = (await st(C)).x;
await p.keyboard.press("ArrowRight"); await settle(300);
check((await st(C)).x === cx + 1, "ArrowRight nudges selected visual");
await p.keyboard.press("ArrowDown"); await settle(200);
const n0 = await count();
await p.keyboard.press("Control+c"); await p.keyboard.press("Control+v"); await settle(600);
check((await count()) === n0 + 1, "Ctrl+C / Ctrl+V pastes a copy");
await p.keyboard.press("Control+d"); await settle(600);
check((await count()) === n0 + 1, "Ctrl+D no duplica (como Desktop 2.159)");
await p.keyboard.press("Delete"); await settle(500);
check((await count()) === n0, "Delete removes the selected (pasted) visual");
await p.keyboard.press("Control+z"); await settle(700);
check((await count()) === n0 + 1, "Ctrl+Z restores the deleted visual");
await p.keyboard.press("Control+y"); await settle(700);
check((await count()) === n0, "Ctrl+Y redoes the delete");
// remove extras so layout is back to 3 visuals
await p.evaluate((keep) => { page().visuals = page().visuals.filter((v) => keep.includes(v.id)); S.sel = null; S.multi = new Set(); saveReport(); renderCanvas(); }, [A, B2, C]);
await settle(1200);

/* ---- tooltip and hover ---- */
const bar = vis(A).locator(".mk[data-cat]").first();
r = await bb(bar); await p.mouse.move(...ctr(r)); await settle(300);
const tip = p.locator(".vtip");
const tipOk = (await tip.isVisible()) && /\d/.test(await tip.innerText());
const tb = await tip.boundingBox();
check(tipOk, "hover on a bar shows a tooltip with values: " + JSON.stringify((await tip.innerText()).slice(0, 40)));
check(tb && Math.abs(tb.x - (ctr(r)[0] + 14)) < 30 && Math.abs(tb.y - (ctr(r)[1] - 16)) < 30, "tooltip follows the pointer (offset +13/-16 px as Desktop)");
await p.mouse.move(5, 5); await settle(200);
check(!(await tip.isVisible()), "tooltip hides on leave");

/* ---- click, ctrl+click multi, empty click, Esc ---- */
const bars = vis(A).locator(".mk[data-cat]");
const nb = await bars.count();
await bars.nth(0).click({ force: true }); await settle(900);
check(await p.evaluate(() => S.cross && S.cross.values.length === 1), "click on a bar cross-filters");
check((await vis(A).locator(".mk.dim").count()) >= 1, "other bars are dimmed");
await bars.nth(1).click({ force: true, modifiers: ["Control"] }); await settle(900);
check(await p.evaluate(() => S.cross && S.cross.values.length === 2), "Ctrl+click adds a second data point");
check((await vis(A).locator(".mk.dim").count()) === Math.max(0, nb - 2), "only unselected bars dimmed (" + (await vis(A).locator(".mk.dim").count()) + ")");
await bars.nth(1).click({ force: true, modifiers: ["Control"] }); await settle(900);
check(await p.evaluate(() => S.cross && S.cross.values.length === 1), "Ctrl+click on a selected point deselects it");
r = await bb(vis(A).locator(".vb")); await p.mouse.click(r.x + 4, r.y + 4); await settle(800);
check(await p.evaluate(() => !S.cross), "click on blank space in the visual clears the selection");
await bars.nth(0).click({ force: true }); await settle(700);
await p.keyboard.press("Escape"); await settle(700);
check(await p.evaluate(() => !S.cross), "Esc clears data selection");

/* ---- data point context menu: Include / Exclude ---- */
await bars.nth(0).click({ button: "right", force: true }); await settle(300);
mt = await menuTxt();
check(["Incluir", "Excluir", "Obtener detalles", "Copia", "Mostrar como tabla", "Mostrar punto de datos como tabla", "Resumir", "Expandir al siguiente nivel"].every((t) => mt.some((m) => m.includes(t))), "data-point menu: " + mt.length + " items");
await clickMenu("Excluir"); await settle(900);
check((await p.evaluate((id) => (visual(id).filters || []).length, A)) === 1 && (await vis(A).locator(".mk[data-cat]").count()) === nb - 1, "Exclude removes that category from the visual (" + (nb - 1) + " bars)");
await p.evaluate((id) => { visual(id).filters = []; saveReport(); renderCanvas(); }, A); await settle(900);
await vis(A).locator(".mk[data-cat]").nth(0).click({ button: "right", force: true }); await settle(300);
await clickMenu("Incluir"); await settle(900);
check((await vis(A).locator(".mk[data-cat]").count()) === 1, "Include keeps only that category");
await p.evaluate((id) => { visual(id).filters = []; saveReport(); renderCanvas(); }, A); await settle(900);

/* ---- «Mostrar punto de datos como tabla» (medido en Desktop 2.160, notes/41 A): vista con los registros del punto ---- */
await bars.nth(0).click({ button: "right", force: true }); await settle(300);
await clickMenu("Mostrar punto de datos como tabla"); await settle(1500);
check((await p.locator(".ptview").count()) === 1 && (await p.locator(".ptview").innerText()).includes("Volver al informe"), "Mostrar punto de datos como tabla abre la vista con «Volver al informe»");
const ptRows = await p.locator(".ptview tbody tr").count(), ptColsN = await p.locator(".ptview thead th").count();
check(ptRows > 0 && ptColsN > 0, `la vista muestra ${ptRows} registros con ${ptColsN} columnas`);
const ptHead = await p.locator(".ptview thead").innerText();
check(/Categoria/.test(ptHead), "las columnas usadas en el visual encabezan la tabla (" + ptHead.replace(/\s+/g, " ").slice(0, 80) + ")");
const [pdl] = await Promise.all([p.waitForEvent("download", { timeout: 8000 }), (async () => { await p.locator('.ptview [aria-label="Más opciones"]').click(); await settle(200); await clickMenu("Exportar datos"); })()]);
check(/\.csv$/.test(pdl.suggestedFilename()), "Exportar datos desde la vista del punto descarga " + pdl.suggestedFilename());
await p.locator(".ptview .primary").click(); await settle(1200);
check((await p.locator(".ptview").count()) === 0 && (await vis(A).locator(".mk[data-cat]").count()) === nb, "«Volver al informe» cierra la vista y restaura el informe");

/* ---- visual context menu, order, lock, export, table, sort ---- */
r = await bb(vis(A).locator(".vh")); await p.mouse.click(...ctr(r), { button: "right" }); await settle(300);
mt = await menuTxt();
check(["Copia", "Agrupar", "Mostrar como tabla", "Analizar", "Resumir", "Nuevo cálculo visual", "Configurar una respuesta"].every((t, i) => mt[i]?.includes(t)) && mt.length === 7, "clic derecho en un gráfico: lista de Desktop (notes/68 R101) " + mt.join(" | "));
await p.keyboard.press("Escape"); await settle(200);
check((await p.locator(".ix-menu").count()) === 0, "Esc closes the menu");
// orden y bloqueo: clic derecho en la tabla, que conserva esas entradas
await vis(C).locator(".vh").click({ button: "right", force: true }); await settle(300);
mt = await menuTxt();
check(["Copiar", "Modo de enfoque", "Traer al frente", "Enviar al fondo", "Bloquear", "Eliminar"].every((t) => mt.some((m) => m.includes(t))), "visual context menu items");
check(!mt.some((m) => /Exportar datos/.test(m)), "el clic derecho ya no ofrece «Exportar datos» (solo en el menú «…», medido en Desktop)");
await clickMenu("Enviar al fondo");
check((await p.evaluate(() => page().visuals[0].id)) === C, "Enviar al fondo moves it first in z-order");
await vis(C).locator(".vh").click({ button: "right", force: true }); await settle(300); await clickMenu("Traer al frente");
check((await p.evaluate(() => page().visuals.at(-1).id)) === C, "Traer al frente moves it last");
await vis(C).locator(".vh").click({ button: "right", force: true }); await settle(300); await clickMenu("Bloquear");
const lk = await st(C);
let rc = await bb(vis(C).locator(".vh")); await drag(...ctr(rc), ctr(rc)[0] + 80, ctr(rc)[1] + 80);
const lk2 = await st(C);
check(lk.locked && lk2.x === lk.x && lk2.y === lk.y, "locked visual cannot be moved");
await vis(C).locator(".vh").click({ button: "right", force: true }); await settle(300); await clickMenu("Desbloquear");
r = await bb(vis(A).locator(".vh"));
// Desktop 2.160 abre directamente el guardado de CSV desde el menú «…» del visual (notes/41, §A); el clic derecho ya no lo ofrece.
await vis(A).locator(".vh").click({ force: true }); await settle(300); // selecciona el visual: muestra los .vicons
await vis(A).locator('.vicons [data-i="more"]').click({ force: true }); await settle(300);
const [dl] = await Promise.all([p.waitForEvent("download", { timeout: 8000 }), clickMenu("Exportar datos")]);
check(/\.csv$/.test(dl.suggestedFilename()), "Exportar datos downloads " + dl.suggestedFilename());
await p.mouse.click(...ctr(r), { button: "right" }); await settle(300); await clickMenu("Mostrar como tabla");
check((await vis(A).locator("table.grid").count()) === 1, "Mostrar como tabla swaps chart for table");
await p.mouse.click(...ctr(r), { button: "right" }); await settle(300); await clickMenu("Mostrar como gráfico");
check((await vis(A).locator("table.grid").count()) === 0, "Mostrar como gráfico returns");

/* ---- sort axis ---- */
const firstCat = () => vis(A).locator(".mk[data-cat]").first().getAttribute("data-cat");
const c0 = await firstCat();
await vis(A).locator(".vh").click({ force: true }); await vis(A).locator('.vicons [data-i="more"]').click({ force: true }); await settle(300);
await clickMenu("Ordenar por"); await settle(200); await clickMenu("Categoria");
await settle(900);
const c1 = await firstCat();
check(await p.evaluate(() => visual(S.sel)._o?.col === 0), "Ordenar eje by category applied (" + c0 + " -> " + c1 + ")");

/* ---- header icons / focus mode / spotlight ---- */
await p.mouse.move(5, 5); await settle(200);
check(!(await vis(B2).locator(".vicons").isVisible()), "header icons hidden when not hovered/selected");
r = await bb(vis(B2)); await p.mouse.move(r.x + r.width / 2, r.y + 20); await settle(200);
check(await vis(B2).locator(".vicons").isVisible(), "header icons appear on hover");
await vis(B2).locator('.vicons [data-i="focus"]').click(); await settle(900);
const fb = await bb(vis(B2)), pb = await bb(p.locator("#canvas"));
check(fb.width > pb.width * 0.9 && (await p.locator(".visual:not(.ix-focus)").first().evaluate((e) => getComputedStyle(e).visibility)) === "hidden", "Focus mode fills the page and hides others");
await p.keyboard.press("Escape"); await settle(700);
check((await p.locator(".ix-focus").count()) === 0, "Esc leaves focus mode");
await vis(B2).locator('.vicons [data-i="more"]').click({ force: true }); await settle(300);
await clickMenu("Destacados"); await settle(300);
check((await p.locator("#canvas.ix-spotting").count()) === 1 && (await p.locator(".visual.ix-spot").count()) === 1, "Spotlight dims other visuals");
await p.keyboard.press("Escape"); await settle(300);

/* ---- table: header sort, column resize ---- */
const th = vis(C).locator("thead th").nth(1);
await th.click({ force: true }); await settle(900);
const asc = await vis(C).locator("tbody tr td.num").allInnerTexts();
await vis(C).locator("thead th").nth(1).click({ force: true }); await settle(900);
const desc = await vis(C).locator("tbody tr td.num").allInnerTexts();
check(asc.length > 1 && asc.join() !== desc.join(), "table header click toggles sort");
const h0 = await bb(vis(C).locator("thead th").nth(0)), grip = vis(C).locator("thead th .ix-rz").first();
const gb = await bb(grip);
await drag(...ctr(gb), ctr(gb)[0] + 60, ctr(gb)[1], 6);
const h1 = await bb(vis(C).locator("thead th").nth(0));
check(h1.width > h0.width + 20, `column resizes by dragging header edge (${Math.round(h0.width)} -> ${Math.round(h1.width)})`);

/* ---- legend ---- */
const LG = await mkv("column", [G("Productos", "Categoria")], [SUM], 10, 9, 10, 7, { fields: undefined });
await p.evaluate((id) => { const v = visual(id); v.fields.series = [{ table: "Calendario", column: "Año" }]; v.fields.groups = [{ table: "Productos", column: "Categoria" }]; v.fields.values = [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }]; saveReport(); renderCanvas(); }, LG);
await settle(1500);
const li = vis(LG).locator(".vlegend .li");
if ((await li.count()) > 1) {
  await li.nth(0).hover(); await settle(200);
  check((await vis(LG).locator(".vlegend .li.off").count()) === (await li.count()) - 1, "legend hover highlights one series");
  await p.mouse.move(5, 5); await li.nth(1).click(); await settle(200);
  check((await vis(LG).locator(".vlegend .li.off").count()) === (await li.count()) - 1, "legend click isolates a series");
  await li.nth(1).click(); await p.mouse.move(5, 5); await settle(200);
  check((await vis(LG).locator(".vlegend .li.off").count()) === 0, "second click restores all series");
} else check(false, "legend present (needs >1 series)");

/* ---- page tabs ---- */
const tabs = () => p.locator("#pagebar .pg");
const np = await tabs().count();
await tabs().nth(np - 1).click({ button: "right" }); await settle(300);
mt = await menuTxt();
check(["Cambiar nombre", "Duplicar", "Ocultar", "Eliminar"].every((t) => mt.some((m) => m.includes(t))), "page tab context menu");
await clickMenu("Duplicar"); await settle(700);
check((await tabs().count()) === np + 1 && /Duplicado de/.test(await tabs().nth(np).innerText()), "Duplicar página adds a copy");
await p.keyboard.press("F2"); await settle(300);
check((await p.locator("#pagebar .pg-edit").count()) === 0, "F2 no hace nada (como Desktop 2.159)");
await tabs().nth(np).dblclick(); await settle(200);
check((await p.locator("#pagebar .pg-edit").count()) === 1, "double click renames inline");
await p.keyboard.press("Escape"); await settle(300);
const nameFirst = await tabs().nth(0).innerText(), nameLast = (await tabs().nth(np).innerText()).trim();
const t0 = await bb(tabs().nth(0)), tl = await bb(tabs().nth(np));
await drag(...ctr(tl), t0.x + 4, ctr(t0)[1], 10);
check((await tabs().nth(0).innerText()).trim() === nameLast, "dragging a tab reorders pages");
await p.evaluate(() => { S.report.home = S.report.pages[S.report.pages.length - 1].id; });
await tabs().nth(0).click({ button: "right" }); await settle(300); await clickMenu("Ocultar"); await settle(400);
check((await p.locator("#pagebar .pg.hid").count()) === 1, "Ocultar página marks tab hidden");
await tabs().nth(0).click({ button: "right" }); await settle(300); await clickMenu("Ocultar"); await settle(300);
await tabs().nth(0).click({ button: "right" }); await settle(300); await clickMenu("Eliminar"); await settle(500);
check((await tabs().count()) === np, "Eliminar page from menu");

/* ---- zoom ---- */
const z0 = await p.evaluate(() => S.zEff);
await p.mouse.move(cv.x + 100, cv.y + 100); await p.keyboard.down("Control"); await p.mouse.wheel(0, -100); await p.keyboard.up("Control"); await settle(300);
check((await p.evaluate(() => S.zEff)) > z0, "Ctrl+wheel zooms the page");
await p.click("#zoomfit"); await settle(200);

await p.screenshot({ path: `${out}/interact.png` });
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await p.close().catch(() => {}); await ctx.close().catch(() => {}); await b.close().catch(() => {});
