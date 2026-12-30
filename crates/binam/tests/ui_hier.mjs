// User hierarchies and automatic date/time in the UI (real mouse events): node ui_hier.mjs <url> <outdir>
// Crear jerarquía, Data pane tree, level drag, rename/delete, hierarchy -> visual with `hier` in /api/query (drill down/up/expand, matrix),
// INFO.HIERARCHIES/LEVELS rows, Opciones > Carga de datos > Fecha y hora automáticas and the "Jerarquía de fechas".
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith("js") ? "text/javascript" : "text/css" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("response", async (r) => { if (r.status() >= 400) console.log("HTTP " + r.status() + " " + String(r.request().postData()).slice(-260) + " => " + (await r.text()).slice(0, 200)); });
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const SUM = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const mkv = (type, groups, values, x, y, w = 9, h = 8) => p.evaluate(([type, groups, values, x, y, w, h]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; v.format.title = { text: type }; v.x = x; v.y = y; v.w = w; v.h = h; saveReport(); renderCanvas(); return v.id; }, [type, groups, values, x, y, w, h]);
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const clickMenu = async (t) => { await p.locator(".ix-menu button", { hasText: t }).first().click(); await settle(500); };
const hierDefs = () => p.evaluate(() => (S.model.meta.hierarchies || []).map((d) => ({ ...d })));
const queries = []; // bodies of POST /api/query
p.on("request", (r) => { if (r.method() === "POST" && r.url().endsWith("/api/query")) { try { queries.push(JSON.parse(r.postData())); } catch (e) { /* not json */ } } });
const lastHier = () => [...queries].reverse().find((q) => q.hier);
const api = (m, u, body) => p.evaluate(async ([m, u, body]) => { const r = await fetch(u, { method: m, headers: { "Content-Type": "application/json" }, body: body ? JSON.stringify(body) : undefined }); return { s: r.status, j: await r.json().catch(() => ({})) }; }, [m, u, body]);

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; addPage(); });
await settle(500);

/* ---- Crear jerarquía ---- */
await p.evaluate(() => { open.add("Productos"); renderFields(); });
await settle(300);
const fieldOf = (t, c) => p.locator("#fieldtree .tbl", { has: p.locator(".thead", { hasText: new RegExp("^\\s*" + t + "\\s*$") }) }).locator(".field", { has: p.locator(".fname", { hasText: new RegExp("^" + c + "$") }) }).first();
await fieldOf("Productos", "Categoria").click({ button: "right" }); await settle(300);
const mt = await p.locator(".ix-menu button", { hasText: "Crear jerarquía" }).first();
check(await mt.isEnabled(), "«Crear jerarquía» is enabled in the field menu of a column");
await mt.click(); await settle(900);
let hs = await hierDefs();
check(hs.length === 1 && hs[0].table === "Productos" && hs[0].levels.length === 1 && hs[0].levels[0] === "Categoria", `hierarchy created with the field as first level (${JSON.stringify(hs)})`);
check((await p.locator("#fieldtree .hwrap .hier .fname").first().innerText()) === hs[0].name, "the hierarchy shows in the Datos pane under its table");
await p.evaluate(() => { open.add("Productos"); renderFields(); });
await fieldOf("Productos", "Producto").click({ button: "right" }); await settle(300);
check((await menuTxtHas("Agregar a la jerarquía")), "column menu offers «Agregar a la jerarquía»");
async function menuTxtHas(t) { return (await p.locator(".ix-menu button").allInnerTexts()).some((x) => x.includes(t)); }
await p.locator(".ix-menu button", { hasText: "Agregar a la jerarquía" }).first().click(); await settle(300);
await p.locator(".ix-menu button", { hasText: hs[0].name }).last().click(); await settle(900);
hs = await hierDefs();
check(hs[0].levels.join() === "Categoria,Producto", `column added as second level (${hs[0].levels})`);

