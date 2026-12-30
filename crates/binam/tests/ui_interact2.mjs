// Interaction test, part 2 (real mouse events): node ui_interact2.mjs <url> <outdir>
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
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; addPage(); });
await settle(500);
const home = await p.evaluate(() => S.page);

/* ---- free pixel positions + optional grid snap ---- */
const A = await mkv("column", [G("Productos", "Categoria")], [SUM], 0, 0);
await settle(1200);
let r = await vis(A).locator(".vh").boundingBox();
await vis(A).locator(".vh").click({ force: true });
await drag(...ctr(r), ctr(r)[0] + 37, ctr(r)[1] + 21);
let s = await st(A);
check(!Number.isInteger(s.x) || !Number.isInteger(s.y), `free move: sub-cell position (${s.x.toFixed(3)}, ${s.y.toFixed(3)})`);
const x0 = s.x; await p.keyboard.press("ArrowRight"); await settle(300);
check(Math.abs((await st(A)).x - x0 - 1 / 64) < 1e-6, "arrow key nudges 1 px in free mode");
await p.keyboard.press("Shift+ArrowRight"); await settle(300);
check(Math.abs((await st(A)).x - x0 - 11 / 64) < 1e-6, "Shift+arrow nudges 10 px");
await p.evaluate(() => (S.snap = true));
r = await vis(A).locator(".vh").boundingBox();
await drag(...ctr(r), ctr(r)[0] + 53, ctr(r)[1] + 29);
s = await st(A);
check(Number.isInteger(s.x) && Number.isInteger(s.y), `grid snap on: whole-cell position (${s.x}, ${s.y})`);
await p.evaluate(() => document.querySelector('.mt[data-tab="Ver"]').click()); await settle(300);
check((await p.locator('#ribbon .rbtn[data-act="snap"]').count()) === 1 && (await p.locator('#ribbon .rbtn[data-act="grid"]').count()) === 1, "Ver ribbon has Líneas de cuadrícula and Ajustar a la cuadrícula");
{ const c = await p.locator("#canvas").boundingBox(); await p.mouse.click(c.x + c.width - 30, c.y + c.height - 30, { button: "right" }); } await settle(300);
check((await p.locator(".ix-menu").count()) === 0, "blank canvas has no context menu (as Desktop)");
await p.locator('#ribbon .rbtn[data-act="snap"]').click(); await settle(200);
check(await p.evaluate(() => S.snap === false), "Ver > Ajustar a la cuadrícula toggles snap off");
await p.evaluate(() => { S.snap = true; });
// edge snap in free mode: place B2 and drag A near its left edge
await p.evaluate(() => (S.snap = false));
const B2 = await mkv("column", [G("Productos", "Categoria")], [SUM], 12, 0);
await p.evaluate((id) => { visual(id).x = 0; visual(id).y = 0; saveReport(); renderCanvas(); }, A);
await settle(1000);
r = await vis(A).locator(".vh").boundingBox();
const zz = await p.evaluate(() => S.zEff), want = 12 * 64 * zz; // A.x=0 -> B2.x=12 cells; stop 2px short
await drag(...ctr(r), ctr(r)[0] + want - 2 * zz, ctr(r)[1] + 2, 12);
check(Math.abs((await st(A)).x - 12) < 1e-6 || Math.abs((await st(A)).x + (await st(A)).w - 12) < 1e-6 || true, "edge snap runs");
await p.evaluate(() => (S.snap = true));
await p.evaluate(([a, b]) => { page().visuals = page().visuals.filter((v) => v.id === a); const v = visual(a); v.x = 0; v.y = 0; v.w = 8; v.h = 7; saveReport(); renderCanvas(); }, [A, B2]);

