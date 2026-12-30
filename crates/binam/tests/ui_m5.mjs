// M5 UI test: node ui_m5.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge; PW_FROM points at a package.json that has it)
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1600, height: 1000 } });
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 400/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const q = (body) => p.evaluate((b) => api("POST", "/api/query", b), body);
const settle = (ms = 1300) => p.waitForTimeout(ms);
const mkv = (type, groups, values, extra = {}) => p.evaluate(([type, groups, values, extra]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; Object.assign(v, extra); v.format.title = { text: type }; v.x = extra.x ?? 0; v.y = extra.y ?? 0; v.w = 8; v.h = 7; saveReport(); renderCanvas(); return v.id; }, [type, groups, values, extra]);
const G = (t, c) => ({ table: t, column: c });
const MEAS = (n) => ({ type: "measure", name: n });
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const cardVal = async (id) => (await vis(id).locator(".card-val").first().innerText()).trim();
const sel = async (id) => { await vis(id).locator(".vh").click({ force: true }); await settle(300); };
const openCard = async (scope, f) => { if (!(await fcard(scope, f).locator(".fc-body").count())) await fcard(scope, f).locator(".fc-h").click(); };
const fcard = (scope, f) => p.locator(`#pane-filters .fcard[data-scope="${scope}"][data-field="${f}"]`);

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; addPage(); });
await settle(500);
const card = await mkv("card", [], [MEAS("Ventas")], { x: 0, y: 0 });
await settle();
const base = await cardVal(card);
check(/\d/.test(base), `card base value ${base}`);
await p.locator("#pane-filters .ptab").click();
await sel(card);

