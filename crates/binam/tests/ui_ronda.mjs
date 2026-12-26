// Ronda manual contra Desktop (notes/68): node ui_ronda.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge)
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
ctx.setDefaultTimeout(10000);
const errors = [];
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const eq = (got, want, msg) => check(JSON.stringify(got) === JSON.stringify(want), msg + " " + JSON.stringify(got));

/** Página nueva como si Windows tuviera ese formato regional (el servidor lo pone en data-locale). */
async function open(locale) {
  const p = await ctx.newPage();
  await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch { /* sin almacenamiento */ } });
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.route((u) => u.pathname === "/", async (route) => {
    const r = await route.fetch();
    await route.fulfill({ response: r, body: (await r.text()).replace(/data-locale="[^"]*"/, `data-locale="${locale}"`) });
  });
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  return p;
}
const p = await open("es-MX");
await p.click('#menutabs [data-tab="Archivo"]');
await Promise.all([p.waitForResponse((r) => r.url().endsWith("/api/report")), p.click('[data-act="sample"]')]); // si no, la carga del ejemplo pisa la página nueva
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.filters = []; addPage(); });
await p.waitForTimeout(800);
const M = (name) => ({ type: "measure", name }), C = (table, column) => ({ table, column });
const mk = (type, fields, extra = {}) => p.evaluate(([type, fields, extra]) => { const v = addVisual(type); Object.assign(v.fields, fields); Object.assign(v, extra); renderCanvas(); return v.id; }, [type, fields, extra]);
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const texts = async (id, sel) => (await vis(id).locator(sel).allTextContents()).map((t) => t.trim());

/* ---------- R45: formato regional de Windows ---------- */
eq(await p.evaluate(() => [nloc(28271.42), nloc(2016), nloc(12345), fmt(1234567.8), fmt(0.125, "Margen %"), dec1(3.25)]),
  ["28,271.42", "2016", "12,345", "1.23 mill.", "12.5 %", "3.3"], "R45 es-MX: miles con coma y decimales con punto");
eq(await p.evaluate(() => [PBIFMT.format(28271.42, "#,##0.00", "es-ES"), PBIFMT.format(28271.42, "#,##0.00", "es-CO"), PBIFMT.format(28271.42, "#,##0.00", "es-PE"), PBIFMT.format(28271.42, "#,##0.00", "de-DE")]),
  ["28.271,42", "28.271,42", "28,271.42", "28.271,42"], "R45 separadores de otras regiones, también sin tabla propia");
{
  const id = await mk("table", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] });
  await vis(id).locator("tbody td").first().waitFor();
  const cells = (await texts(id, "tbody td")).filter((t) => /\d/.test(t));
  check(cells.length > 0 && cells.every((t) => /^\$?\d{1,3}(,\d{3})*(\.\d+)?$/.test(t)), "R45 celdas de la tabla en es-MX " + JSON.stringify(cells));
}
{
  const es = await open("es-ES");
  eq(await es.evaluate(() => [nloc(28271.42), nloc(2016), nloc(1234.5), document.documentElement.lang]), ["28.271,42", "2016", "1.234,5", "es"], "R45 es-ES conserva coma decimal; la interfaz sigue en español");
  await es.close();
}

/* ---------- R50: ejes ---------- */
eq(await p.evaluate(() => [PBIFMT.visual(500, null, "es-MX", "axis", 1, 1500), ...[[0, 500, 1000, 1500], [0, 5e5, 1e6]].map((ticks) => PBIFMT.axisDecimals(ticks, null, "axis", ticks.at(-1)))]),
  ["0.5 mil", 1, 1], "R50 los decimales del eje salen del paso entre marcas");
eq(await p.evaluate(() => [PBIFMT.axisDecimals([-0.1, -0.08, 0], "0.00%", "axis", 0.1), PBIFMT.axisDecimals([14.5, 15], "$#,##0.00", "axis", 15), PBIFMT.visual(-2e5, "$#,##0;($#,##0)", "en-US", "axis", 1, 1e6)]),
  [0, 1, "($0.2 mill.)"], "R61 eje sin decimales sobrantes y unidad dentro del paréntesis");