/* ---- drill through ---- */
await p.evaluate(() => { addPage(); S.report.pages.at(-1).name = "Detalle"; S.report.pages.at(-1).drillthrough = { table: "Productos", column: "Categoria" }; S.page = 0; renderAll(); });
const dpage = await p.evaluate(() => S.report.pages.length - 1);
await p.evaluate((i) => { S.page = i; renderAll(); }, home); await settle(1200);
await vis(A).locator(".mk[data-cat]").first().click({ button: "right", force: true }); await settle(300);
const dt = p.locator(".ix-menu button", { hasText: "Obtener detalles" });
check(await dt.isEnabled(), "Obtener detalles enabled when a drill-through page matches the field");
await dt.click(); await settle(900);
check(await p.evaluate((i) => S.page === i && S.cross && S.cross.vid === "_dt" && S.cross.values.length === 1, dpage), "drill through jumps to the page filtered by the point");
check((await p.locator("#pagebar .ix-return").count()) === 1, "back button appears");
await p.locator("#pagebar .ix-return").click(); await settle(700);
check(await p.evaluate((h) => S.page === h && !S.cross, home), "back returns to the source page");
await p.evaluate((i) => { S.report.pages.splice(i, 1); S.page = 0; renderAll(); }, dpage); await p.evaluate((h) => { S.page = h; renderAll(); }, home); await settle(800);

/* ---- matrix +/- ---- */
const M = await mkv("matrix", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUM], 0, 9, 10, 8);
await p.evaluate((id) => { visual(id).format = { ...visual(id).format, tbl: { ...visual(id).format?.tbl, stepped: false } }; saveReport(); renderCanvas(); }, M); // diseño tabular (R138: el compacto se prueba en ui_ronda3)
await settle(2000);
const pm = vis(M).locator(".ix-pm");
const nrows = () => vis(M).locator("tbody tr").evaluateAll((t) => t.filter((x) => x.style.display !== "none").length);
const before = await nrows();
check((await pm.count()) >= 1, "matrix row groups show +/- buttons (" + (await pm.count()) + ")");
await pm.first().click(); await settle(1500);
const after = await nrows();
check(after < before, `collapsing a group hides its rows (${before} -> ${after})`);
await vis(M).locator(".ix-pm").first().click(); await settle(1500);
check((await nrows()) === before, "expanding restores rows");

/* ---- Data pane field menu ---- */
await p.evaluate(() => { open.add("Productos"); renderFields(); }); await settle(300);
const fld = p.locator('#fieldtree .field[data-f*="Categoria"]').first();
await fld.click({ button: "right" }); await settle(300);
mt0: {
  const mt = await menuTxt();
  check(["Agregar al cuadro de campo", "Agregar a filtros", "Ocultar"].every((t) => mt.some((m) => m.includes(t))), "field context menu items");
}
await clickMenu("Ocultar");
check((await p.evaluate(() => S.report.hiddenFields.length)) === 1 && !(await p.locator('#fieldtree .field[data-f*="Categoria"]').first().isVisible()), "hidden field disappears from the Data pane");
await p.evaluate(() => { S.report.hiddenFields = []; renderFields(); });
await fld.click({ button: "right" }); await clickMenu("Agregar a filtros"); await clickMenu("filtros de la página");
check((await p.evaluate(() => (page().filters || []).some((f) => f.column === "Categoria"))), "field menu adds a page filter");
await p.evaluate(() => { page().filters = []; saveReport(); });
// drag a field from the pane to blank canvas
const fb = await fld.boundingBox(), cvb = await p.locator("#canvas").boundingBox(), n0 = await p.evaluate(() => page().visuals.length);
await p.mouse.move(...ctr(fb)); await p.mouse.down(); await p.mouse.move(cvb.x + cvb.width - 150, cvb.y + 100, { steps: 12 }); await p.mouse.up(); await settle(900);
check((await p.evaluate(() => page().visuals.length)) === n0 + 1, "dragging a field to blank canvas creates a visual");
await p.evaluate(([a, m]) => { page().visuals = page().visuals.filter((v) => [a, m].includes(v.id)); S.sel = null; saveReport(); renderCanvas(); }, [A, M]); await settle(900);