/* ---- nested levels + drag to reorder ---- */
await p.locator("#fieldtree .hwrap .harrow").first().click(); await settle(300); // a new hierarchy starts expanded: collapse hides the levels, expand shows them
check((await p.locator("#fieldtree .hwrap .hlevel").count()) === 0, "collapsing the hierarchy hides its levels");
await p.locator("#fieldtree .hwrap .harrow").first().click(); await settle(300);
check((await p.locator("#fieldtree .hwrap .hlevel").count()) === 2, "levels nest under the hierarchy when expanded");
await p.locator("#fieldtree .hlevel").nth(1).dragTo(p.locator("#fieldtree .hlevel").nth(0)); await settle(900);
hs = await hierDefs();
check(hs[0].levels.join() === "Producto,Categoria", `dragging a level onto another reorders (${hs[0].levels})`);
await p.locator("#fieldtree .hlevel").nth(0).click({ button: "right" }); await settle(300);
await clickMenu("Bajar nivel"); await settle(500);
hs = await hierDefs();
check(hs[0].levels.join() === "Categoria,Producto", "«Bajar nivel» in the level menu restores the order");

/* ---- rename ---- */
await p.locator("#fieldtree .hwrap .hier").first().click({ button: "right" }); await settle(300);
await clickMenu("Cambiar nombre");
await p.locator(".ix-dlg input").fill("Catalogo"); await p.keyboard.press("Enter"); await settle(900);
hs = await hierDefs();
check(hs[0].name === "Catalogo", "rename hierarchy from the menu");

/* ---- hierarchy -> visual: `hier` goes to /api/query ---- */
const C = await mkv("column", [], [SUM], 0, 0);
await settle(800);
await p.locator("#fieldtree .hwrap .hier").first().dragTo(vis(C)); await settle(1500);
let ch = await p.evaluate((id) => visual(id).fields.groups, C);
check(ch.length === 2 && ch.every((c) => c.hier === "Catalogo") && ch[0].column === "Categoria" && ch[1].column === "Producto", `dropping the hierarchy puts its levels in the axis (${JSON.stringify(ch.map((c) => c.column))})`);
let hq = lastHier();
check(hq && hq.hier.name === "Catalogo" && hq.hier.table === "Productos" && hq.hier.level === 0 && hq.hier.path.length === 0 && hq.hier.n === 1, `query carries hier level 0 (${JSON.stringify(hq && hq.hier)})`);
const nCat = await vis(C).locator(".mk[data-cat]").count();
check(nCat > 1, `chart draws the first level (${nCat} marks)`);
// drill: next level, expand, up
await vis(C).hover(); await settle(200);
queries.length = 0;
await vis(C).locator('.vt2[data-t="next"]').click(); await settle(1200);
hq = lastHier();
check(hq && hq.hier.level === 1 && !hq.hier.expand && hq.hier.path.length === 1 && hq.hier.path[0] === null, `«Ir al siguiente nivel» sends level 1 with path [null] (${JSON.stringify(hq && hq.hier)})`);
await vis(C).locator('.vt2[data-t="up"]').click(); await settle(800);
queries.length = 0;
await vis(C).locator('.vt2[data-t="expand"]').click(); await settle(1200);
hq = lastHier();
check(hq && hq.hier.expand === true && hq.hier.level === 1 && hq.hier.n === 2, `«Expandir un nivel» sends expand with 2 levels (${JSON.stringify(hq && hq.hier)})`);
await vis(C).locator('.vt2[data-t="up"]').click(); await settle(800);
queries.length = 0;
await vis(C).locator('.vt2[data-t="mode"]').click(); await settle(500);
await vis(C).locator(".mk[data-cat]").first().click({ force: true }); await settle(1200);
hq = lastHier();
check(hq && hq.hier.level === 1 && hq.hier.path.length === 1 && typeof hq.hier.path[0] === "string", `drill by clicking a bar sends the path (${JSON.stringify(hq && hq.hier)})`);
await p.evaluate((id) => { const v = visual(id); v.drill = { level: 0, path: [], mode: false, exp: false }; saveReport(); renderCanvas(); }, C);