for (const type of ["column", "bar", "line"]) {
  const id = await mk(type, { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { format: { labels: { show: false } } });
  await vis(id).locator("svg.vz text").first().waitFor();
  const ticks = (await texts(id, "svg.vz text")).filter((t) => /^[\d.,]+( mil| mill\.)?$/.test(t));
  check(ticks.length > 2 && new Set(ticks).size === ticks.length && !ticks.some((t) => / k| M$/.test(t)), `R50 eje de ${type}: marcas sin repetir y con «mil»/«mill.» ` + JSON.stringify(ticks));
}

/* ---------- R61: columnas con muchas categorías, circular ---------- */
eq(await p.evaluate(() => axisLabels({ type: "scatter", fields: {}, format: { numbers: { fmtstr: "0.00 %;-0.00 %" } } }, "xAxis", { lo: -0.08, hi: 0, ticks: [-0.08, -0.04, 0] })), ["-8%", "-4%", "0%"], "R61 eje de porcentaje: «-8%»");
{
  const rows = Array.from({ length: 60 }, (_, i) => [`${i + 10} - Tienda de prueba`, 4e5 + 1e3 * i]);
  const fake = (route) => route.fulfill({ json: { columns: ["Categoria", "Ventas"], rows } });
  await p.route("**/api/query", fake);
  const id = await mk("column", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { format: { labels: { show: true } } });
  await vis(id).locator(".xscroll > div").waitFor();
  const g = await vis(id).locator(".xscroll > div").evaluate((e) => {
    const bars = [...e.querySelectorAll("rect")].map((x) => x.getBBox()).filter((x) => x.width > 5), t = [...e.querySelectorAll("text")].filter((x) => /mill/.test(x.textContent)).map((x) => x.getBBox());
    return { over: e.scrollWidth > e.clientWidth + 100, labels: t.length, above: t.every((x) => bars.some((q) => Math.abs(q.x + q.width / 2 - x.x - x.width / 2) < 2 && x.y + x.height <= q.y + 4)) };
  });
  check(g.over && g.labels > 5 && g.above, "R61 sesenta columnas: barra de desplazamiento y etiquetas encima " + JSON.stringify(g));
  rows.splice(0, 60, ["Fashions Direct", 16e6], ["Lindseys", 6e6]);
  const pie = await mk("pie", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { format: { labels: { show: true, content: "catval" } }, w: 4, h: 8 });
  await vis(pie).locator("svg.vz path").first().waitFor();
  const q = await vis(pie).evaluate((e) => { const s = e.querySelector("svg.vz"), k = Math.min(s.clientWidth, s.clientHeight), c = [...s.querySelectorAll("path")].map((x) => x.getBBox()); return { ratio: Math.max(...c.map((x) => x.height)) / k, t: [...s.querySelectorAll("text")].map((x) => x.textContent) }; });
  check(q.ratio > 0.6 && !q.t.some((t) => t.includes("…")) && /16(\.0)? mill\./.test(q.t.join(" ")), "R61 circular grande y con el valor entero " + JSON.stringify(q));
  await p.unroute("**/api/query", fake);
}

/* ---------- R59: tema heredado que el Layout solo nombra ---------- */
eq(await p.evaluate(() => { const old = S.report; try { return ["Concourse", "Otro"].map((theme) => { S.report = { pbi: { legacyLayout: { theme } } }; return themeColors()[0]; }); } finally { S.report = old; } }), ["#2DA2BF", "#01B8AA"], "R59 paleta de «Concourse»");

/* ---------- R46: título automático ---------- */
const head = async (id) => [(await vis(id).locator(".vh").textContent()).trim(), ...(await texts(id, ".pbi-subtitle"))];
{
  const id = await mk("column", { groups: [C("Productos", "Categoria")], values: [] });
  eq(await head(id), ["Categoria"], "R46 solo con la categoría");
  await p.evaluate((id) => { visual(id).fields.values.push({ type: "measure", name: "Ventas" }); renderCanvas(); }, id);
  eq(await head(id), ["Ventas", "por Categoria"], "R46 al añadir el valor cambia a «Ventas» y «por Categoria»");
  await p.evaluate((id) => { visual(id).fields.values.push({ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }); renderCanvas(); }, id);
  eq(await head(id), ["Ventas y Suma de Cantidad", "por Categoria"], "R46 dos valores");
  await p.evaluate((id) => { setTitle(visual(id), "Propio"); renderCanvas(); }, id);
  eq(await head(id), ["Propio"], "R46 el título escrito sustituye también al subtítulo");
  const t = await mk("table", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] });
  eq(await head(t), [""], "R46 una tabla no lleva título");
  const s = await mk("slicer", { groups: [C("Productos", "Categoria")] });
  await vis(s).locator(".pbi-slicer-header").waitFor();
  eq([...(await head(s)), ...(await texts(s, ".pbi-slicer-header"))], ["", "Categoria"], "R46 la segmentación lleva el nombre del campo como encabezado");
}