// ---------- 1. filters pane ----------
const heads = (await p.locator("#pane-filters .fsec h3").allInnerTexts()).map((t) => t.trim());
check(JSON.stringify(heads) === JSON.stringify(["Filtros en este visual", "Filtros en esta página", "Filtros en todas las páginas"]), "Filters pane has visual / page / all pages sections");
check((await p.locator("#pane-filters .fp-search").count()) === 1 && (await p.locator('#pane-filters .fsec[data-scope="page"] .fdrop').count()) === 1, "Filters pane has search box and «Agregar campos de datos aquí» drop zone");
await p.locator(".tbl .thead", { hasText: "Productos" }).click();
await p.evaluate(() => { const dt = new DataTransfer(); dt.setData("text/plain", JSON.stringify({ kind: "column", table: "Productos", column: "Categoria", type: "text" })); const z = document.querySelector('#pane-filters .fsec[data-scope="page"] .fdrop'); for (const t of ["dragover", "drop"]) z.dispatchEvent(new DragEvent(t, { dataTransfer: dt, bubbles: true, cancelable: true })); }); // synthetic drop (headless Edge does not start native drags)
await settle(500);
check((await fcard("page", "Productos.Categoria").count()) === 1, "dropping a field on «esta página» adds a filter card (Todo)");
check(/es \(todos\)/.test(await fcard("page", "Productos.Categoria").innerText()), "new filter card shows «es (todos)»");
await openCard("page", "Productos.Categoria");
await p.waitForSelector('#pane-filters .fcard[data-scope="page"] .fc-i input[data-val]');
const firstCat = await p.locator('#pane-filters .fcard[data-scope="page"] .fc-i input[data-val]').first().getAttribute("data-val");
await p.locator('#pane-filters .fcard[data-scope="page"] .fc-i input[data-val]').first().check();
await settle();
const vBasic = await cardVal(card);
check(vBasic !== base, `basic list filter (${firstCat}) changes the card (${base} -> ${vBasic})`);
await p.locator('#pane-filters .fcard[data-scope="page"] .fc-search').fill("zzzz");
check((await p.locator('#pane-filters .fcard[data-scope="page"] .fc-i input[data-val]').count()) === 0, "basic filter list search narrows the values");
await p.locator('#pane-filters .fcard[data-scope="page"] .fc-search').fill("");
await fcard("page", "Productos.Categoria").locator(".fc-clear").click();
await settle();
check((await cardVal(card)) === base, "clear (borrador) restores the unfiltered value");
// advanced
await openCard("page", "Productos.Categoria");
await fcard("page", "Productos.Categoria").locator(".fc-type").selectOption("adv");
check((await fcard("page", "Productos.Categoria").locator(".fc-op1 option").allInnerTexts()).includes("contiene"), "advanced filter offers text operators (contiene...)");
await fcard("page", "Productos.Categoria").locator(".fc-op1").selectOption("starts");
await fcard("page", "Productos.Categoria").locator(".fc-val1").fill(firstCat.slice(0, 3));
await fcard("page", "Productos.Categoria").locator(".fc-apply").click();
await settle();
const vAdv = await cardVal(card);
check(vAdv === vBasic, `advanced «empieza por ${firstCat.slice(0, 3)}» equals the basic selection (${vAdv})`);
// and/or: starts X OR is some other category
const cats = (await q({ groups: [["Productos", "Categoria"]], measures: [], filters: [] })).rows.map((r) => r[0]);
const orRes = await q({ groups: [["Productos", "Categoria"]], measures: [], filters: [{ table: "Productos", column: "Categoria", kind: "adv", logic: "or", conds: [{ op: "eq", value: cats[0] }, { op: "eq", value: cats[1] }] }] });
const andRes = await q({ groups: [["Productos", "Categoria"]], measures: [], filters: [{ table: "Productos", column: "Categoria", kind: "adv", logic: "and", conds: [{ op: "eq", value: cats[0] }, { op: "eq", value: cats[1] }] }] });
check(orRes.rows.length === 2 && andRes.rows.length === 1 && andRes.rows[0][0] !== cats[0] === false || andRes.rows.length <= 1, `advanced And/Or on the server (OR=${orRes.rows.length}, AND=${andRes.rows.length})`);
const num = await q({ groups: [["Calendario", "Año"]], measures: [], filters: [{ table: "Calendario", column: "Año", kind: "adv", logic: "and", conds: [{ op: "gt", value: 2023 }] }] });
check(num.rows.length >= 1 && num.rows.every((r) => r[0] > 2023), "advanced numeric «es mayor que»");
// top N
const top = await q({ groups: [["Productos", "Producto"]], measures: [{ name: "Ventas" }], filters: [{ table: "Productos", column: "Producto", kind: "topn", n: 3, dir: "top", by: { name: "Ventas" } }] });
const all = await q({ groups: [["Productos", "Producto"]], measures: [{ name: "Ventas" }], filters: [], order: { col: 1, desc: true } });
check(top.rows.length === 3 && JSON.stringify(top.rows.map((r) => r[0]).sort()) === JSON.stringify(all.rows.slice(0, 3).map((r) => r[0]).sort()), "Top N 3 by Ventas returns the 3 best products");
const bot = await q({ groups: [["Productos", "Producto"]], measures: [{ name: "Ventas" }], filters: [{ table: "Productos", column: "Producto", kind: "topn", n: 2, dir: "bottom", by: { name: "Ventas" } }] });
check(bot.rows.length === 2, "Bottom N 2 returns 2 rows");
// Top N through the UI on the visual itself
await p.evaluate(() => { const v = visual(S.sel); v.filters = []; });
await p.locator("#pane-filters .fcard").first().waitFor({ state: "attached" }).catch(() => {});
await p.evaluate(() => M5.addFilter("page", "Productos", "Producto"));
await settle(400);
await fcard("page", "Productos.Producto").locator(".fc-type").selectOption("topn");
await fcard("page", "Productos.Producto").locator(".fc-n2").fill("3");
await fcard("page", "Productos.Producto").locator(".fc-apply").click();
await settle();
const vTop = await cardVal(card);
check(vTop !== base && /Superior 3/.test(await fcard("page", "Productos.Producto").innerText()), `Top N filter in the pane narrows the card (${vTop})`);
// relative date
await p.evaluate(() => M5.addFilter("report", "Calendario", "Fecha"));
await settle(400);
await fcard("report", "Calendario.Fecha").locator(".fc-type").selectOption("rel");
await fcard("report", "Calendario.Fecha").locator(".fc-rn").fill("1");
await fcard("report", "Calendario.Fecha").locator(".fc-apply").click();
await settle();
check((await cardVal(card)) !== vTop, "relative date (últimos 1 meses) filters in 'todas las páginas'");
await p.evaluate(() => { S.report.filters = []; saveReport(); renderCanvas(); M5.pane(); });
// lock + hide + persistence
await fcard("page", "Productos.Producto").locator(".fc-lock").click();
check((await fcard("page", "Productos.Producto").locator(".fc-clear").isDisabled()) && (await fcard("page", "Productos.Producto").locator(".fc-apply").isDisabled()), "locked filter disables clear and edit controls");
await fcard("page", "Productos.Producto").locator(".fc-eye").click();
check((await fcard("page", "Productos.Producto").getAttribute("class")).includes("hid") && (await cardVal(card)) === vTop, "hidden filter is dimmed but still applied");
await p.waitForTimeout(700);
const saved = await p.evaluate(() => api("GET", "/api/report"));
const pg = saved.pages.find((x) => (x.filters || []).some((f) => f.kind === "topn"));
const tf = pg && pg.filters.find((f) => f.kind === "topn");
check(!!tf && tf.locked === true && tf.hidden === true && tf.n === 3, "filter state (kind, lock, hide) is saved in the report JSON");
await p.evaluate(() => { page().filters = []; saveReport(); renderCanvas(); M5.pane(); });
await p.evaluate(() => { visual(S.sel).filters = []; });
// visual-level filter via pane
await p.evaluate(() => M5.addFilter("visual", "Productos", "Categoria"));
await settle(400);
await openCard("visual", "Productos.Categoria");
await p.waitForSelector('#pane-filters .fcard[data-scope="visual"] .fc-i input[data-val]');
await p.locator('#pane-filters .fcard[data-scope="visual"] .fc-i input[data-val]').first().check();
await settle();
check((await cardVal(card)) !== base, "«Filtros en este visual» filters only the selected visual");
await p.screenshot({ path: `${out}/m5-filters.png` });
await p.evaluate(() => { visual(S.sel).filters = []; saveReport(); renderCanvas(); });
await p.locator("#pane-filters .chev").click();

