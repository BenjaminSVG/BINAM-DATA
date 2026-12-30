// Interaction test, part 3 (show value as, alias, drill-through dialog, matrix series) (real mouse events): node ui_interact2.mjs <url> <outdir>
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

/* ---- show value as % + alias ---- */
const A = await mkv("column", [G("Productos", "Categoria")], [SUM], 0, 0);
await settle(1200);
await vis(A).locator(".vh").click({ force: true }); await settle(400);
const ctxChip = async (t) => { await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" }); await settle(300); await clickMenu(t); await settle(1200); };
await ctxChip("Porcentaje de total general");
const tipTxt = async () => { await vis(A).locator(".mk[data-cat]").first().hover({ force: true }); await settle(300); return p.locator(".vtip").innerText(); };
const t1 = await tipTxt();
check(/%/.test(t1), "Mostrar valor como % del total: tooltip shows percent (" + t1.split(String.fromCharCode(10)).join(" | ") + ")");
await ctxChip("Ningún cálculo");
check(!/%/.test(await tipTxt()), "Ningún cálculo restores raw values");
await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" }); await settle(300); await clickMenu("Cambiar nombre");
await p.locator(".ix-dlg input").fill("Unidades"); await p.keyboard.press("Enter"); await settle(1200);
check((await p.locator('#vizpane .well[data-well="values"] .chip').first().innerText()).includes("Unidades"), "alias shows in the well chip");
check(/Unidades/.test(await tipTxt()), "alias shows in the tooltip");

/* ---- drill-through field well (no prompt); Desktop has no page-menu entry (notes/68 R102) ---- */
let prompted = false; p.removeAllListeners("dialog"); p.on("dialog", (d) => { prompted = true; d.accept(); });
await p.evaluate(() => { addPage(); S.sel = null; S.vtab = "build"; renderAll(); }); await settle(500);
await p.evaluate(() => { const dt = new DataTransfer(); dt.setData("text/plain", JSON.stringify({ kind: "column", table: "Productos", column: "Categoria" })); document.querySelector('[data-well="drillthrough"]').dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true })); });
await settle(400);
check(await p.evaluate(() => { const d = S.report.pages.at(-1).drillthrough; return d && d.table === "Productos" && d.column === "Categoria"; }) && !prompted, "page drill-through field chosen without prompt()");

/* ---- matrix +/- with series ---- */
await p.evaluate(() => { S.page = 0; renderAll(); }); await settle(500);
const M = await mkv("matrix", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUM], 0, 9, 14, 8, {});
await p.evaluate((id) => { visual(id).format = { ...visual(id).format, tbl: { ...visual(id).format?.tbl, stepped: false } }; saveReport(); renderCanvas(); }, M); // diseño tabular (R138: el compacto se prueba en ui_ronda3)
await p.evaluate((id) => { const v = visual(id); v.fields.series = [{ table: "Productos", column: "Categoria" }]; saveReport(); renderCanvas(); }, M);
await settle(2500);
const pm = vis(M).locator(".ix-pm"), vrows = () => vis(M).locator("tbody tr").evaluateAll((t) => t.filter((x) => x.style.display !== "none").length);
const n0 = await vrows();
check((await pm.count()) >= 1, "matrix with series shows +/-");
await pm.first().click(); await settle(2200);
const n1 = await vrows();
const cells = await vis(M).locator("tbody tr").first().locator("td.num").allInnerTexts();
check(n1 < n0 && cells.some((c) => c.trim() !== ""), `collapsing with series keeps subtotals (${n0} -> ${n1} rows; ${cells.join(" ")})`);

/* ---- header filter icon ---- */
await p.evaluate(([id, pg]) => { S.page = pg; renderAll(); visual(id).filters = [{ table: "Productos", column: "Categoria", kind: "basic", values: ["Bikes"] }]; saveReport(); renderCanvas(); }, [A, home]); await settle(1200);
check((await vis(A).locator('.vicons [data-i="filter"]').count()) === 1, "filter icon on visuals with filters");
await p.screenshot({ path: `${out}/interact2.png` });
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