/* ---------- R47, R51 y R38: panel Datos ---------- */
{
  await p.evaluate(async () => {
    await api("POST", "/api/calc/column", { table: "Ventas", name: "Doble", expression: "Ventas[Cantidad] * 2" });
    S.model = await api("GET", "/api/model");
    addPage(); S.model.tables.forEach((t) => open.add(t.name)); renderAll();
  });
  await p.waitForTimeout(500);
  const names = await p.evaluate(() => [...document.querySelectorAll("#fieldtree > .tbl")].map((t) => [t.dataset.table, [...t.querySelectorAll(":scope > .cols > .field .fname")].map((x) => x.textContent), !!t.querySelector(".field:not(.measure)")]));
  const sorted = (a) => JSON.stringify(a) === JSON.stringify([...a].sort((x, y) => x.localeCompare(y, "es", { sensitivity: "base", numeric: true })));
  check(sorted(names.filter((t) => t[2]).map((t) => t[0])) && names.every((t) => sorted(t[1])), "R51 tablas y campos por orden alfabético, medidas incluidas " + JSON.stringify(names.map((t) => t.slice(0, 2))));
  const row = (n) => p.locator("#fieldtree .field", { has: p.locator(".fname", { hasText: new RegExp("^" + n + "$") }) }).first();
  const icons = await p.evaluate(() => Object.fromEntries([...document.querySelectorAll("#fieldtree .field")].map((e) => { const f = JSON.parse(e.dataset.f); return [f.column || f.name, fieldIcon(f)]; })));
  eq([icons.Doble, icons.Cantidad, icons.Categoria, icons.Ventas], ["calccol", "sigma", null, "calc"], "R51 iconos: calculada, sumada, texto y medida");
  eq([await row("Categoria").getAttribute("title"), await row("Doble").getAttribute("title")], ["'Productos'[Categoria]", "'Ventas'[Doble]"], "R51 la ayuda del campo dice la tabla y la columna");

  const cat = row("Categoria").locator("input.add"), ven = row("Ventas").locator("input.add");
  check(await cat.isVisible() && !(await cat.isChecked()), "R47 casilla visible sin pasar el ratón y sin marcar");
  await cat.click();
  const box = await p.evaluate(() => { const v = visual(S.sel); return [v.type, ...[v.x * 64, v.y * 32, v.w * 64, v.h * 32].map(Math.round), page().visuals.length]; });
  eq(box, ["table", 10, 10, 280, 280, 1], "R38 marcar una categoría crea una tabla de 280x280 en (10,10)");
  check(await cat.isChecked() && await p.locator('#fieldtree .tbl.used[data-table="Productos"]').count() === 1, "R47 queda marcada, y su tabla también");
  await ven.click();
  eq(await p.evaluate(() => [visual(S.sel).fields.groups.length, visual(S.sel).fields.values.length, page().visuals.length]), [1, 1, 1], "R47 la segunda casilla añade al mismo visual");
  await cat.click();
  eq([await cat.isChecked(), await ven.isChecked(), await p.evaluate(() => visual(S.sel).fields.groups.length)], [false, true, 0], "R47 desmarcar quita el campo del visual");
  await p.evaluate(() => { S.sel = null; renderCanvas(); renderViz(); });
  check(!(await ven.isChecked()), "R47 sin visual seleccionado no hay casillas marcadas");
  await cat.click();
  eq(await p.evaluate(() => { const v = visual(S.sel); return [Math.round(v.x * 64), Math.round(v.y * 32)]; }), [10, 290], "R38 el segundo visual va debajo del primero");
}

/* ---------- R53: la tabla tiene un solo pozo ---------- */
{
  const id = await mk("table", { groups: [C("Productos", "Categoria"), C("Productos", "ProductoID")], values: [M("Ventas")] });
  await p.evaluate(() => renderViz());
  const heads = () => p.locator("#vizpane .well h4").allTextContents();
  eq(await heads(), ["Columnas"], "R53 un solo apartado «Columnas»");
  eq((await p.locator("#vizpane .well .chip > span").allTextContents()), ["Categoria", "ProductoID", "Ventas"], "R53 con todos los campos");
  await p.locator('#vizpane .well[data-well="groups"] .chip').nth(1).locator("select").selectOption("SUM");
  eq(await p.evaluate((id) => { const f = visual(id).fields; return [f.groups.map((x) => x.column), f.values.map((x) => x.agg || x.name)]; }, id), [["Categoria"], ["Ventas", "SUM"]], "R53 un número pasa de «No resumir» a Suma");
  await p.locator('#vizpane .well[data-well="values"] .chip').nth(1).locator("select").selectOption("NONE");
  eq(await p.evaluate((id) => visual(id).fields.groups.map((x) => x.column), id), ["Categoria", "ProductoID"], "R53 y vuelve con «No resumir»");
  await p.evaluate(() => { const dt = new DataTransfer(); dt.setData("text/plain", JSON.stringify({ kind: "measure", name: "Costo" })); document.querySelector('#vizpane .well[data-well="groups"]').dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt })); });
  eq(await p.evaluate((id) => visual(id).fields.values.map((x) => x.name), id), ["Ventas", "Costo"], "R53 una medida soltada en «Columnas» entra en la tabla");
  await p.evaluate((id) => { visual(id).fields = { groups: [], values: [] }; renderCanvas(); renderViz(); }, id);
  eq([await heads(), await p.locator("#vizpane .well .ph").count()], [["Columnas"], 1], "R53 vacía: un apartado y un hueco");
}