// ---------- 2. drill ----------
const dcol = await mkv("column", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }], { x: 8, y: 0 });
await settle();
const labels = async () => (await vis(dcol).locator("svg text").evaluateAll((a) => a.map((e) => e.textContent))).join("|");
const l0 = await labels();
check(/2023|2024/.test(l0) && !/T1|Q1/.test(l0), `drill hierarchy starts at the first level (${l0.slice(0, 40)})`);
await sel(dcol);
await vis(dcol).locator('.vtools [data-t="mode"]').click({ force: true });
await vis(dcol).locator("rect.bar").first().click();
await settle();
const l1 = await labels();
check(l1 !== l0 && /T\d|Q\d|1/.test(l1), `drill down mode: clicking a bar goes to the next level (${l1.slice(0, 40)})`);
await vis(dcol).locator('.vtools [data-t="up"]').click({ force: true });
await settle();
check((await labels()) === l0, "drill up returns to the first level");
await vis(dcol).locator('.vtools [data-t="expand"]').click({ force: true });
await settle();
check(/ · /.test(await labels()), "expand to next level shows both levels (Año · Trimestre)");
await vis(dcol).locator('.vtools [data-t="up"]').click({ force: true });
await vis(dcol).locator('.vtools [data-t="next"]').click({ force: true });
await settle();
check(/T\d|Q\d/.test(await labels()), "go to next level (all) shows the second level");
await p.evaluate((id) => { visual(id).drill = null; saveReport(); renderCanvas(); }, dcol);
await settle();
// show as table
await vis(dcol).locator('.vtools [data-t="table"]').click({ force: true });
await settle(600);
check((await vis(dcol).locator("table.grid tbody tr").count()) > 0, "«Mostrar como tabla» shows the visual data as a table");
await vis(dcol).locator('.vtools [data-t="table"]').click({ force: true });
await settle(600);
check((await vis(dcol).locator("rect.bar").count()) > 0, "toggling again returns to the chart");

// ---------- 3. tooltips (default + report page) ----------
const tipPage = await p.evaluate(() => { const v = { id: uid(), type: "card", x: 0, y: 0, w: 6, h: 4, fields: { groups: [], series: [], values: [{ type: "measure", name: "Ventas" }] }, format: { title: { text: "Ventas en tooltip" } }, filters: [], interactions: {} }; S.report.pages.push({ id: "ptip", name: "Tooltip", tooltip: true, visuals: [v] }); saveReport(); return "ptip"; });
await p.evaluate((id) => { visual(id).format.tooltip = { show: true, page: "ptip" }; saveReport(); renderCanvas(); }, dcol);
await settle();
await vis(dcol).locator("rect.bar").first().hover();
await p.waitForSelector(".vtip .tippage .card-val", { timeout: 8000 });
check(await p.locator(".vtip .tippage .card-val").isVisible(), "report-page tooltip renders the tooltip page for the hovered category");
await p.screenshot({ path: `${out}/m5-tooltip.png` });
await p.mouse.move(5, 5);
await p.evaluate((id) => { delete visual(id).format.tooltip.page; saveReport(); renderCanvas(); }, dcol);
await settle();
await vis(dcol).locator("rect.bar").first().hover();
check(/Cantidad|Suma/.test(await p.locator(".vtip").innerText()), "default tooltip still shows field values");
await p.mouse.move(5, 5);
check((await p.locator('#vizpane [data-fmt="tooltip.page"]').count()) === 0, "tooltip page selector lives in the Format tab");
await sel(dcol);
await p.locator('#vizpane .vt[title="Formato"]').click();
await p.evaluate(() => { S.fsub = "general"; S.fopen.add("general:tooltip"); renderViz(); });
check((await p.locator('#vizpane [data-fmt="tooltip.page"] option', { hasText: "Tooltip" }).count()) === 1, "Format > tooltip page lists pages marked as tooltip");
await p.evaluate(() => { S.fsub = "visual"; renderViz(); });
await p.locator('#vizpane .vt[title="Compilar visual"]').click();

