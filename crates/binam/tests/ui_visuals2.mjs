// Visuals 2: maps, analytic visuals, placeholders, analytics pane, small multiples, table data bars... node ui_visuals2.mjs <url> <outdir>
// Real rendering assertions: counts of SVG/HTML elements, no console errors, screenshots in <outdir>.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith("js") ? "text/javascript" : "text/css" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 900) => p.waitForTimeout(ms);
const G = (t, c) => ({ table: t, column: c });
const SUM = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const MEA = (name) => ({ type: "measure", name });
const PAIS = G("Clientes", "Pais"), CIU = G("Clientes", "Ciudad"), CAT = G("Productos", "Categoria"), MES = G("Calendario", "AñoMes");

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; });

/* new page with one visual; returns its id */
let n = 0;
const mkv = async (type, fields, format = {}, size = [14, 11], extra = {}) => {
  const id = await p.evaluate(([type, fields, format, size, extra]) => {
    addPage(); S.page = S.report.pages.length - 1; renderAll();
    const v = addVisual(type);
    Object.assign(v.fields, fields); Object.assign(v, extra);
    for (const [k, o] of Object.entries(format)) v.format[k] = { ...v.format[k], ...o };
    v.format.title = { text: type }; v.x = 0; v.y = 0; v.w = size[0]; v.h = size[1];
    saveReport(); renderCanvas(); renderViz();
    return v.id;
  }, [type, fields, format, size, extra]);
  await settle(1400);
  return id;
};
const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
const cnt = (id, sel) => vis(id).locator(sel).count();
const until = async (id, sel, k) => { for (let i = 0; i < 25; i++) { if ((await cnt(id, sel)) >= k) break; await settle(200); } return cnt(id, sel); };
const shot = async (id, name) => { await vis(id).screenshot({ path: `${out}/visuals2-${name}.png` }); };
const on = async (id) => { await p.evaluate((id) => { const i = S.report.pages.findIndex((pg) => pg.visuals.some((v) => v.id === id)); if (i >= 0 && S.page !== i) { S.page = i; renderAll(); } }, id); await settle(900); };
const fmtSet = async (id, sec, o) => { await on(id); await p.evaluate(([id, sec, o]) => { const v = visual(id); v.format[sec] = { ...v.format[sec], ...o }; saveReport(); redrawVisual(v); }, [id, sec, o]); await settle(1100); };

/* ---- gallery: all measured entries enabled ---- */
{
  await p.evaluate(() => { addPage(); S.page = S.report.pages.length - 1; renderAll(); S.sel = null; S.vtab = "build"; renderViz(); });
  await settle(500);
  const total = await p.locator("#vizpane .vgrid .vi").count(), dis = await p.locator("#vizpane .vgrid .vi.dis").count();
  check(total === 45 && dis === 0, `gallery: ${total} icons, ${dis} disabled`);
  await p.locator('#vizpane .vi[data-type="moreviz"]').click(); await settle(300);
  check((await p.locator(".mvdlg .mvc").count()) >= 40, "Obtener más objetos visuales: dialog lists the built-in visuals");
  await p.keyboard.press("Escape"); await settle(200);
  check((await p.locator(".mvdlg").count()) === 0, "dialog closes with Escape");
}