/* ---------- R52: filtro por el valor ---------- */
{
  const id = await mk("table", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] });
  await p.evaluate(() => { document.querySelector("#pane-filters")?.classList.remove("off"); M5.pane(); });
  const cards = p.locator('#pane-filters .fsec[data-scope="visual"] .fcard');
  eq((await cards.evaluateAll((l) => l.map((e) => [e.querySelector(".fc-n").textContent, e.querySelector(".fc-s").textContent]))), [["Categoria", "es (todos)"], ["Ventas", "es (todos)"]], "R52 una tarjeta por campo, también la del valor");
  const val = p.locator('#pane-filters .fcard[data-value][data-field="Ventas"]');
  await vis(id).locator("tbody tr").nth(2).waitFor();
  await val.locator(".fc-h").evaluate((e) => e.click());
  await val.locator(".fc-val1").evaluate((e) => { e.value = "300000"; e.dispatchEvent(new Event("input")); });
  await val.locator(".fc-apply").evaluate((e) => e.click());
  await p.waitForFunction((id) => document.querySelectorAll(`.visual[data-id="${id}"] tbody tr`).length === 2, id);
  eq([await texts(id, "tbody tr td:first-child"), (await val.locator(".fc-s").textContent())], [["Bicicletas", "Ropa"], "es mayor que 300,000"], "R52 «Ventas es mayor que 300,000» deja dos categorías");
  await val.locator(".fc-clear").evaluate((e) => e.click());
  await p.waitForFunction((id) => document.querySelectorAll(`.visual[data-id="${id}"] tbody tr`).length === 3, id);
  check(!(await p.evaluate((id) => visual(id).mfilters, id)), "R52 borrar el filtro devuelve las tres");
}

const lit = (x) => ({ expr: { Literal: { Value: typeof x === "string" ? `'${x}'` : typeof x === "number" ? `${x}D` : String(x) } } });
const props = (o, selector) => [{ properties: Object.fromEntries(Object.entries(o).map(([k, x]) => [k, x && typeof x === "object" ? x : lit(x)])), ...(selector ? { selector } : {}) }];
const fresh = async () => { await p.evaluate(() => { S.cross = null; S.report.filters = []; addPage(); }); await p.waitForTimeout(600); };
const settle = (ms = 700) => p.waitForTimeout(ms);

/* ---------- R87 y R88: segmentación desplegable ---------- */
{
  await fresh();
  const where = { filter: { Where: [{ Condition: { In: { Expressions: ["Pais", "Ciudad"].map((Property) => ({ Column: { Property } })), Values: [[lit("México").expr, lit("Monterrey").expr]] } } }] } };
  const paises = await p.evaluate(async () => (await api("POST", "/api/query", { groups: [["Clientes", "Pais"], ["Clientes", "Ciudad"]], measures: [], filters: [], limit: 50 })).rows);
  const [pais, ciudad] = paises[0], otra = paises.find((x) => x[0] !== pais);
  where.filter.Where[0].Condition.In.Values = [[lit(pais).expr, lit(ciudad).expr]];
  const id = await mk("slicer", { groups: [C("Clientes", "Pais"), C("Clientes", "Ciudad")] }, { x: 2, y: 2, w: 4, h: 2.2, format: { slicer: { style: "dropdown" } }, pbi: { visualType: "slicer", objects: { general: [{ properties: { filter: where } }], data: props({ mode: "Dropdown" }) } } });
  await settle();
  eq([await texts(id, ".pbi-slicer-header"), await texts(id, ".sl-dd span:first-child")], [["Pais, Ciudad"], [`${pais} (Pais) + ${ciudad} (Ciudad)`]], "R63 encabezado con todos los campos y la selección guardada");
  check(!(await vis(id).evaluate((e) => e.textContent.includes("Borrar selección"))) && await vis(id).locator(".pbi-slicer-header .sl-erase").count() === 1, "R63 goma en el encabezado y sin «Borrar selección» debajo");
  await vis(id).locator(".sl-dd").click();
  const pop = vis(id).locator(".sl-list");
  await pop.waitFor();
  const g = await pop.evaluate((e) => ({ lv1: e.querySelectorAll('.slh-row[data-lv="1"]').length, half: [...e.querySelectorAll("input")].filter((x) => x.indeterminate).length }));
  check(g.lv1 > 0 && g.half === 1, "R92 la lista abre con lo elegido desplegado y la marca parcial " + JSON.stringify(g));
  const row = (t) => pop.locator(".slh-row label", { hasText: t }).first().locator("input");
  await row(otra[0]).click(); await settle();
  eq([await texts(id, ".sl-dd span:first-child"), await pop.count()], [[`${otra[0]} (Pais)`], 1], "R91 clic sin Ctrl sustituye la selección y no cierra la lista");
  await p.keyboard.press("Escape"); await settle(300);
  eq(await pop.count(), 0, "R92 Esc cierra la lista");
  await vis(id).locator(".sl-dd").click(); await p.mouse.click(5, 600); await settle(300);
  eq(await pop.count(), 0, "R92 un clic fuera cierra la lista");
  const btn = await mk("button", {}, { pbi: { visualType: "actionButton", objects: { text: props({ text: "Clear all slicers" }) }, container: { visualLink: props({ show: true, type: "ClearAllSlicers" }) } } });
  await vis(btn).locator(".vb").click({ modifiers: ["Control"] }); await settle();
  eq([await texts(id, ".sl-dd span:first-child"), await p.evaluate((id) => [visual(id).selected, visual(id).range], id)], [["Todas"], [[], null]], "R88 Ctrl+clic en el botón borra la segmentación, que no vuelve");
}