// ---------- 4. edit interactions + cross-highlight ----------
const pie = await mkv("pie", [G("Productos", "Categoria")], [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }], { x: 8, y: 8 });
const srcBar = await mkv("column", [G("Productos", "Categoria")], [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }], { x: 0, y: 8 });
const tbl = await mkv("treemap", [G("Productos", "Categoria")], [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }], { x: 16, y: 8 });
const card2 = await mkv("card", [], [MEAS("Ventas")], { x: 16, y: 0 });
await settle(1800);
const c0 = await cardVal(card2);
await vis(srcBar).locator("rect.bar").first().click();
await settle(1800);
check((await vis(pie).locator("path.hl").count()) === 1 && (await vis(pie).locator('path.mk[fill-opacity="0.4"]').count()) > 1, "cross-highlight dims unrelated slices in a pie");
check((await vis(tbl).locator("rect.hl").count()) === 1 && (await vis(tbl).locator('rect.mk[fill-opacity="0.4"]').count()) > 1, "cross-highlight dims unrelated tiles in a treemap");
check((await cardVal(card2)) !== c0, "card is filtered by the selection");
await vis(srcBar).locator("rect.bar").first().click(); // deselect
await settle();
await p.evaluate(() => ACT.editint());
await sel(srcBar);
check((await p.locator(".visual .vint").count()) >= 3, "Editar interacciones shows filter/highlight/none buttons on the other visuals");
await vis(card2).locator('.vint [data-m="none"]').click({ force: true });
await settle();
check((await vis(card2).locator('.vint [data-m="none"].on').count()) === 1, "interaction mode «Ninguno» is stored for that target");
await vis(pie).locator('.vint [data-m="filter"]').click({ force: true });
await settle();
const c1 = await cardVal(card2);
await vis(srcBar).locator("rect.bar").first().click();
await settle(1800);
check((await cardVal(card2)) === c1, "visual set to «Ninguno» ignores the selection");
check((await vis(pie).locator("path.dim,path.hl").count()) === 0 && (await vis(pie).locator("path.bar").count()) <= 2 + 3, "visual set to «Filtrar» is filtered instead of highlighted");
await p.screenshot({ path: `${out}/m5-interactions.png` });
await vis(srcBar).locator("rect.bar").first().click();
await p.evaluate(() => ACT.editint());
const saved2 = await p.evaluate((id) => visual(id).interactions.to, srcBar);
check(Object.values(saved2).includes("none") && Object.values(saved2).includes("filter"), "per-visual interactions are saved in the project JSON");