/* ---- matrix ---- */
const MX = await mkv("matrix", [], [SUM], 9, 0, 11, 9);
await p.evaluate((id) => addField({ kind: "hier", table: "Productos", name: "Catalogo" }, visual(id)), MX); await settle(1500);
queries.length = 0; await p.evaluate((id) => redrawVisual(visual(id)), MX); await settle(1200);
hq = lastHier();
check(hq && hq.hier.expand === true && hq.hier.level === 1 && hq.groups.length === 2, `matrix rows use the hierarchy, all levels (${JSON.stringify(hq && hq.hier)})`);
const mxRows = () => vis(MX).locator("table.matrix tbody tr").count();
const closed = await mxRows(); // Desktop abre la matriz de dos niveles contraída (R138)
await vis(MX).locator("table.matrix .ix-pm").first().click(); await settle(1200);
check(closed >= 3 && (await mxRows()) > closed, `matrix rows drawn from the hierarchy (${closed} -> ${await mxRows()})`);

/* ---- model changes reach the visuals ---- */
await api("PUT", "/api/hierarchy", { table: "Productos", name: "Catalogo", levels: ["Categoria"] });
await p.evaluate(async () => { S.model = await api("GET", "/api/model"); renderAll(); }); await settle(1500);
ch = await p.evaluate((id) => visual(id).fields.groups.map((c) => c.column + ":" + (c.hier || "-")), C);
check(ch.join() === "Categoria:Catalogo", `removing a level updates the visual's chips (${ch})`);
await p.evaluate(() => HU.addLevel(HU.find("Productos", "Catalogo"), "Producto")); await settle(1200);
ch = await p.evaluate((id) => visual(id).fields.groups.map((c) => c.column), C);
check(ch.join() === "Categoria,Producto", "adding a level extends the chips (chip run follows the definition)");
await p.locator("#fieldtree .hwrap .hlevel").nth(1).click({ button: "right" }).catch(() => {}); await settle(200);
await p.keyboard.press("Escape"); await p.evaluate(() => IX.closeMenu());

/* ---- INFO.HIERARCHIES / INFO.LEVELS ---- */
let r = await api("POST", "/api/dax", { query: 'EVALUATE SELECTCOLUMNS(INFO.HIERARCHIES(), "n", [Name], "t", [TableID])' });
check(r.j.results && r.j.results[0].rows.length === 1 && r.j.results[0].rows[0][0] === "Catalogo", `INFO.HIERARCHIES returns the user hierarchy (${JSON.stringify(r.j.results && r.j.results[0].rows)})`);
r = await api("POST", "/api/dax", { query: 'EVALUATE SELECTCOLUMNS(INFO.LEVELS(), "o", [Ordinal], "n", [Name])' });
check(r.j.results && r.j.results[0].rows.map((x) => x[1]).join() === "Categoria,Producto", "INFO.LEVELS returns its levels with ordinals");

/* ---- delete: visuals keep their fields ---- */
await p.locator("#fieldtree .hwrap .hier").first().click({ button: "right" }); await settle(300);
await clickMenu("Eliminar"); await settle(1200);
check((await hierDefs()).length === 0 && (await p.locator("#fieldtree .hwrap").count()) === 0, "delete removes the hierarchy from the model and the Datos pane");
ch = await p.evaluate((id) => visual(id).fields.groups.map((c) => c.column + ":" + (c.hier || "-")), C);
check(ch.join() === "Categoria:-,Producto:-", `visuals keep the levels as plain fields (${ch})`);
r = await api("POST", "/api/dax", { query: "EVALUATE INFO.LEVELS()" });
check(r.j.results[0].rows.length === 0, "INFO.LEVELS is empty again");