/* ---------- R07/R87: singleSelect=false acumula sin Ctrl también en la jerarquía ---------- */
for (const single of [false, true, undefined]) {
  await fresh();
  const hojas = await p.evaluate(async () => (await api("POST", "/api/query", { groups: [["Clientes", "Pais"], ["Clientes", "Ciudad"]], measures: [], filters: [], limit: 50 })).rows);
  const objects = { data: props({ mode: "Basic" }), ...(single === undefined ? {} : { selection: props({ singleSelect: single }) }) };
  const id = await mk("slicer", { groups: [C("Clientes", "Pais"), C("Clientes", "Ciudad")] }, { x: 2, y: 2, w: 4, h: 6, pbi: { visualType: "slicer", objects } });
  await settle();
  for (const x of [hojas[0][0], hojas.find((r) => r[0] !== hojas[0][0])[0]]) { await vis(id).locator(".slh-row label", { hasText: x }).first().locator("input").click(); await settle(); }
  eq(await p.evaluate((id) => visual(id).range.h.nodes.length, id), single === false ? 2 : 1, `R07/R91 jerarquía, dos clics sin Ctrl con singleSelect=${single}`);
}

/* ---------- R80: resaltar el anillo ---------- */
{
  await fresh();
  const col = await mk("column", { groups: [C("Clientes", "Segmento")], values: [M("Ventas")] });
  const don = await mk("donut", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { format: { labels: { show: true, content: "valpct" } } });
  await vis(don).locator("path.mk").first().waitFor();
  const before = await texts(don, "svg.vz text");
  await vis(col).locator("rect.mk").first().click(); await settle(1200);
  const g = await vis(don).evaluate((e) => ({ dim: [...e.querySelectorAll("path.mk")].every((x) => x.getAttribute("fill-opacity") === "0.4"), hl: e.querySelectorAll("path.hl").length, n: e.querySelectorAll("path.mk").length }));
  const after = await texts(don, "svg.vz text"), pct = (l) => l.reduce((a, t) => a + parseFloat(/\(([\d.]+)/.exec(t)?.[1] || 0), 0);
  check(g.dim && g.hl === g.n && pct(before) > 80 && pct(after) < pct(before) * 0.6, "R80 sectores atenuados, parte resaltada y etiquetas con su valor " + JSON.stringify([g, before, after]));
  eq(await vis(col).evaluate((e) => [...e.querySelectorAll('text[font-weight="700"]')].length), 1, "R80 la categoría elegida, en negrita");
}

/* ---------- R85, R84 y R86: menú «…» ---------- */
{
  await fresh();
  const id = await mk("column", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { x: 1, y: 2, w: 6, h: 8 });
  await vis(id).locator("rect.mk").first().waitFor();
  const menu = async () => { await vis(id).locator('.vicons [data-i="more"]').click({ force: true }); await settle(300); return p.locator(".ix-menu button").evaluateAll((l) => l.map((e) => [e.textContent.replace("▸", ""), !!e.querySelector("svg")])); };
  await vis(id).hover();
  const items = await menu();
  eq([items.map((x) => x[0]), items.every((x) => x[1])], [["Mostrar como tabla", "Exportar datos", "Nuevo cálculo visual", "Destacados", "Ordenar por", "Configurar una respuesta comprobada (versión preliminar)", "Quitar"], true], "R84 orden e iconos del menú «…»");
  const size = () => vis(id).locator('.vicons [data-i="more"]').evaluate((e) => Math.round(e.getBoundingClientRect().height));
  const a = await size(); await p.evaluate(() => setZoom(50)); const z = await size(); await p.evaluate(() => fitZoom());
  check(a > 12 && Math.abs(a - z) <= 1, `R84 los iconos del encabezado no encogen con el zoom (${a}, ${z})`);
  await p.locator(".ix-menu button").first().click(); await settle(900);
  const f = await vis(id).evaluate((e) => { const v = e.querySelector(".astable-v"), t = e.querySelector(".astable-t"); return { bars: v?.querySelectorAll("rect.mk").length, rows: t?.querySelectorAll("tbody tr").length, under: t?.getBoundingClientRect().top >= v?.getBoundingClientRect().bottom - 1, wide: e.offsetWidth > PAGE_W - 20, back: e.querySelector(".ix-back")?.textContent }; });
  check(f.bars === 3 && f.rows === 3 && f.under && f.wide && /Volver al informe/.test(f.back), "R85 modo de enfoque con la gráfica arriba y la tabla debajo " + JSON.stringify(f));
  await vis(id).locator(".ix-back").click(); await settle();
  eq(await vis(id).evaluate((e) => [e.classList.contains("ix-focus"), e.querySelectorAll(".astable-t").length, e.querySelectorAll("rect.mk").length]), [false, 0, 3], "R85 «Volver al informe» deja la gráfica como estaba");
  await p.evaluate(() => { window.__save = window.saveFile; window.saveFile = async (name, type, text) => { window.__csv = [name, String(text).replace(/^\uFEFF/, "").split("\r\n")[0]]; return true; }; });
  await p.evaluate((id) => OBX.exportDialog(visual(id)), id);
  const own = await p.evaluate(() => window.__csv);
  await p.evaluate((id) => { visual(id).pbi = { visualType: "clusteredColumnChart", objects: {} }; return OBX.exportDialog(visual(id)); }, id);
  const imp = await p.evaluate(() => { window.saveFile = window.__save; return window.__csv; });
  eq([own, imp], [["Ventas por Categoria.csv", "Categoria,Ventas"], ["Ventas por Categoria.csv", "Ventas,Categoria"]], "R86 nombre del título; en un informe importado, los valores primero");
}

/* ---------- R79 y R69 ---------- */
{
  await p.evaluate(() => showImportResult({ ok: true, modifiedMs: Date.now(), diagnostics: [{ code: "OBC201", severity: "warning", message: "x" }] }));
  const over = await p.evaluate(() => { const r = document.querySelector("#import-warnings").getBoundingClientRect(); return [...document.querySelectorAll("#pane-viz, #pane-data, #pane-filters")].some((e) => { const q = e.getBoundingClientRect(); return q.width && r.left < q.right && r.right > q.left && r.top < q.bottom - 1 && r.bottom > q.top; }); });
  check(!over, "R79 los avisos de apertura no tapan los paneles");
  await p.evaluate(() => document.querySelector("#import-warnings").remove());
  await fresh();
  const id = await mk("image", {}, { src: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" });
  await p.evaluate(() => IX.select([])); await vis(id).hover();
  const a = await vis(id).locator(".img-ctl").isVisible();
  await p.evaluate((id) => IX.select([id], id), id);
  eq([a, await vis(id).locator(".img-ctl").isVisible()], [false, true], "R69 los botones de la imagen salen al seleccionarla, no al pasar el ratón");
}

/* ---------- R78: panel Formato ---------- */
{
  await fresh();
  const id = await mk("column", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] });
  const show = (sub, open = []) => p.evaluate(([id, sub, open]) => { IX.select([id], id); S.vtab = "format"; S.fsub = sub; S.fopen = new Set(open); renderViz(); }, [id, sub, open]);
  await show("visual");
  const sw = await p.locator("#vizpane .fmt > .fsec2 > .fhead").evaluateAll((l) => l.filter((e) => e.querySelector(".sw")).map((e) => e.dataset.sec));
  eq(sw, ["legend", "zoom", "labels"], "R78 interruptor solo en Leyenda, Zoom y Etiquetas");
  eq(await p.evaluate(() => [[...document.querySelectorAll("#vizpane .fhead .ft")].filter((e) => e.offsetHeight > 26).length, [...document.querySelectorAll("#vizpane .fmt > *")].filter((e) => !e.classList.contains("fsec2")).length]), [0, 0], "R78 nombres en una línea y ningún control suelto");
  await show("visual", ["visual:yAxis"]);
  check(await p.locator('#vizpane .fbody [data-fmt="yAxis.show"]').count() === 1, "R78 «Mostrar» queda dentro del Eje Y");
  await show("general", ["general:title", "general:tooltip"]);
  const t = await p.evaluate(() => { const fx = document.querySelector("#vizpane .prow > .fxb").getBoundingClientRect(), inp = document.querySelector('[data-fmt="title.text"]'), q = inp.getBoundingClientRect(); return [inp.value, Math.abs(fx.top - q.top) < 6 && fx.left >= q.right, document.querySelector('[data-fmt="title.bg"]').classList.contains("none"), !!document.querySelector('.fsec2 [data-fmt="tooltip.page"]')]; });
  eq(t, ["Ventas por Categoria", true, true, true], "R78 título automático en el cuadro, «fx» al lado, fondo sin color y página de tooltip en su sección");
  eq((await p.locator("#vizpane .fmt > .fsec2 > .fhead .ft").allTextContents()).slice(0, 4), ["Propiedades", "Título", "Botones de acción", "Efectos"], "R78 «Botones de acción» en General");
}

/* ---------- R62 y R63: informe importado ---------- */
{
  await fresh();
  const PNG = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  const asked = [];
  const net = async (route) => { asked.push(route.request().postDataJSON().url); await route.fulfill({ json: { src: asked.at(-1).includes("ok") ? PNG : null } }); };
  await p.route("**/api/network/image", net);
  const measure = (Property) => ({ expr: { Measure: { Expression: { SourceRef: { Entity: "Ventas" } }, Property } } });
  const txt = await mk("textbox", {}, { html: "<p>Van </p>", w: 4, h: 1, pbi: { visualType: "textbox", objects: {
    general: [{ properties: { paragraphs: [{ textRuns: [{ value: "Van " }, { value: { propertyIdentifier: { objectName: "values", propertyName: "expr" }, selector: { id: "Frase" } } }] }] } }],
    values: [{ properties: { expr: { expr: { Min: { Expression: { Column: { Expression: { Subquery: { Query: { Select: [measure("Ventas").expr] } } }, Property: "x" } } } } } }, selector: { id: "Frase" } }] } } });
  await p.waitForFunction((id) => /\d/.test(document.querySelector(`.visual[data-id="${id}"] .dynval`)?.textContent), txt);
  eq([await texts(txt, ".tbx").then((l) => /^Van [\d.]+$/.test(l[0])), await vis(txt).locator(".tbx").evaluate((e) => getComputedStyle(e).overflowY)], [true, "hidden"], "R62 frase con el valor de una medida y sin barra de desplazamiento");
  const card = await mk("card", { values: [M("Margen %")] }, { w: 1.3, h: 2, pbi: { visualType: "cardVisual", objects: { label: props({ show: false }, { id: "default" }), value: props({ fontSize: 14 }, { id: "default" }), padding: props({ paddingSelection: "Custom", leftMargin: 9 }, { id: "default" }) } } });
  await vis(card).locator(".card-val").waitFor();
  eq(await vis(card).locator(".card-wrap").evaluate((e) => { const c = getComputedStyle(e); return [c.paddingLeft, c.paddingRight, c.borderTopWidth]; }), ["9px", "0px", "0px"], "R62 el relleno personalizado deja a cero los bordes sin valor");
  const classic = await mk("card", { values: [M("Ventas")] }, { pbi: { visualType: "card", objects: {} } });
  await vis(classic).locator(".card-val").waitFor();
  await p.evaluate(() => { S.sel = null; renderCanvas(); }); await vis(classic).locator(".card-val").waitFor(); // seleccionado, el marco de selección cuenta como borde
  eq(await vis(classic).evaluate((e) => [getComputedStyle(e.querySelector(".card-wrap")).alignItems, ["none", "hidden"].includes(getComputedStyle(e).borderTopStyle) || getComputedStyle(e).borderTopColor === "rgba(0, 0, 0, 0)" || getComputedStyle(e).borderTopWidth === "0px"]), ["center", true], "R62 tarjeta clásica centrada y sin borde");
  const mini = await mk("column", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] }, { w: 1.7, h: 3, pbi: { visualType: "clusteredColumnChart", qextra: { sortDefinition: { sort: [{ direction: "Descending", field: { Column: { Expression: { SourceRef: { Entity: "Productos" } }, Property: "Categoria" } } }] } }, objects: {
    categoryAxis: props({ show: false, showAxisTitle: false }), valueAxis: props({ show: false, showAxisTitle: false }),
    dataPoint: [{ properties: { fill: { solid: { color: { expr: { FillRule: { Input: measure("Ventas").expr, FillRule: { linearGradient2: { min: { color: lit("#000000").expr }, max: { color: lit("#ffffff").expr } } } } } } } } } }] } } });
  await vis(mini).locator("rect.mk").nth(2).waitFor();
  const m = await vis(mini).evaluate((e) => { const r = [...e.querySelectorAll("rect.mk")]; return { cats: r.map((x) => x.dataset.cat), fill: r.map((x) => x.getAttribute("fill")), sc: e.querySelectorAll(".xscroll").length, grid: e.querySelectorAll("svg.vz line").length }; });
  check(m.cats.join() === [...m.cats].sort().reverse().join() && m.fill.includes("#000000") && m.fill.includes("#ffffff") && !m.sc && !m.grid, "R63 minigráfico: orden guardado, degradado, sin cuadrícula ni barra " + JSON.stringify(m));
  const h = (column, lv) => ({ ...C("Calendario", column), pbi: { active: true }, lv });
  const line = await mk("line", { groups: [h("Año"), h("Mes")], values: [M("Ventas")] }, { pbi: { visualType: "lineChart", objects: { lineStyles: props({ lineChartType: "smooth", areaShow: true, strokeWidth: 1 }), valueAxis: props({ show: false }), categoryAxis: props({ show: false }) } } });
  await vis(line).locator("path.ln").waitFor();
  eq(await vis(line).evaluate((e) => { const d = e.querySelector("path.ln").getAttribute("d"); return [d.includes("C"), (d.match(/C/g) || []).length > 11, e.querySelectorAll("path.mk").length]; }), [true, true, 1], "R62 línea suave, sombreada y expandida a todos los niveles activos");
  const shape = await mk("shape", {}, { pbi: { visualType: "shape", objects: { shape: props({ tileShape: "line" }) } } });
  eq(await vis(shape).locator("line").evaluate((e) => [e.getAttribute("y1"), e.getAttribute("y2")]), ["50", "50"], "R62 la línea importada es horizontal");
  const date = await p.evaluate(async () => (await api("POST", "/api/query", { groups: [["Ventas", "Fecha"]], measures: [], filters: [], limit: 1 })).rows[0][0]);
  const sl = await mk("slicer", { groups: [C("Ventas", "Fecha")] }, { selected: [date], format: { slicer: { style: "dropdown" } }, pbi: { visualType: "slicer", objects: {} } });
  await settle();
  await vis(sl).locator(".sl-dd span:first-child").waitFor();
  check(/^[a-zé]+, \d+ de [a-z]+ de \d{4}$/.test((await texts(sl, ".sl-dd span:first-child"))[0]), "R63 fecha de la segmentación en formato largo " + JSON.stringify(await texts(sl, ".sl-dd span:first-child")));
  const got = await p.evaluate(async () => { const box = document.createElement("div"); box.append(EL.remoteImage("https://img.example/ok.png", "a"), EL.remoteImage("https://img.example/no.png", "b")); const first = box.innerHTML; await new Promise((r) => setTimeout(r, 400)); return [/ph/.test(first), [...box.children].map((e) => e.tagName), EL.remoteImage("http://img.example/x.png", "c")]; });
  eq([got, asked], [[true, ["IMG", "SPAN"], null], ["https://img.example/ok.png", "https://img.example/no.png"]], "R62 imagen externa por el servidor: marcador y luego la imagen; sin permiso queda el marcador");
  await p.unroute("**/api/network/image", net);
}