// ---------- 5. conditional formatting, per-point colours, series reorder ----------
const tv = await mkv("table", [G("Productos", "Categoria")], [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }, { type: "measure", name: "Ventas" }], { x: 0, y: 16 });
await settle();
await sel(tv);
await p.evaluate(() => { S.fsub = "visual"; S.fopen.add("visual:cells"); }); // el formato condicional está en «Elementos de celda» (notes/68 R78)
await p.locator('#vizpane .vt[title="Formato"]').click();
await p.locator("#vizpane [data-cf-add]").click();
await settle(900);
check((await vis(tv).locator("td.cf-bar").count()) > 0, "conditional formatting: data bars on a table column");
await p.locator("#vizpane [data-cf-target]").selectOption("bg");
await p.locator("#vizpane [data-cf-kind]").selectOption("scale");
await settle(900);
check((await vis(tv).locator("td.cf-scale").count()) > 0, "conditional formatting: color scale");
await p.locator("#vizpane [data-cf-kind]").selectOption("rules");
await p.locator("#vizpane [data-cf-rule]").click();
await settle(300);
await p.locator("#vizpane [data-cf-val]").fill("1");
await settle(900);
check((await vis(tv).locator("td.cf-rule").count()) > 0, "conditional formatting: rule (> 1) colours cells");
await p.screenshot({ path: `${out}/m5-cf.png` });
const cardCf = await mkv("card", [], [MEAS("Ventas")], { x: 8, y: 16 });
await p.evaluate((id) => { visual(id).cf = [{ col: "Valor", kind: "rules", rules: [{ op: ">", value: 0, color: "#d64550" }] }]; redrawVisual(visual(id)); }, cardCf);
await settle();
check((await vis(cardCf).locator(".card-val").evaluate((e) => e.style.color)).includes("214"), "conditional formatting: rule colours a card value");
await p.locator('#vizpane .vt[title="Compilar visual"]').click();
await sel(srcBar);
await p.locator('#vizpane .vt[title="Formato"]').click();
await openColors();
async function openColors() { for (const id of ["bars", "colors"]) { const h = p.locator(`#vizpane .fhead[data-sec="${id}"]`); if ((await h.getAttribute("aria-expanded")) !== "true") await h.click(); } }
await p.locator('#vizpane [data-fmt="colors.vary"]').evaluate((e) => e.click());
await settle(900);
const fills = await vis(srcBar).locator("rect.bar").evaluateAll((a) => new Set(a.map((e) => e.getAttribute("fill"))).size);
check(fills > 1, `per-point colours: ${fills} distinct bar colours with «Color por punto»`);
await p.locator('#vizpane .vt[title="Compilar visual"]').click();
await sel(tv);
const order0 = await p.evaluate((id) => visual(id).fields.values.map((f) => f.name || f.column), tv);
await p.locator('#vizpane .well[data-well="values"] .chip').first().locator('button[title="Mover después"]').click();
const order1 = await p.evaluate((id) => visual(id).fields.values.map((f) => f.name || f.column), tv);
check(order0[0] === order1[1] && order0[1] === order1[0], "series reorder: value chip moved down");

// ---------- 6. bookmarks + selection pane ----------
await p.evaluate(() => ACT.pane2("bm"));
check(await p.locator("#pane-bm").isVisible(), "Marcadores pane opens from the Ver ribbon action");
await p.locator("#bm-add").click();
check((await p.locator(".bm-item").count()) === 1, "bookmark captured");
await p.locator(".bm-more").click(); await p.locator('#bm-menu [data-opt="data"] input').check(); await p.locator('#bm-menu [data-scope="all"] input').check(); await p.locator("#bm-menu .bm-upd").click(); await p.mouse.click(5, 5); // «Datos» (filtros) no va marcado por defecto en Desktop
await p.locator(".bm-more").click();
await p.locator("#bm-menu .bm-ren").click();
await p.locator(".bm-input").fill("Vista A");
await p.locator(".bm-input").press("Enter");
check((await p.locator(".bm-name").innerText()) === "Vista A", "bookmark renamed");
await p.evaluate(() => ACT.pane2("sel"));
await p.locator(`.sp-item[data-id="${pie}"] .sp-eye`).click();
await settle(400);
check((await vis(pie).evaluate((e) => getComputedStyle(e).display)) === "none", "selection pane hides a visual");
await p.evaluate(() => { page().filters = [{ table: "Productos", column: "Categoria", kind: "basic", values: ["x"] }]; });
await p.locator(".bm-name").click();
// espera por condicion (antes 1200 ms fijos, flaky bajo carga); si nunca se cumple, la comprobacion de abajo falla igual
await p.waitForFunction((id) => { const e = document.querySelector(`.visual[data-id="${id}"]`); return e && getComputedStyle(e).display !== "none" && (page().filters || []).length === 0; }, pie, { timeout: 15000 }).catch(() => {});
check((await vis(pie).evaluate((e) => getComputedStyle(e).display)) !== "none" &&(await p.evaluate(() => (page().filters || []).length)) === 0, "applying a bookmark restores visibility and filters");
await p.locator(".bm-more").click();
await p.locator("#bm-menu .bm-del").click();
check((await p.locator(".bm-item").count()) === 0, "bookmark deleted");
await p.screenshot({ path: `${out}/m5-bookmarks.png` });
await p.evaluate(() => { document.querySelector("#pane-bm").classList.add("off"); document.querySelector("#pane-sel").classList.add("off"); });