/* ---- maps ---- */
{
  const M1 = await mkv("map", { groups: [CIU], values: [SUM] });
  const nb = await cnt(M1, "circle.mk"), np = await cnt(M1, "path.land");
  check(nb === 11 && np >= 170, `Map: 11 city bubbles on ${np} country paths`);
  await vis(M1).locator("circle.mk").first().hover({ force: true }); await settle(250);
  check(((await p.locator(".vtip").innerText()) || "").length > 3, "Map: bubble tooltip shows location and value");
  // E2: Desktop 2.160 mide «Botones de zoom» desactivado por defecto en el mapa de burbujas; se activa antes de probar el botón.
  check((await p.locator(`.visual[data-id="${M1}"] [data-mz="in"]`).count()) === 0, "Map: botones de zoom desactivados por defecto (medido)");
  await p.evaluate((id) => { visual(id).format.mapctl = { ...(visual(id).format.mapctl || {}), zoom: true }; saveReport(); redrawVisual(visual(id)); }, M1); await settle(500);
  await vis(M1).locator('[data-mz="in"]').click(); await settle(200);
  check(/scale\(1\.5\)/.test((await vis(M1).locator("g.world").getAttribute("transform")) || ""), "Map: zoom button scales the basemap");
  await vis(M1).locator('[data-mz="home"]').click();
  await shot(M1, "map");
  const M2 = await mkv("filledmap", { groups: [PAIS], values: [SUM] });
  const fills = await vis(M2).locator("path.fillshape").evaluateAll((a) => [...new Set(a.map((e) => e.getAttribute("fill")))]);
  check((await cnt(M2, "path.fillshape")) === 4 && fills.length >= 3, `Filled map: 4 countries shaded with ${fills.length} different colors`);
  check((await cnt(M2, ".maplegend .grad")) === 1, "Filled map: color legend");
  await shot(M2, "filledmap");
  const M3 = await mkv("shapemap", { groups: [PAIS], values: [SUM] });
  check((await cnt(M3, "path.fillshape")) === 4, "Shape map: 4 shapes shaded");
  const M4 = await mkv("azuremap", { groups: [CIU], values: [SUM] });
  check((await cnt(M4, "circle.mk")) === 11 && /Azure/.test(await vis(M4).locator(".mapattr").innerText()), "Azure map: bubbles on the offline vector basemap");
  const rs = await p.evaluate(() => [geoResolve("Texas", ["region"]), geoResolve("Alemania", ["country"]), geoResolve("Valparaíso", ["city"]), geoResolve("xx", ["city", "country"])].map((x) => !!x));
  check(rs.join() === "true,true,true,false", "geocoding: states, countries (es), cities resolve; unknown does not");
  await on(M1);
  await p.evaluate((id) => { visual(id).format.mapopts = { style: "dark", grid: true }; saveReport(); redrawVisual(visual(id)); }, M1);
  await settle(900);
  check((await cnt(M1, "line.mgrid")) > 0, "Map: format 'Opciones de mapa' (style/cuadrícula) changes the render");
  // format pane
  await p.evaluate((id) => { S.sel = id; S.vtab = "format"; S.fsub = "visual"; renderViz(); }, M1);
  await settle(300);
  const heads = await p.locator("#vizpane .fhead .ft").allInnerTexts();
  // E2: medido en Desktop 2.160 (notes/41 §B): secciones Configuración del mapa, Leyenda, Burbujas (con Tamaño y Colores) y Etiquetas de categoría; «Colores» ya no es cabecera propia.
  check(["Configuración del mapa", "Leyenda", "Burbujas", "Etiquetas de categoría"].every((x) => heads.includes(x)), "Map format pane: " + heads.join(", "));
}

/* ---- Key influencers, decomposition tree, narrative, Q&A, goals ---- */
{
  const K = await mkv("keyinf", { values: [SUM], groups: [CAT, PAIS] });
  check((await cnt(K, ".ki")) >= 3 && (await cnt(K, "rect.kbar")) >= 2, `Elementos influyentes clave: ${await cnt(K, ".ki")} influencers + chart`);
  await vis(K).locator(".ki").nth(1).click(); await settle(1200);
  check((await cnt(K, ".ki.on")) === 1, "Key influencers: selecting another influencer redraws");
  await shot(K, "keyinf");
  const D = await mkv("decomp", { values: [SUM], groups: [CAT, PAIS] });
  check((await cnt(D, ".dcol")) === 1, "Esquema jerárquico: solo la raíz (R141)");
  await vis(D).locator(".dexp").click(); await settle(600);
  check((await cnt(D, ".dcol")) === 2, "Esquema jerárquico: + abre el primer nivel");
  await vis(D).locator(".dcol").nth(1).locator(".dn").first().click(); await settle(300);
  check((await cnt(D, ".dcol")) === 3, "Decomposition tree: clicking a node expands the next level");
  await shot(D, "decomp");
  const N = await mkv("smart", { groups: [CAT], values: [SUM] }, {}, [12, 7]);
  const txt = await vis(N).locator(".smart").innerText();
  check(/total de/.test(txt) && (await cnt(N, ".smart .nv")) >= 5, "Narrativa: generated text with highlighted values (" + txt.slice(0, 60) + "…)");
  const Q = await mkv("qa", { groups: [CAT], values: [SUM] }, {}, [12, 8]);
  await vis(Q).locator("input.qi").fill("top 2 Categoria por Cantidad"); await p.keyboard.press("Enter"); await settle(300);
  check((await cnt(Q, ".qa-a")) === 1 && (await cnt(Q, ".qb i")) === 2, "Preguntas y respuestas: answers 'top 2' with 2 bars");
  await vis(Q).locator(".qs button").first().click(); await settle(300);
  check(/total/.test(await vis(Q).locator(".qa-a").innerText()), "Q&A: suggested question answered");
  const Go = await mkv("goals", { groups: [CAT], values: [MEA("Ventas")], target: [MEA("Costo")] }, {}, [14, 7]);
  check((await cnt(Go, "tbody tr")) >= 2 && (await cnt(Go, ".st")) >= 2, "Goals/Scorecard: rows with status chips");
  await shot(Go, "goals");
}