eq(await p.evaluate(() => h("textarea", { spellcheck: false }).spellcheck), false, "R99 los editores de fórmulas no llevan corrector ortográfico");

/* ---------- R106, R107 y R108 ---------- */
{
  await fresh();
  const id = await mk("column", { groups: [C("Productos", "Categoria")], values: [M("Ventas")] });
  eq(await p.evaluate((id) => axisLabels(visual(id), "yAxis", { lo: 0, hi: 1200, ticks: [0, 200, 1000] }, "Ventas").some((t) => /mil/.test(t)), id), false, "R106 por debajo de 10 000 el eje no pasa a miles");
  await p.evaluate(() => { S.report.bookmarks = []; M5.panes(); document.querySelector("#bm-add").click(); });
  eq(await p.evaluate(() => [S.report.bookmarks[0].opts, /null/.test(document.querySelector("#bmbody").textContent)]), [{ data: true, display: true, page: true, scope: "all" }, false], "R107 marcador con Datos y todos los visuales; R108 sin «null»");
  await p.evaluate(() => { S.report.bookmarks = []; M5.panes(); });
}

/* ---------- R99 (barra de Power Query) y R114 ---------- */
eq(await p.evaluate(() => document.querySelector("#pq-formula").getAttribute("spellcheck")), "false", "R99 la barra de fórmulas de Binam Queries no corrige ortografía");
await p.evaluate(() => toast("No se guardó el .pbix: prueba", true));
await p.waitForTimeout(5600);
eq(await p.evaluate(() => document.querySelector("#toast").classList.contains("on")), true, "R114 el aviso de guardado fallido sigue a los 5 s");
await p.click('#toast button[aria-label="Cerrar"]');
eq(await p.evaluate(() => document.querySelector("#toast").classList.contains("on")), false, "R114 se cierra con «×»");

/* @R */

eq(errors, [], "sin errores de página");
await p.screenshot({ path: `${out}/ui_ronda.png` });
console.log(`${pass} PASS, ${fail} FAIL`);
await b.close();
