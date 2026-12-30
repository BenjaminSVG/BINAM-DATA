// UI smoke test: node ui_smoke.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge)
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1500, height: 900 } });
const errors = [];
// 400s are deliberate engine errors shown in the UI (inactive relationship, failing DAX query); anything else is a bug
p.on("console", (m) => m.type() === "error" && !/status of 400/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const scale = async () => p.evaluate(() => { const m = getComputedStyle(document.querySelector("#canvas")).transform.match(/matrix\(([^,]+)/); return m ? +m[1] : 1; });
const tabs = async (sel) => (await p.locator(sel + " .mt").allInnerTexts()).map((t) => t.trim());
const openSec = async (id) => { const h = p.locator(`#vizpane .fhead[data-sec="${id}"]`); if ((await h.getAttribute("aria-expanded")) !== "true") await h.click(); };
// switch ON, tolerant of the pane re-rendering when an async redraw finishes
const swOn = async (id) => { for (let i = 0; i < 4; i++) { await p.waitForTimeout(700); const inp = p.locator(`#vizpane .fhead[data-sec="${id}"] input`); if (await inp.isChecked()) return; await inp.evaluate((e) => e.click()); await p.waitForTimeout(500); } };
const goView = async (v) => { await p.locator(`#leftnav [data-view="${v}"]`).click(); await p.waitForTimeout(300); };

await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
await p.goto(url);
await p.waitForSelector("#menutabs .mt");

// shell: menu tabs and ribbon groups like Desktop's report view
check(JSON.stringify(await tabs("#menutabs")) === JSON.stringify(["Archivo", "Inicio", "Insertar", "Modelado", "Diseño", "Ver", "Optimizar", "Ayuda"]), "report menu tabs: Archivo..Ayuda");
const groups = (await p.locator("#ribbon .rg-name").allInnerTexts()).map((t) => t.trim());
check(["Portapapeles", "Datos", "Consultas", "Insertar", "Cálculos", "Compartir"].every((g) => groups.includes(g)), "Inicio ribbon has Portapapeles/Datos/Consultas/Insertar/Cálculos/Compartir groups");
check((await p.locator("#ribbon .rbtn.dis").count()) === 0 && (await p.locator("#ribbon .rbtn[data-act^=\"na:\"]").count()) >= 1, "unsupported ribbon buttons explain themselves (no silent no-ops)");
await p.locator('#menutabs [data-tab="Modelado"]').click();
check((await p.locator('#ribbon .rtab[data-tab="Modelado"]').innerText()).includes("Administrar"), "ribbon tabs switch (Modelado shows Administrar relaciones)");
await p.locator('#menutabs [data-tab="Ver"]').click();
check((await p.locator("#ribbon .rg-name", { hasText: "Mostrar paneles" }).count()) === 1, "Ver tab shows Mostrar paneles");
for (const [t, g] of [["Insertar", "Elementos visuales"], ["Modelado", "Preguntas y respuestas"], ["Diseño", "Personalizar la página"], ["Optimizar", "Revisión"], ["Ayuda", "Comunidad"]]) {
  await p.locator(`#menutabs [data-tab="${t}"]`).click();
  check((await p.locator("#ribbon .rg-name", { hasText: g }).count()) === 1, `${t} tab has Desktop group «${g}»`);
}
await p.locator('#menutabs [data-tab="Inicio"]').click();
check((await p.locator("#vizpane .vi").count()) >= 45, "visualization gallery lists Desktop's full set");
await p.locator('#menutabs [data-tab="Archivo"]').click();
await p.click('[data-act="sample"]'); // always start from the sample project (the server keeps the last report)
await p.locator('#menutabs [data-tab="Inicio"]').click();
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.waitForTimeout(1500);
check((await p.locator(".visual").count()) === 8, "page 1 renders 8 visuals");
const npages = await p.locator("#pagebar .pg").count();
check((await p.locator("#st-left").innerText()).trim() === `Página 1 de ${npages}`, `status bar shows «Página 1 de ${npages}»`);
const card = async () => (await p.locator(".visual", { hasText: "Ventas" }).locator(".card-val").first().innerText()).trim();
const before = await card();
check(/\d/.test(before), `card shows a number (${before})`);
await p.screenshot({ path: `${out}/binam-report.png` });

// cross-filter: click the first bar of "Ventas por categoría"
await p.locator(".visual", { hasText: "Ventas por categoría" }).locator("rect.bar").first().click();
await p.waitForTimeout(1200);
const after = await card();
check(after !== before, `clicking a bar cross-filters the card (${before} -> ${after})`);
await p.screenshot({ path: `${out}/binam-crossfilter.png` });

// slicer: tick a year
await p.locator(".visual", { hasText: "Año" }).locator("input[type=checkbox]").first().check();
await p.waitForTimeout(1200);
check((await card()) !== after, "slicer changes the card");

// add a visual from the ribbon, turn it into a card with the visualization grid, then add a field with the + button
await p.click('#ribbon [data-act="newvisual"]');
await p.waitForTimeout(300);
check((await p.locator(".visual").count()) === 9, "ribbon «Nuevo objeto visual» adds a visual");
await p.locator('#vizpane .vgrid [data-type="card"]').click();
await p.locator(".field", { hasText: "Unidades" }).first().locator(".add").click({ force: true });
await p.waitForTimeout(1000);
check((await p.locator(".visual.sel .card-val").count()) === 1, "visualization grid sets the type and adding a measure renders the card");

// every visual type renders: new visual, pick type in the grid, add fields from the Datos pane
await p.locator(".tbl .thead", { hasText: "Productos" }).click();
for (const [type, sel] of [["column", "svg rect.bar"], ["stackbar", "svg rect.bar"], ["pie", "svg path.bar"], ["treemap", "svg rect.bar"], ["stackcol", "svg rect.bar"], ["line", "svg polyline"], ["area", "svg polygon"], ["donut", "svg path.bar"], ["matrix", "table.matrix"], ["scatter", "svg circle"]]) {
  await p.click('#ribbon [data-act="newvisual"]');
  await p.locator(`#vizpane .vgrid [data-type="${type}"]`).click();
  await p.locator(".field", { hasText: "Categoria" }).first().locator(".add").click({ force: true });
  await p.locator(".field", { hasText: type === "scatter" ? "Unidades" : "Ventas" }).first().locator(".add").click({ force: true });
  if (type === "scatter") await p.locator(".field", { hasText: "Pedidos" }).first().locator(".add").click({ force: true });
  await p.waitForTimeout(300);
  // wait for the element instead of a fixed delay: on a busy machine the query answers later; a visual that never renders still fails the check
  await p.locator(`.visual.sel ${sel}`).first().waitFor({ state: "attached", timeout: 15000 }).catch(() => {});
  check((await p.locator(`.visual.sel ${sel}`).count()) > 0, `${type} visual renders (${sel})`);
}
check((await p.locator("#vizpane .vi").count()) >= 11 && (await p.locator("#vizpane .wide", { hasText: "Eliminar visual" }).count()) === 1, "Visualizaciones pane: icon grid and well buckets for the selected visual");
await p.locator('#vizpane .vt[title="Formato"]').click();
check((await p.locator("#vizpane .fmt").count()) === 1, "Formato tab shows the format controls");
await p.locator('#vizpane .vt[title="Compilar visual"]').click();

// Galería: every visual type renders real data
await p.locator("#pagebar .pg", { hasText: "Galería" }).click();
await p.waitForTimeout(4000);
const gal = [["slicer", ".slicer"], ["card", ".card-val"], ["kpi", ".kpi-val"], ["gauge", "svg .gv"], ["multicard", ".mrc-card"], ["bar", "svg rect.bar"], ["stackbar", "svg rect.bar"], ["pctbar", "svg rect.bar"], ["column", "svg rect.bar"], ["stackbar", "svg rect.bar"], ["pie", "svg path.bar"], ["treemap", "svg rect.bar"], ["stackcol", "svg rect.bar"], ["pctcol", "svg rect.bar"], ["line", "svg polyline.ln"], ["area", "svg polygon"], ["stackarea", "svg polygon"], ["combo", "svg rect.bar"], ["combostack", "svg polyline.ln"], ["ribbon", "svg path.ribbon-band"], ["waterfall", "svg rect.bar"], ["funnel", "svg rect.bar"], ["scatter", "svg circle.pt"], ["pie", "svg path.bar"], ["donut", "svg path.bar"], ["treemap", "svg rect.bar"], ["matrix", "table.matrix"], ["table", "table.grid"], ["map", "circle.mk"]];
const ids = await p.evaluate(() => S.report.pages[2].visuals.map((v) => [v.id, v.type]));
for (const [t, sel] of gal) {
  const id = ids.find((x) => x[1] === t)[0];
  check((await p.locator(`.visual[data-id="${id}"] ${sel}`).count()) > 0, `Galería: ${t} renders (${sel})`);
}
check((await p.locator(".visual .err").count()) === 0, "Galería: no visual shows an error");
check((await p.locator(".visual .slicer.dd").count()) === 1 && (await p.locator(".visual .slicer.tiles").count()) === 1 && (await p.locator(".visual .slicer.between").count()) === 2, "slicer styles: list, dropdown, tiles, between x2");
// tooltip on hover
const col = p.locator(`.visual[data-id="${ids.find((x) => x[1] === "column")[0]}"]`);
await col.locator("rect.bar").first().hover();
check(await p.locator(".vtip").isVisible() && /Ventas/.test(await p.locator(".vtip").innerText()), "hover shows a tooltip with field values");
// format pane edits change the rendering
await col.locator(".vh").click();
await p.locator('#vizpane .vt[title="Formato"]').click();
await p.locator('#vizpane .fsubs [data-sub="general"]').click();
await openSec("title");
const titleIn = p.locator('#vizpane [data-fmt="title.text"]');
await titleIn.fill("Título nuevo");
check((await col.locator(".vh").innerText()).trim() === "Título nuevo", "Format > General > Título changes the visual title");
await p.locator('#vizpane .fsubs [data-sub="visual"]').click();
const labBefore = await col.locator("svg text").count();
await openSec("labels");
await swOn("labels");
await p.waitForTimeout(800);
check((await col.locator("svg text").count()) > labBefore, "Format > Etiquetas de datos adds data labels");
await openSec("bars"); // «Columnas» contiene «Colores de datos» (orden medido en Desktop 2.159)
await openSec("colors");
await p.locator('#vizpane [data-fmt="colors.palette"]').selectOption("calida");
await p.waitForTimeout(800);
check((await col.locator("rect.bar").first().getAttribute("fill")) === "#dc2626", "Format > Colores de datos changes the palette");
await p.locator('#vizpane .vt[title="Analítica"]').click();
await p.waitForTimeout(1500);
await swOn("a_max");
await p.waitForTimeout(800);
check((await col.locator('line.refline[data-ref="a_max"]').count()) > 0, "Analítica > Máximo draws a reference line");
await openSec("a_const");
await swOn("a_const");
await p.locator('#vizpane [data-fmt="a_const.value"]').fill("30000");
await p.keyboard.press("Tab");
// El gráfico se vuelve a dibujar después de que termine la consulta asíncrona.
const constantLine = col.locator('svg.vz line.refline[data-ref="a_const"]').first();
check(await constantLine.waitFor({ state: "attached", timeout: 5000 }).then(() => true, (e) => {
  if (e.name !== "TimeoutError") throw e;
  return false;
}), "Analítica > Línea constante draws a reference line");
await p.locator('#vizpane .vt[title="Compilar visual"]').click();
await p.evaluate(() => { document.querySelector("#canvaswrap").scrollTop = 0; });
await p.click("#zoom-in"); await p.click("#zoom-in");
await p.screenshot({ path: `${out}/binam-gallery.png` });
await p.locator("#pagebar .pg").first().click();
await p.waitForTimeout(1500);

// panes collapse and expand
for (const [id, name] of [["pane-viz", "Visualizaciones"], ["pane-data", "Datos"]]) {
  await p.locator(`#${id} .chev`).click();
  check(await p.locator(`#${id}.collapsed`).count() === 1 && (await p.locator(`#${id}`).evaluate((e) => e.getBoundingClientRect().width)) < 40, `${name} pane collapses with the chevron`);
  await p.locator(`#${id} .ptab`).click();
  check((await p.locator(`#${id}.collapsed`).count()) === 0, `${name} pane expands from its vertical tab`);
}
check((await p.locator("#pane-filters.collapsed").count()) === 1, "Filtros starts collapsed as a vertical tab");
await p.locator("#pane-filters .ptab").click();
check((await p.locator("#pane-filters .pbody").isVisible()), "Filtros pane expands");
await p.locator("#pane-filters .chev").click();

// zoom: status bar controls change the canvas scale
await p.click("#zoomfit");
const fit = await scale();
await p.click("#zoom-in");
const zin = await scale();
check(zin > fit, `zoom + enlarges the page (${fit} -> ${zin})`);
check((await p.locator("#zoomval").innerText()).trim() === Math.round(zin * 100) + " %", "zoom label matches the scale");
await p.click("#zoom-out"); await p.click("#zoom-out");
check((await scale()) < zin, "zoom - shrinks the page");
await p.locator("#zoom").fill("100");
check(Math.abs((await scale()) - 1) < 0.001, "zoom slider sets 100 %");
await p.click("#zoomfit");
check(Math.abs((await scale()) - fit) < 0.001, "fit-to-page restores the fitted scale");
const pageBox = await p.locator("#canvas").boundingBox();
check(Math.abs(pageBox.width / pageBox.height - 16 / 9) < 0.1 || pageBox.height > pageBox.width * 9 / 16, "page sheet is 16:9 (or taller when visuals extend it)");
await p.screenshot({ path: `${out}/binam-visuals.png` });

// page tabs: add a page, status bar follows, go back
await p.click("#pagebar .pg-add");
await p.waitForTimeout(400);
check((await p.locator("#pagebar .pg").count()) === npages + 1, "page tab + adds a page");
check((await p.locator("#st-left").innerText()).trim() === `Página ${npages + 1} de ${npages + 1}`, "status bar follows the new page");
check((await p.locator("#pagebar .pg.on").innerText()).includes(await p.evaluate(() => page().name)) && /^Página \d+$/.test(await p.evaluate(() => page().name)), "new page tab is highlighted");
await p.locator("#pagebar .pg").first().click();
await p.waitForTimeout(400);
check((await p.locator(".visual").count()) >= 8, "switching back to page 1 restores its visuals");

// model view: Desktop-like canvas (cards, lines with cardinality / arrows, drag, zoom, dialog, properties, layouts, hidden, date table)
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
const mj = (path) => p.evaluate(async (u) => (await fetch(u)).json(), path);
await goView("model");
check(JSON.stringify(await tabs("#menutabs")) === JSON.stringify(["Archivo", "Inicio", "Ayuda"]), "model view menu: Archivo, Inicio, Ayuda");
check((await p.locator(".mcard").count()) >= 4, "model canvas draws one card per table");
check((await p.locator(".mlines .rel").count()) === 3 && (await p.locator(".mlines .card-n").allTextContents()).filter((t) => t === "1").length === 3 && (await p.locator(".mlines .card-n").allTextContents()).filter((t) => t === "*").length === 3, "3 relationship lines with 1 / * cardinality marks");
check((await p.locator(".mlines .rarrow").count()) === 3, "single-direction cross-filter arrows (one per relationship)");
check((await p.locator("#mdl-tabs .pg.on").innerText()).trim() === "Todas las tablas", "modelo con pestaña «Todas las tablas»");
const cardX = () => p.locator('.mcard[data-t="Clientes"]').evaluate((e) => e.getBoundingClientRect().x);
const x0 = await cardX();
const hb = await p.locator('.mcard[data-t="Clientes"] .mc-h').boundingBox();
await p.mouse.move(hb.x + 60, hb.y + 10); await p.mouse.down(); await p.mouse.move(hb.x + 140, hb.y + 40, { steps: 6 }); await p.mouse.up();
check((await cardX()) - x0 > 50, "cards drag by their header");
await p.waitForTimeout(300);
check(Object.keys((await mj("/api/model")).meta.pos || {}).includes("Clientes"), "card position is saved in the project meta");
const z0 = await p.locator("#zoomval").innerText();
await p.locator("#mdl-diagram").hover(); await p.keyboard.down("Control"); await p.mouse.wheel(0, -300); await p.keyboard.up("Control");
await p.waitForTimeout(200);
check((await p.locator("#zoomval").innerText()) !== z0, "ctrl + wheel zooms the model canvas");
const w0 = await cardX();
const bg = await p.locator("#mdl-diagram").boundingBox();
await p.mouse.move(bg.x + 20, bg.y + bg.height - 20); await p.mouse.down(); await p.mouse.move(bg.x + 120, bg.y + bg.height - 60, { steps: 5 }); await p.mouse.up();
check(Math.abs((await cardX()) - w0) > 40, "dragging the background pans the canvas");
await p.click("#zoomfit");
await p.locator('.mcard[data-t="Productos"] .mc-h').click();
check(/Tabla/.test(await p.locator("#propbody").innerText()) && (await p.locator("#propbody #pr-hid").count()) === 1, "Propiedades pane shows the selected table");
await p.locator('.mc-r[data-t="Productos"][data-c="Precio"]').click();
check(/Formato/.test(await p.locator("#propbody").innerText()), "selecting a column shows Formato in Propiedades");
await p.locator("#pr-hid").evaluate((e) => e.click());
await p.waitForTimeout(300);
check((await p.locator('.mc-r[data-t="Productos"][data-c="Precio"].hid').count()) === 1 && (await mj("/api/model")).meta.cols["Productos[Precio]"].hidden === true, "hiding a column marks it and saves it");
await goView("report");
check((await p.locator('#fieldtree .fname', { hasText: /^Precio$/ }).count()) === 0, "hidden column disappears from the report-view field list");
await goView("model");
await p.locator('.mc-r[data-t="Productos"][data-c="Precio"]').click();
await p.locator("#pr-hid").evaluate((e) => e.click());
await p.waitForTimeout(300);
// relationship: select, edit dialog, bidirectional filter
// The bounding-box center may be outside a routed SVG path. Hit the actual line.
async function hitRelation(clickCount) {
  const point = await p.locator(".mlines .rhit").first().evaluate(el => {
    for (const f of [0.5,0.25,0.75,0.1,0.9]) {
      const {x,y} = el.getPointAtLength(el.getTotalLength()*f).matrixTransform(el.getScreenCTM());
      if (document.elementFromPoint(x,y) === el) return {x,y};
    }
    throw new Error("No clickable relationship segment");
  });
  await p.mouse.click(point.x, point.y, {clickCount});
}
await hitRelation(1);
check(/Relación/.test(await p.locator("#propbody").innerText()) && (await p.locator(".mlines .rel.sel").count()) === 1 && (await p.locator(".mc-r.hot").count()) === 2, "clicking a line selects the relationship and highlights its columns");
await hitRelation(2);
await p.waitForSelector(".mdl-modal #rel-ok");
check(/Editar relación/.test(await p.locator(".mdl-modal .md-h").innerText()) && (await p.locator(".mdl-modal #rel-card option").count()) === 4 && (await p.locator(".mdl-modal #rel-dir option").count()) === 2 && (await p.locator(".mdl-modal .rd-g").count()) === 2, "double-click opens «Editar relación» (tables, columns, cardinality, cross-filter, active)");
await p.selectOption("#rel-dir", "both");
await p.click("#rel-ok");
await p.waitForSelector(".mdl-modal", { state: "detached" });
check((await mj("/api/model")).relationships.some((r) => r.both) && (await p.locator(".mlines .rarrow").count()) === 4, "cross-filter «Ambas» is applied and draws a second arrow");
await hitRelation(2);
await p.waitForSelector("#rel-ok"); await p.selectOption("#rel-dir", "single"); await p.uncheck("#rel-act"); await p.click("#rel-ok");
await p.waitForSelector(".mdl-modal", { state: "detached" });
check((await p.locator(".mlines .rel.off").count()) === 1, "inactive relationship is drawn dashed");
await hitRelation(2);
await p.waitForSelector("#rel-ok"); await p.check("#rel-act"); await p.click("#rel-ok");
await p.waitForSelector(".mdl-modal", { state: "detached" });
// drag column to column creates a relationship
const a = await p.locator('.mc-r[data-t="Clientes"][data-c="Cliente"]').boundingBox(), c2 = await p.locator('.mc-r[data-t="Productos"][data-c="Producto"]').boundingBox();
await p.mouse.move(a.x + 40, a.y + 8); await p.mouse.down(); await p.mouse.move(c2.x + 40, c2.y + 8, { steps: 10 }); await p.mouse.up();
await p.waitForSelector(".mdl-modal #rel-ok");
check(/Crear relación/.test(await p.locator(".mdl-modal .md-h").innerText()) && (await p.locator(".mdl-modal .rd-g th.on").allInnerTexts()).join("|") === "Cliente|Producto", "dragging a column onto another opens «Crear relación» preselected");
await p.click("#rel-ok");
await p.waitForSelector(".mdl-modal", { state: "detached" });
check((await p.locator(".mlines .rel").count()) === 4, "new relationship is drawn");
await p.screenshot({ path: `${out}/binam-model.png` });
await p.click('#ribbon [data-act="relations"]');
await p.waitForSelector(".mdl-modal .rd-tab");
check((await p.locator(".mdl-modal .rd-tab tbody tr").count()) === 4, "«Administrar relaciones» lists the 4 relationships");
await p.screenshot({ path: `${out}/binam-model-manage.png` });
await p.locator(".mdl-modal .rd-tab tbody tr").last().click();
await p.click("#rel-del");
await p.waitForTimeout(500);
check((await p.locator(".mlines .rel").count()) === 3, "a relationship can be deleted from the manager");
// layouts
await p.click("#mdl-add-layout");
check((await p.locator("#mdl-tabs .pg-wrap .pg").count()) === 2 && (await p.locator(".mcard").count()) >= 4, "«+» creates a layout tab");
await p.locator("#mdl-tabs .pg", { hasText: "Diseño 1" }).click({ button: "right" });
await p.getByRole("menuitem", { name: "Eliminar" }).click();
check((await p.locator("#mdl-tabs .pg-wrap .pg").count()) === 1, "layout tab can be deleted");
// mark as date table
await p.locator('.mcard[data-t="Calendario"] .mc-m').click();
await p.getByRole("menuitem", { name: "Marcar como tabla de fechas" }).click();
await p.click("#date-ok");
await p.waitForSelector(".mdl-modal", { state: "detached" });
check((await mj("/api/model")).meta.tables.Calendario.date === "Fecha", "Calendario marked as date table");
// hidden table: gone in report view
await p.locator('.mcard[data-t="Calendario"] .mc-m').click();
await p.getByRole("menuitem", { name: "Ocultar en la vista de informes" }).click();
await goView("report");
check((await p.locator("#fieldtree .thead", { hasText: "Calendario" }).count()) === 0, "hidden table disappears from the report-view field list");
await goView("model");
await p.locator('.mcard[data-t="Calendario"] .mc-m').click();
await p.getByRole("menuitem", { name: "Mostrar en la vista de informes" }).click();
// project JSON keeps the meta
const proj = await mj("/api/project");
check(proj.meta && proj.meta.pos && proj.meta.rels && proj.meta.tables.Calendario.date === "Fecha", "project JSON includes meta (positions, cardinality, date table)");

// formula bar: new measure / column, error squiggle, edit a measure from the Datos pane
await p.click('#ribbon [data-act="newmeasure"]');
await p.waitForSelector("#formulabar .dx");
await p.fill("#fb-name", "Prueba M");
await p.locator("#fb-expr").fill("SUM(Ventas[Cantidad]");
await p.waitForSelector("#formulabar .dx-err");
check((await p.locator("#fb-msg").innerText()).length > 3, "formula bar underlines a syntax error and explains it");
await p.locator("#fb-expr").fill("SUM(Ventas[Cantidad]) * 2");
await p.waitForTimeout(700);
check((await p.locator("#formulabar .dx-err").count()) === 0, "squiggle clears once the formula is valid");
await p.click("#fb-ok");
await p.waitForSelector("#formulabar", { state: "hidden" });
check((await mj("/api/model")).measures.some((m) => m.name === "Prueba M"), "formula bar creates the measure");
await p.locator("#fieldtree .field.measure .fname", { hasText: /^Prueba M$/ }).click();
await p.waitForSelector("#formulabar .dx");
check((await p.inputValue("#fb-expr")).includes("SUM(Ventas[Cantidad])"), "clicking a measure in Datos edits it in the formula bar");
await p.click("#fb-cancel");
await p.click('#ribbon [data-act="newcol"]');
await p.waitForSelector("#formulabar .dx");
await p.fill("#fb-name", "Doble"); await p.selectOption("#fb-home", "Ventas"); await p.locator("#fb-expr").fill("Ventas[Cantidad] * 2");
await p.click("#fb-ok");
await p.waitForSelector("#formulabar", { state: "hidden" });
check((await mj("/api/table?name=Ventas&limit=1")).columns.includes("Doble"), "New column adds a calculated column");
await p.screenshot({ path: `${out}/binam-model-after.png` });
await p.evaluate(() => fetch("/api/import/sample", { method: "POST" }));
await p.evaluate(async () => { S.model = await api("GET", "/api/model"); renderAll(); });


// table view: contextual tab, data grid, table list in the Datos pane
await goView("data");
check((await tabs("#menutabs")).includes("Herramientas de tablas") && (await p.locator("#menutabs .mt.on").innerText()).trim() === "Herramientas de tablas", "table view shows the contextual tab «Herramientas de tablas»");
await p.waitForSelector("#datapreview table.grid");
check((await p.locator("#datapreview table.grid tbody tr").count()) > 10, "table view previews rows");
const t0 = await p.inputValue("#tbl-name");
await p.locator("#fieldtree .thead").nth(2).click();
await p.waitForTimeout(1500);
check((await p.inputValue("#tbl-name")) !== t0 && /^Tabla: /.test(await p.locator("#st-left").innerText()), `picking a table in Datos switches the grid (${t0} -> ${await p.inputValue("#tbl-name")})`);
await p.screenshot({ path: `${out}/binam-data.png` });

// Power Query editor (detalle completo en ui_pq.mjs)
await goView("pq");
await p.waitForSelector("#view-pq .pq-empty, #view-pq table.pq-grid");
check(JSON.stringify(await tabs("#view-pq .pq-tabs")) === JSON.stringify(["Archivo", "Inicio", "Transformar", "Agregar columna", "Vista", "Herramientas", "Ayuda"]), "Binam Queries editor tabs like Desktop");
check(/Consultas \[\d+\]/.test(await p.locator("#view-pq #pq-qhead").innerText()), "Consultas [N] pane header");
await p.locator('#view-pq #pq-rib .rbtn[data-l*="Especificar"]').click();
await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(0).fill("x");
await p.locator(".pq-dlg [data-ok]").click();
await p.waitForSelector("#view-pq table.pq-grid tbody tr");
check((await p.locator("#view-pq .pq-step").count()) >= 1, "Binam Queries lists applied steps");
await p.locator("#view-pq .pq-tabs .mt", { hasText: "Transformar" }).click();
check((await p.locator('#view-pq #pq-rib .rbtn[data-l*="Transponer"]').count()) === 1, "Binam Queries Transformar ribbon is wired");
await p.locator("#view-pq .pq-tabs .mt", { hasText: "Inicio" }).click();
await p.locator('#view-pq #pq-rib .rbtn[data-l*="Cerrar y"]').first().click();
await p.waitForFunction(() => document.body.className.includes("v-report"));
await goView("pq");
check((await p.locator("#st-left").innerText()).trim() === "PREPARADA", "status bar shows PREPARADA");
await p.screenshot({ path: `${out}/binam-pq.png` });

// DAX query view
await goView("dax");
check((await p.locator("#fieldtree").isVisible()) && (await p.locator("#dtabs").isVisible()), "DAX view keeps the Datos pane with Tablas/Modelo tabs");
check((await p.inputValue("#dax-editor")) === "", "a new DAX query starts empty (R75)");
await p.locator("#dax-editor").fill('EVALUATE\nSUMMARIZECOLUMNS(\n    Productos[Categoria],\n    "Ventas", [Ventas]\n)\nORDER BY [Ventas] DESC');
await p.getByRole("button", { name: /Ejecutar/ }).click();
await p.waitForSelector("#view-dax table.grid tbody tr");
check((await p.locator("#view-dax table.grid tbody tr").count()) >= 2, "DAX query tab returns rows");
check((await p.locator("#view-dax tbody .rn").first().innerText()) === "1" && (await p.locator("#dax-pick option").allInnerTexts()).join() === "Resultado 1 de 1" && (await p.locator("#dax-copy").isVisible()), "DAX results show row numbers, the result picker and Copia (R83)");
const dates = await p.evaluate(async () => { const r = await api("POST", "/api/dax", { query: 'EVALUATE ROW("d", DATE(2025, 6, 13), "t", "2025-06-13", "n", 1)' }); return r.results[0].dates; });
check(dates.join() === "0", "only real date columns are marked as dates");
check((await p.locator("#st-left").innerText()).trim() === "1 consulta de 1", "DAX status «1 consulta de 1»");
await p.screenshot({ path: `${out}/binam-dax.png` });
// editor: highlighting, autocomplete, signature help, formatter, squiggles, several query tabs
check((await p.locator("#view-dax .dx-kw").count()) > 0 && (await p.locator("#view-dax .dx-fn").count()) > 0 && (await p.locator("#view-dax .dx-str").count()) > 0 && (await p.locator("#view-dax .dx-col").count()) > 0, "DAX editor highlights keywords, functions, strings and columns");
check((await p.locator("#view-dax .dx-gut").innerText()).startsWith("1\n2"), "DAX editor shows line numbers");
await p.locator("#dax-editor").fill("");
await p.locator("#dax-editor").pressSequentially("EVALUATE SUMMARIZEC");
await p.waitForSelector("#view-dax .dx-ac:not([hidden]) .dx-it");
check((await p.locator("#view-dax .dx-ac .dx-it").first().innerText()).includes("SUMMARIZECOLUMNS"), "autocomplete suggests functions as you type");
await p.keyboard.press("Tab");
check((await p.inputValue("#dax-editor")).endsWith("SUMMARIZECOLUMNS("), "Tab accepts the suggestion and opens the call");
await p.waitForSelector("#view-dax .dx-sig:not([hidden])");
check(/SUMMARIZECOLUMNS\(groupBy_column/.test(await p.locator("#view-dax .dx-sig").innerText()), "signature help shows the parameters");
await p.locator("#dax-editor").pressSequentially("Productos[Cat");
await p.waitForSelector("#view-dax .dx-ac:not([hidden]) .dx-it");
check((await p.locator("#view-dax .dx-ac .dx-it").first().innerText()).includes("Categoria"), "autocomplete suggests columns after Table[");
await p.keyboard.press("Enter");
await p.locator("#dax-editor").pressSequentially(', "Ventas", [Ven');
await p.waitForSelector("#view-dax .dx-ac:not([hidden]) .dx-it");
check((await p.locator("#view-dax .dx-ac .dx-it").first().innerText()).includes("Ventas"), "autocomplete suggests measures after [");
await p.keyboard.press("Escape");
await p.waitForSelector("#view-dax .dx-err");
check((await p.locator("#view-dax .dx-msg").innerText()).length > 3, "an incomplete query gets a squiggle and a message");
await p.locator("#dax-editor").fill("evaluate calculate(sum(Ventas[Cantidad]), filter(all(Productos), Productos[Precio] > 100 && Productos[Costo] > 1), keepfilters(values(Calendario[Año])))");
await p.evaluate(() => ACT.daxfmt());
const fmtd = await p.inputValue("#dax-editor");
check(fmtd.startsWith("EVALUATE\nCALCULATE (\n    SUM ( Ventas[Cantidad] ),\n    FILTER (") && fmtd.includes("Productos[Precio] > 100 && Productos[Costo] > 1") && fmtd.trimEnd().endsWith(")"), "Format query lays out the DAX like DAX Formatter");
check(await p.evaluate(() => daxFormat('DEFINE MEASURE Ventas[X]=DIVIDE([A],[B]) EVALUATE ROW("a",1+2) ORDER BY [A] DESC') === 'DEFINE\n    MEASURE Ventas[X] =\n        DIVIDE ( [A], [B] )\nEVALUATE\nROW ( "a", 1 + 2 )\nORDER BY\n    [A] DESC'), "formatter handles DEFINE / EVALUATE / ORDER BY");
check(await p.evaluate(() => daxFormat("var x = 1 + 2 return x * -3") === "VAR x =\n    1 + 2\nRETURN\n    x * -3"), "formatter handles VAR / RETURN and unary minus");
await p.locator("#dax-editor").fill("EVALUATE ROW(\"a\", [NoExiste])");
await p.getByRole("button", { name: /Ejecutar/ }).click();
await p.waitForSelector("#view-dax .dax-err");
check((await p.locator("#view-dax .dx-err").count()) > 0, "a failing run squiggles the offending name");
await p.click("#view-dax .pg-add");
check((await p.locator("#view-dax .pagebar .pg").count()) === 2 && (await p.locator("#st-left").innerText()).trim() === "2 consultas de 2", "«+» adds a query tab");
await p.locator("#view-dax .pagebar .pg-del").click();
check((await p.locator("#view-dax .pagebar .pg").count()) === 1, "a query tab can be closed");
// R81: guardar espera la escritura de la consulta ya en curso, falla si ella falla y se puede reintentar
let daxFail = false;
await p.route("**/api/dax/queries", async (r) => { if (r.request().method() !== "PUT") return r.continue(); await new Promise((ok) => setTimeout(ok, 700)); return daxFail ? r.fulfill({ status: 400, contentType: "application/json", body: '{"error":"sin disco"}' }) : r.continue(); });
const saveQ = async (text, wait) => {
  await p.locator("#dax-editor").fill(text);
  await p.waitForTimeout(wait);
  return p.evaluate(() => api("GET", "/api/project").then((j) => j.dax_queries.tabs[0].text, (e) => "error: " + e.message));
};
check((await saveQ("EVALUATE ROW(\"en curso\", 1)", 450)).includes("en curso"), "saving waits for the query write in flight");
daxFail = true;
check((await saveQ("EVALUATE ROW(\"falla\", 1)", 450)) === "error: sin disco", "a failed query write stops the save");
daxFail = false;
check((await p.evaluate(() => api("GET", "/api/project").then((j) => j.dax_queries.tabs[0].text))).includes("falla"), "the next save writes it again");
await p.unroute("**/api/dax/queries");

// back to the report at the smallest supported size: no page scroll, nothing cut off
await goView("report");
await p.setViewportSize({ width: 1280, height: 720 });
await p.waitForTimeout(1500);
check(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth && document.documentElement.scrollHeight <= innerHeight), "1280x720: no page scroll");
check(await p.locator("#ribbon .rtab").evaluate((e) => e.scrollWidth <= e.clientWidth + 2), "1280x720: Inicio ribbon fits");
await p.screenshot({ path: `${out}/binam-1280.png` });

check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