/* ---- placeholders (honest) ---- */
// rvis/pyvis ya no son marcadores: son visuales funcionales (panel de script; su suite es ui_scriptvis). Aqui solo se comprueba que nacen sin ejecutar nada.
for (const t of ["rvis", "pyvis"]) {
  const id = await mkv(t, {}, {}, [10, 7]);
  await p.locator(".sv-modal button", { hasText: "Cancelar" }).click(); await settle(200); // sale «Habilitar objetos visuales de script» al añadirlo: se cancela
  check((await cnt(id, ".sv")) === 1 && (await cnt(id, ".sv-panel")) === 1, `${t}: visual de script con panel (ya no es un marcador)`);
}
for (const t of ["paginated", "powerapps", "automate"]) {
  const id = await mkv(t, {}, {}, [10, 7]);
  const text = await vis(id).locator(".phv").innerText();
  check((await cnt(id, ".phv")) === 1 && /Binam Data|sin conexi/i.test(text), `${t}: honest placeholder`);
}

/* ---- slicer variants ---- */
{
  await p.evaluate(() => { addPage(); S.page = S.report.pages.length - 1; renderAll(); S.sel = null; S.vtab = "build"; renderViz(); });
  await settle(300);
  await p.locator('#vizpane .vi[data-type="btnslicer"]').click(); await settle(600);
  const st1 = await p.evaluate(() => { const v = visual(S.sel); return [v.type, v.format.slicer.style]; });
  check(st1.join() === "slicer,tiles", "Segmentación de botones creates a tile slicer");
  await p.locator('#vizpane .vi[data-type="inpslicer"]').click(); await settle(300);
  check((await p.evaluate(() => visual(S.sel).format.slicer.style)) === "input", "Segmentación de entrada sets the input style");
}