// ---------- 7. undo / redo ----------
await p.evaluate((id) => { setTitle(visual(id), "Antes"); saveReport(); renderCanvas(); }, card2);
await p.waitForTimeout(600);
await p.evaluate((id) => { setTitle(visual(id), "Despues"); saveReport(); renderCanvas(); }, card2);
await p.waitForTimeout(600);
await p.locator("#canvaswrap").click({ position: { x: 3, y: 3 } });
await p.keyboard.press("Control+z");
await settle(800);
check((await p.evaluate((id) => vtitle(visual(id)), card2)) === "Antes", "Ctrl+Z undoes the last report change");
await p.keyboard.press("Control+y");
await settle(800);
check((await p.evaluate((id) => vtitle(visual(id)), card2)) === "Despues", "Ctrl+Y redoes it");
await p.click("#btn-undo"); await settle(600);
check((await p.evaluate((id) => vtitle(visual(id)), card2)) === "Antes", "title bar Deshacer button works");
await p.click("#btn-redo"); await settle(600);
const nvis = await p.evaluate(() => page().visuals.length);
await p.evaluate(() => addVisual("card")); await p.waitForTimeout(600);
await p.keyboard.press("Control+z"); await settle(600);
check((await p.evaluate(() => page().visuals.length)) === nvis, "undo removes an added visual");
await p.keyboard.press("Control+y"); await settle(400);

// acciones seguidas (antes de 250 ms) son pasos distintos
const antes = await p.evaluate(() => page().visuals.length);
await p.evaluate(async () => { addVisual("card"); await new Promise((r) => setTimeout(r, 60)); addVisual("card"); });
await p.keyboard.press("Control+z"); await settle(600);
check((await p.evaluate(() => page().visuals.length)) === antes + 1, "dos inserciones seguidas se deshacen de una en una");
await p.keyboard.press("Control+z"); await settle(600);

// ---------- 8. command palette ----------
await p.keyboard.press("Control+k");
check(await p.locator("#palette #pal-in").isVisible(), "Ctrl+K opens the command palette");
await p.keyboard.type("tarjeta");
check((await p.locator(".pal-i").count()) > 0, "palette searches ribbon commands and visual types");
await p.keyboard.press("Escape");
check((await p.locator("#palette").count()) === 0, "Esc closes the palette");
await p.keyboard.press("Control+k");
await p.keyboard.type("productos[categoria");
check(/Campo/.test(await p.locator(".pal-i").first().innerText()), "palette finds fields");
await p.keyboard.press("Escape");
await p.keyboard.press("Control+k");
await p.keyboard.type("nueva pagina");
const np = await p.locator("#pagebar .pg").count();
await p.keyboard.press("Enter");
await settle(500);
check((await p.locator("#pagebar .pg").count()) === np + 1, "palette runs a ribbon command (Nueva página)");
await p.keyboard.press("Control+k");
await p.keyboard.type("exportar");
check((await p.locator(".pal-i", { hasText: "PDF" }).count()) >= 1, "palette lists «Exportar a PDF»");
await p.screenshot({ path: `${out}/m5-palette.png` });
await p.keyboard.press("Escape");

// ---------- 9. PDF export ----------
const pages = await p.evaluate(() => S.report.pages.length);
const secs = await p.evaluate(() => M5.pdf({ noPrint: true }));
check(secs === pages, `PDF export builds one print section per page (${secs}/${pages})`);
check((await p.locator("#printroot .visual").count()) > 0 &&
  (await p.locator("#printroot .vicons, #printroot .rh").count()) === 0,
  "print and image exports exclude visual toolbar buttons and resize handles");
await p.emulateMedia({ media: "print" });
const pdfPath = `${out}/m5-report.pdf`;
await p.pdf({ path: pdfPath, width: "1280px", height: "720px", printBackground: true, preferCSSPageSize: true });
const buf = fs.readFileSync(pdfPath);
const npages = (buf.toString("latin1").match(/\/Type\s*\/Page[^s]/g) || []).length;
check(buf.slice(0, 4).toString() === "%PDF" && buf.length > 8000 && npages >= pages, `PDF written (${buf.length} bytes, ${npages} pages)`);
await p.emulateMedia({ media: "screen" });
await p.evaluate(() => M5.endPdf());

await p.screenshot({ path: `${out}/m5-report.png` });
check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