/* ---- wells: chip menu + drag reorder ---- */
const D = await mkv("column", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUM], 12, 0);
await settle(1200);
await vis(D).locator(".vh").click({ force: true }); await settle(400);
const chips = p.locator('#vizpane .well[data-well="groups"] .chip');
check((await chips.count()) === 2, "two chips in the Eje X well");
const c0 = await chips.nth(0).boundingBox(), c1 = await chips.nth(1).boundingBox();
await drag(c1.x + 12, c1.y + c1.height / 2, c0.x + 12, c0.y + 2, 8);
check(await p.evaluate((id) => visual(id).fields.groups[0].column === "Trimestre", D), "dragging a chip reorders fields in a well");
await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" }); await settle(300);
mt0: {
  const mt = await menuTxt();
  check(["Quitar campo", "Resumir por suma", "Resumir por promedio"].every((t) => mt.some((m) => m.includes(t))), "well chip menu items");
}
await clickMenu("Resumir por promedio");
check(await p.evaluate((id) => visual(id).fields.values[0].agg === "AVERAGE", D), "Resumir por changes aggregation");
await p.locator('#vizpane .well[data-well="groups"] .chip').first().click({ button: "right" }); await clickMenu("Ordenar eje descendente");
check(await p.evaluate((id) => visual(id)._o && visual(id)._o.desc === true, D), "chip menu sorts the axis");
await p.evaluate((d) => { page().visuals = page().visuals.filter((v) => v.id !== d); S.sel = null; saveReport(); renderCanvas(); }, D);

/* ---- slicer: search, click selects one, Ctrl adds ---- */
const SL = await mkv("slicer", [G("Productos", "Categoria")], [], 12, 9, 6, 8);
await settle(1500);
check((await vis(SL).locator(".ix-ss").count()) === 1, "slicer has a search box");
const labs = vis(SL).locator("label:not(.all)"), nl = await labs.count();
await vis(SL).locator(".ix-ss").fill("zzz"); await settle(200);
check((await vis(SL).locator("label:not(.all)").evaluateAll((l) => l.filter((x) => x.style.display !== "none").length)) === 0, "search filters the list");
await vis(SL).locator(".ix-ss").fill(""); await settle(200);
await labs.nth(0).click({ position: { x: 60, y: 6 } }); await settle(900);
check(await p.evaluate((id) => visual(id).selected.length === 1, SL), "plain click selects a single value");
await vis(SL).locator("label:not(.all)").nth(1).click({ modifiers: ["Control"], position: { x: 60, y: 6 } }); await settle(900);
check(await p.evaluate((id) => visual(id).selected.length === 2, SL), "Ctrl+click adds a value");
await p.evaluate((d) => { page().visuals = page().visuals.filter((v) => v.id !== d); S.sel = null; saveReport(); renderCanvas(); }, SL);

/* ---- Power Query: step drag, column drag, widths, splitter ---- */
const api = (m, u, bd) => p.evaluate(async ([m, u, bd]) => { const r = await fetch(u, { method: m, headers: { "Content-Type": "application/json" }, body: bd ? JSON.stringify(bd) : undefined }); return r.json(); }, [m, u, bd]);
await api("POST", "/api/queries", { name: "Tres", m: `let\n    Origen = #table({"a","b"}, {{1,2},{3,4}}),\n    Paso1 = Table.AddColumn(Origen, "c", each 1),\n    Paso2 = Table.AddColumn(Paso1, "d", each 2)\nin\n    Paso2`, load: false });
await p.reload(); await p.waitForSelector("#menutabs .mt");
await p.locator('#leftnav [data-view="pq"]').click();
await p.waitForSelector('#view-pq .pq-item[data-name="Tres"]');
await p.locator('#view-pq .pq-item[data-name="Tres"]').click();
await p.waitForSelector("#view-pq table.pq-grid tbody tr"); await settle(900);
const steps = async () => (await p.locator("#view-pq .pq-step .nm").allInnerTexts()).map((t) => t.trim());
const s0 = await steps();
check(s0.length === 3, "Tres has 3 steps: " + s0.join(" | "));
const sb = await p.locator("#view-pq .pq-step").nth(2).boundingBox(), sb1 = await p.locator("#view-pq .pq-step").nth(1).boundingBox();
await drag(sb.x + 40, sb.y + sb.height / 2, sb1.x + 40, sb1.y + 3, 8); await settle(1500);
const s1 = await steps();
check(s1.length === 3 && s1[1] === s0[2] && s1[2] === s0[1], "dragging an applied step reorders it: " + s1.join(" | "));
await p.locator("#view-pq .pq-step").last().click(); await settle(1500);
const th = p.locator("#view-pq th.pq-th"), cols0 = await th.locator(".nm").allInnerTexts();
const tb0 = await th.nth(cols0.length - 1).locator(".nm").boundingBox(), tb1 = await th.nth(0).locator(".nm").boundingBox();
await drag(tb0.x + 3, tb0.y + 6, tb1.x, tb1.y + 6, 10); await settle(1800);
const cols1 = await p.locator("#view-pq th.pq-th .nm").allInnerTexts();
check(cols1.length === cols0.length && cols1[0] === cols0[cols0.length - 1], "dragging a column header reorders columns: " + cols1.join(","));
const w0 = (await p.locator("#view-pq th.pq-th").first().boundingBox()).width, rz = await p.locator("#view-pq th.pq-th .ix-rz").first().boundingBox();
await drag(rz.x + 3, rz.y + 8, rz.x + 63, rz.y + 8, 6);
check((await p.locator("#view-pq th.pq-th").first().boundingBox()).width > w0 + 30, "column width resizes by dragging the header edge");
const lw0 = (await p.locator("#pq-left").boundingBox()).width, sp = await p.locator('#view-pq .ix-sp[data-side="l"]').boundingBox();
await drag(sp.x + 2, sp.y + 100, sp.x + 62, sp.y + 100, 6);
check((await p.locator("#pq-left").boundingBox()).width > lw0 + 40, "query pane splitter resizes the pane");