/* ---- cartesian: new types and analytics ---- */
{
  const PA = await mkv("pctarea", { groups: [MES], series: [CAT], values: [SUM] });
  check((await cnt(PA, "polygon.mk")) >= 2 && /100 %/.test(await vis(PA).locator("svg.vz").innerHTML()), "100 % stacked area renders polygons and a 100 % axis");
  await shot(PA, "pctarea");
  const L = await mkv("line", { groups: [MES], values: [SUM] });
  await fmtSet(L, "a_trend", { show: true });
  check((await cnt(L, ".trendline")) === 1, "Analytics: trend line");
  await fmtSet(L, "a_fc", { show: true, points: 3 });
  check((await cnt(L, ".fcline")) === 1 && (await cnt(L, ".fcband")) === 1, "Analytics: forecast line + confidence band");
  await fmtSet(L, "a_pct", { show: true, p: 75 });
  await fmtSet(L, "a_const", { show: true, value: 50 });
  await fmtSet(L, "a_avg", { show: true });
  await fmtSet(L, "a_anom", { show: true, sens: 1 });
  check((await cnt(L, '.refline[data-ref="a_pct"]')) === 1 && (await cnt(L, '.refline[data-ref="a_const"]')) === 1 && (await cnt(L, '.refline[data-ref="a_avg"]')) === 1, "Analytics: percentile, constant and average lines");
  check((await cnt(L, ".anomaly")) >= 1, "Analytics: anomaly detection marks outliers (" + (await cnt(L, ".anomaly")) + ")");
  await fmtSet(L, "a_err", { show: true, mode: "pct", value: 10 });
  check((await until(L, ".errbar", 3)) >= 3, "Analytics: error bars on line points");
  await fmtSet(L, "zoom", { show: true, from: 0, to: 100 });
  await fmtSet(L, "lines", { markers: "on" }); // como Desktop, la línea no marca puntos salvo que se pida (R131)
  const before = await cnt(L, "circle.pt");
  await fmtSet(L, "zoom", { show: true, from: 20, to: 60 });
  check((await cnt(L, ".zoomsl")) === 1 && (await cnt(L, "circle.pt")) < before, `Zoom slider: window narrows the data (${before} -> ${await cnt(L, "circle.pt")} points)`);
  await shot(L, "line-analytics");
  const C = await mkv("column", { groups: [PAIS], values: [SUM] });
  await fmtSet(C, "a_err", { show: true, mode: "sd" });
  check((await cnt(C, ".errbar")) === 12, "Analytics: error bars on columns (3 lines x 4)");
  const SC = await mkv("stackcol", { groups: [PAIS], series: [CAT], values: [SUM] }, { total: { show: true } });
  check((await cnt(SC, ".totlabel")) === 4, "Total labels on stacked columns");
  await shot(SC, "stackcol-total");
  const SM = await mkv("column", { groups: [PAIS], values: [SUM], smallmult: [CAT] }, { small: { rows: 2, cols: 2 } });
  const panels = await cnt(SM, ".smp"), withBars = await vis(SM).locator(".smp").evaluateAll((a) => a.filter((e) => e.querySelectorAll("rect.mk").length > 0).length);
  check(panels >= 2 && withBars === panels, `Small multiples: ${panels} panels, all with bars`);
  await shot(SM, "smallmult");
  const SMl = await mkv("line", { groups: [MES], values: [SUM], smallmult: [PAIS] }, { small: { rows: 2, cols: 2 } });
  check((await cnt(SMl, ".smp")) === 4 && (await cnt(SMl, ".smp polyline.ln")) >= 4, "Small multiples on a line chart");
  const SX = await mkv("scatter", { groups: [CIU], x: [SUM], y: [MEA("Ventas")] }, { a_sym: { show: true }, a_trend: { show: true } });
  check((await cnt(SX, ".symshade polygon")) === 2 && (await cnt(SX, ".trendline")) === 1, "Scatter: symmetry shading + trend line");
  await shot(SX, "scatter-sym");
  // analytics pane lists the new items
  await on(L);
  await p.evaluate((id) => { S.sel = id; S.vtab = "analytics"; renderViz(); }, L);
  await settle(300);
  const heads = await p.locator("#vizpane .fhead .ft").allInnerTexts();
  check(["Línea constante", "Mínimo", "Máximo", "Promedio", "Mediana", "Línea de percentil", "Línea de tendencia", "Previsión", "Barras de error", "Buscar anomalías"].every((x) => heads.includes(x)), "Analytics pane: " + heads.join(", "));
}

/* ---- table: data bars, sparklines; KPI details ---- */
{
  const T = await mkv("table", { groups: [CAT, PAIS], values: [SUM] }, { tbl: { dataBars: true, spark: true } });
  check((await cnt(T, "td.dbar")) >= 4 && (await cnt(T, "svg.sparkline")) >= 3, `Table: ${await cnt(T, "td.dbar")} data bars, ${await cnt(T, "svg.sparkline")} sparklines`);
  await shot(T, "table-bars");
  const KP = await mkv("kpi", { values: [SUM], groups: [MES], target: [MEA("Costo")] }, { kpi: { trendStyle: "bars" } }, [6, 6]);
  check((await cnt(KP, ".kpi-spark rect")) >= 3 && (await cnt(KP, ".kpi-goal")) === 1, "KPI: bar-style trend + goal");
  await fmtSet(KP, "kpi", { goal: false });
  check((await cnt(KP, ".kpi-goal")) === 0, "KPI: goal hidden by format");
  await fmtSet(KP, "kpi", { goal: true, variance: false });
  check(!/%/.test(await vis(KP).locator(".kpi-goal").innerText()), "KPI: variation % hidden by format");
  const SL = await mkv("slicer", { groups: [CAT] }, { slicer: { search: true, orient: "h", single: true } }, [6, 6]);
  check((await cnt(SL, "input.sl-q")) === 1 && (await cnt(SL, '.sl-items.hz input[type="radio"]')) >= 2, "Slicer: search box, horizontal layout, single selection");
}

check(errors.length === 0, "no console errors" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