/* ---- Fecha y hora automáticas ---- */
await p.evaluate(() => ACT.options("Carga de datos")); await settle(400);
check((await p.locator('.op input[data-k="autoDate"]').count()) === 1, "Opciones > Carga de datos (global) has «Fecha y hora automáticas»");
await p.evaluate(() => IX.closeMenu()); await p.locator(".md-f button", { hasText: "Cancelar" }).click(); await settle(300);
await p.evaluate(() => ACT.options("Carga de datos ")); await settle(400);
const chk = p.locator('.op input[data-k="autoDateFile"]');
check((await chk.count()) === 1 && !(await chk.isChecked()), "archivo actual: «Fecha y hora automáticas» starts off in Binam Data");
await chk.check(); await p.locator("#op-ok").click(); await settle(2500);
const autos = await p.evaluate(() => S.model.tables.filter((t) => t.name.startsWith("LocalDateTable_")).map((t) => t.name));
check(autos.length >= 1, `enabling creates the LocalDateTable tables (${autos.length})`);
check(await p.evaluate(() => S.model.meta.autodate === true), "the flag is saved in the model (meta.autodate)");
await p.evaluate(() => { open.add("Calendario"); open.add("Ventas"); renderFields(); }); await settle(500);
const dh = p.locator("#fieldtree .hier", { hasText: "Jerarquía de fechas" });
check((await dh.count()) >= 1, "«Jerarquía de fechas» shows under a date field in the Datos pane");
await dh.first().locator(".harrow").click(); await settle(300);
check((await p.locator("#fieldtree .hwrap.open .hlevel .fname").allInnerTexts()).slice(0, 4).join() === "Año,Trimestre,Mes,Día", "its levels are Año, Trimestre, Mes, Día");
const lt = autos.find((n) => n.endsWith("_Fecha")) || autos[0];
const mn = await api("POST", "/api/query", { measures: [{ agg: "SUM", table: "Ventas", column: "Cantidad" }], groups: [[lt, "Month"]], limit: 3 });
check(/^(enero|febrero|marzo)$/.test(String(mn.j.rows && mn.j.rows[0] && mn.j.rows[0][0])), `month names follow the culture (${mn.j.rows && mn.j.rows[0] && mn.j.rows[0][0]})`);
const QL = await api("POST", "/api/query", { measures: [], groups: [[lt, "Quarter"]], limit: 2 });
check(/^Trim\. 1$/.test(String(QL.j.rows[0][0])), `quarter label follows the culture (${QL.j.rows[0][0]})`);
const D = await mkv("column", [], [SUM], 0, 9, 9, 8);
await p.locator("#fieldtree .hwrap").filter({ hasText: "Jerarquía de fechas" }).first().locator(".hier").dragTo(vis(D)); await settle(1500);
ch = await p.evaluate((id) => visual(id).fields.groups.map((c) => c.column + ":" + c.hier), D);
check(ch.join() === "Year:Date Hierarchy,Quarter:Date Hierarchy,Month:Date Hierarchy,Day:Date Hierarchy", `date hierarchy dropped on a visual (${ch})`);
queries.length = 0;
await vis(D).hover(); await vis(D).locator('.vt2[data-t="next"]').click(); await settle(1200);
hq = lastHier();
check(hq && hq.hier.name === "Date Hierarchy" && hq.hier.level === 1 && hq.hier.path[0] === null, "drill on the date hierarchy goes through /api/query hier");
// off (the visual that used the automatic table goes first: it would fail, as in Desktop)
await p.evaluate((id) => deleteVisual(id), D); await settle(500);
await p.evaluate(() => ACT.options("Carga de datos ")); await settle(400);
await p.locator('.op input[data-k="autoDateFile"]').uncheck(); await p.locator("#op-ok").click(); await settle(2500);
check(await p.evaluate(() => !S.model.tables.some((t) => t.name.startsWith("LocalDateTable_")) && S.model.meta.autodate === false), "turning it off removes the automatic date tables");
check((await p.locator("#fieldtree .hier", { hasText: "Jerarquía de fechas" }).count()) === 0, "and the date hierarchy leaves the Datos pane");

await p.screenshot({ path: `${out}/hier.png` });
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