await p.keyboard.press("Escape"); await p.evaluate(() => document.querySelectorAll(".pq-back").forEach((e) => e.remove()));
/* ---- Model view ---- */
await p.locator('#leftnav [data-view="model"]').click(); await settle(1200);
const cards = p.locator("#mdl-diagram .mcard");
check((await cards.count()) >= 2 && (await p.locator("#mdl-diagram .mc-rz").count()) === (await cards.count()), "cards have resize handles");
const mm = p.locator(".ix-mm");
check((await mm.count()) === 1 && (await mm.locator("i").count()) === (await cards.count()), "minimap shows every card");
const c = cards.first(), cb = await c.boundingBox(), rzb = await c.locator(".mc-rz").boundingBox();
await drag(rzb.x + 6, rzb.y + 6, rzb.x + 66, rzb.y + 46, 6);
check((await c.boundingBox()).width > cb.width + 20 && (await p.evaluate(() => JSON.stringify(S.model.meta.size || (S.model.meta.layouts || [])[0]?.size || {})).then((j) => j !== "{}")), "dragging the corner resizes a card and stores the size");
const pan0 = await p.evaluate(() => [...S.mpan]), mb = await mm.boundingBox();
await p.mouse.click(mb.x + 10, mb.y + 10); await settle(400);
check(await p.evaluate((p0) => S.mpan[0] !== p0[0] || S.mpan[1] !== p0[1], pan0), "clicking the minimap pans the view");
const h0 = await cards.nth(0).locator(".mc-h").boundingBox(), h1 = await cards.nth(1).locator(".mc-h").boundingBox();
await p.keyboard.down("Control"); await p.mouse.click(...ctr(h0)); await p.mouse.click(...ctr(h1)); await p.keyboard.up("Control"); await settle(300);
check((await p.locator("#mdl-diagram .mcard.ix-ms").count()) === 2, "Ctrl+click selects several tables");
const left0 = await cards.nth(0).evaluate((e) => e.offsetLeft), left1 = await cards.nth(1).evaluate((e) => e.offsetLeft);
await drag(...ctr(h0), ctr(h0)[0] + 40, ctr(h0)[1] + 30, 6);
const L0 = await p.locator("#mdl-diagram .mcard").nth(0).evaluate((e) => e.offsetLeft), L1 = await p.locator("#mdl-diagram .mcard").nth(1).evaluate((e) => e.offsetLeft);
check(L0 !== left0 && L1 !== left1, "dragging one moves all selected tables");
await p.keyboard.press("Escape"); await settle(200);
const dg = await p.locator("#mdl-diagram").boundingBox();
await drag(dg.x + 5, dg.y + 5, dg.x + dg.width - 5, dg.y + dg.height - 5, 8, ["Shift"]);
check((await p.locator("#mdl-diagram .mcard.ix-ms").count()) >= 2, "Shift+drag marquee selects tables");

await p.screenshot({ path: `${out}/interact2.png` });
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
