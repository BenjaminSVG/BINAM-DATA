// Rendering regressions for imported PBIR visual properties. The fixture supplies query rows,
// while the browser runs the actual report renderers against a session-authenticated server.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1680, height: 1050 } });
  await context.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  if (process.env.DEV_WEB) await context.route(/\/[a-z0-9]+\.(js|css)$/, (route) => {
    const file = path.join(process.env.DEV_WEB, new URL(route.request().url()).pathname.slice(1));
    return fs.existsSync(file) ? route.fulfill({ path: file }) : route.continue();
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let tableOrder;
  await page.route("**/api/query", async (route) => {
    const q = route.request().postDataJSON();
    const names = q.measures.map((m) => m.name);
    const groups = q.groups.map((g) => g[1]);
    let rows;
    if (!groups.length) {
      const values = { Ventas: 1924338, Meta: 2020000, Devoluciones: 0.1267, Legado: 1639760000 };
      rows = [names.map((name) => values[name])];
    } else if (groups[0] === "Prioridad") {
      rows = ["Critical", "Not Specified", "Low", "Medium", "High"].map((c, i) => [c, 450000 - i * 30000]);
    } else if (names.includes("Devoluciones")) {
      tableOrder = q.order;
      rows = [["Norte", 1598000, 0.12], ["Sur", 326338, 0.1339]];
      if (q.order?.col === 2 && q.order.desc) rows.reverse();
    } else {
      rows = [["enero", 150000, 175000], ["febrero", 200000, 225000], ["marzo", 250000, 275000]].map((row) => row.slice(0, names.length + 1));
    }
    await route.fulfill({ json: { columns: groups.concat(names), rows } });
  });
  // los importes del caso están medidos con el formato regional en-US de Windows (lo pone el servidor en data-locale)
  await page.route((u) => u.pathname === "/", async (route) => {
    const page_ = await route.fetch();
    await route.fulfill({ response: page_, body: (await page_.text()).replace(/data-locale="[^"]*"/, 'data-locale="en-US"') });
  });
  await page.goto(url);
  await page.waitForSelector("#menutabs .mt");
  await page.evaluate(() => {
    const literal = (value) => ({ expr: { Literal: { Value: typeof value === "string" ? "'" + value + "'" : String(value) } } });
    const solid = (value) => ({ solid: { color: literal(value) } });
    const properties = (properties, selector) => [{ properties, ...(selector ? { selector } : {}) }];
    const field = (name) => ({ type: "measure", name });
    const group = { table: "Datos", column: "Mes" };
    const make = (id, type, pbiType, x, y, w, height, fields, objects, extra = {}) => ({
      id, type, x, y, w, h: height, fields, format: { title: { show: false } },
      pbi: { visualType: pbiType, objects, z: 1 }, ...extra,
    });
    const shape = {
      shape: properties({ tileShape: literal("rectangle") }),
      fill: properties({ show: literal(true), fillColor: solid("#0F172A"), transparency: literal(45) }),
    };
    S.model = { ...S.model, meta: { culture: "en-US", cols: { "Datos[Importe]": { fmt: { s: "$#,##0.00" } } },
      measures: { Ventas: { fmt: { s: "$#,##0" } }, Devoluciones: { fmt: { s: "0.00%" } } } } };
    S.report = { filters: [], themeCustom: { n: "Tema de prueba", c: ["#0891B2", "#94A3B8"], bg: "#FFFFFF" }, pbi: { theme: { mapped: { n: "Tema de prueba" },
      text: JSON.stringify({ textClasses: { label: { fontFace: "Segoe UI" }, title: { fontFace: "Segoe UI Semibold" } }, visualStyles: {
        lineChart: { "*": { labels: [{ show: true, fontFamily: "Arial" }], valueAxis: [{ gridlineStyle: "dotted", gridlineColor: { solid: { color: "#DDEEFF" } } }] } },
        tableEx: { "*": { columnHeaders: [{ backColor: { solid: { color: "#DFE5EB" } } }], values: [{ fontSize: 10 }] } },
      } }),
    } }, pages: [{ id: "fidelity", name: "Portada", filters: [],
      pbi: { width: 1280, height: 720, skipped: [{ x: 0, y: 0, w: 1280, h: 720, z: 0, raw: { visual: { visualType: "shape", objects: shape } } }] },
      bg: { color: "#FFFFFF", img: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7", transp: 0 },
      visuals: [
        make("heading", "textbox", "textbox", 1, 1, 12, 2, {}, { general: properties({ paragraphs: [{ textRuns: [
          { value: "Muestra ", textStyle: { fontFamily: "Segoe UI Semibold", fontSize: "28px", color: "#ffffff" } },
          { value: "B", textStyle: { fontSize: "24px", fontWeight: "bold", color: "#ffffff" } },
        ] }] }) }, { html: "<p>Muestra B</p>", format: { title: { show: false }, background: { show: false }, border: { show: false } } }),
        make("card", "card", "cardVisual", 1, 4, 5, 4, { values: [field("Ventas")] }, {
          value: properties({ fontSize: literal(30), fontColor: solid("#1E293B"), labelDisplayUnits: literal("0") }),
          label: properties({ show: literal(true), text: literal("Ventas totales"), fontSize: literal(12), fontColor: solid("#475569") }),
          accentBar: properties({ show: literal(true), color: solid("#0891B2"), position: literal("Top"), width: literal(4) }),
        }),
        // muestra F guarda cardVisual sin formato y Desktop deja el valor encima de la categoría.
        make("legacy", "card", "cardVisual", 7, 4, 4, 4, { values: [field("Legado")] }, null),
        make("chart", "line", "lineChart", 1, 9, 10, 12, { groups: [group], values: [field("Ventas"), field("Meta")] }, {
          dataPoint: [...properties({ fill: solid("#0891B2") }, { metadata: "Datos.Ventas" }), ...properties({ fill: solid("#94A3B8") }, { metadata: "Datos.Meta" })],
          legend: properties({ show: literal(true), position: literal("TopCenter") }),
          valueAxis: properties({ fontSize: literal(13), labelColor: solid("#334455"), showAxisTitle: literal(true), titleText: literal("Moneda"), labelDisplayUnits: literal("1000") }),
          labels: properties({ fontSize: literal(10), color: solid("#123456"), labelDisplayUnits: literal("1000") }),
        }),
        make("table", "table", "tableEx", 12, 9, 7, 8, { groups: [{ table: "Datos", column: "Región" }], values: [field("Ventas"), field("Devoluciones")] }, {
          columnFormatting: properties({ dataBars: { positiveColor: solid("#F7D8D8"), hideText: literal(false) } }, { metadata: "Datos.Devoluciones" }),
        }),
        make("bars", "bar", "clusteredBarChart", 12, 17, 7, 6, { groups: [group], values: [field("Ventas"), field("Meta")] }, {
          valueAxis: properties({ show: literal(false), showAxisTitle: literal(false), gridlineShow: literal(false) }),
          categoryAxis: properties({ showAxisTitle: literal(false) }),
        }),
      ] }] };
    visual("table").pbi.qextra = { sortDefinition: { sort: [{ field: { Measure: { Expression: { SourceRef: { Entity: "Datos" } }, Property: "Devoluciones" } }, direction: "Descending" }] } };
    renderCanvas();
  });
  const find = (id, sel) => page.locator(`.visual[data-id="${id}"] ${sel}`);
  await find("table", "td.dbar").first().waitFor();
  const card = find("card", ".card-modern");
  assert.deepEqual(await card.locator(":scope > div").allTextContents(), ["Ventas totales", "$1,924,338"]);
  assert.deepEqual(await card.evaluate((el) => {
    const css = getComputedStyle(el);
    return [css.borderTopWidth, css.borderTopColor, css.borderRadius, css.textAlign];
  }), ["4px", "rgb(8, 145, 178)", "8px", "left"]);
  console.log("PASS 3: Ventas totales / $1,924,338, alineación izquierda, radio 8 px, borde superior turquesa");
  assert.deepEqual(await find("legacy", ".card-imported > div").allTextContents(), ["2 mil M", "Legado"]);
  // El visual también contiene SVG de los iconos de cabecera y de exploración.
  const chartSvg = find("chart", "svg.vz");
  const texts = await chartSvg.locator("text").allTextContents();
  assert.ok(texts.includes("$250 mil") && texts.includes("Moneda"), JSON.stringify(texts));
  assert.deepEqual(await page.evaluate(() => [
    PBIFMT.visual(471000000, null, "en-US", "auto"),
    PBIFMT.visual(0.951, "0.0%", "en-US", "auto"),
    PBIFMT.visual(318250, "$#,##0", "en-US", 1000),
    fv(visual("table"), 1409.77, "Total con alias", { table: "Datos", column: "Importe", agg: "SUM" }),
  ]), ["471 mill.", "95.1%", "$318 mil", "$1,409.77"]);
  console.log("PASS 4: 2 mil M / 471 mill. / 95.1% / $318 mil / $250 mil / $1,409.77");
  assert.deepEqual(await find("chart", ".vlegend").evaluate((el) => {
    const css = getComputedStyle(el);
    return [css.justifyContent, css.flexDirection, el.firstElementChild.offsetTop === el.lastElementChild.offsetTop];
  }), ["center", "row", true]);
  const plots = await chartSvg.locator("[stroke]").evaluateAll((els) => els.map((el) => el.getAttribute("stroke")));
  assert.ok(plots.includes("#0891B2") && plots.includes("#94A3B8"), JSON.stringify(plots));
  assert.equal(await chartSvg.locator('text[fill="#334455"][font-size="17"]').count() > 0, true);
  const labels = chartSvg.locator('.labels text[fill="#123456"][font-size="13"]');
  assert.equal(await labels.first().evaluate((el) => getComputedStyle(el).fontFamily), "Arial");
  assert.match(await chartSvg.evaluate((el) => getComputedStyle(el).fontFamily), /Segoe UI/);
  assert.equal(await chartSvg.locator('line[stroke="#DDEEFF"][stroke-dasharray="2 3"]').count() > 0, true);
  const bars = await find("bars", ".marks rect").evaluateAll((nodes) => {
    const points = nodes.map((e) => ["x", "y", "width", "height"].map((k) => Number(e.getAttribute(k)))).sort((a, b) => a[1] - b[1]);
    const right = Math.max(...points.map(([x, , width]) => x + width));
    return { gutter: points[1][1] - points[0][1] - points[0][3], right: Number(nodes[0].ownerSVGElement.getAttribute("width")) - right };
  });
  assert.ok(bars.gutter > 0 && Math.abs(bars.right - 24) < 0.1, JSON.stringify(bars));
  console.log("PASS 5: colores por serie, leyenda centrada, título y estilo de eje, cuadrícula y etiquetas del tema");
  assert.equal(await page.locator(".pgbg + .pgscrim").evaluate((el) => getComputedStyle(el).backgroundColor), "rgba(15, 23, 42, 0.55)");
  console.log("PASS 6: velo de portada sobre la imagen al 55% de opacidad");
  assert.deepEqual(await find("heading", ".tbx span").evaluateAll((els) => els.map((el) => {
    const css = getComputedStyle(el);
    return [css.fontSize, css.fontWeight, css.color];
  })), [["28px", "600", "rgb(255, 255, 255)"], ["24px", "700", "rgb(255, 255, 255)"]]);
  console.log("PASS 7: dos tramos de texto blanco, 28 px seminegrita y 24 px negrita");
  assert.deepEqual(tableOrder, { col: 2, desc: true });
  assert.deepEqual(await find("table", "tbody tr").first().locator("td").allTextContents(), ["Sur", "$326,338", "13.39%"]);
  assert.equal(await find("table", "th[aria-sort=descending]").textContent(), "Devoluciones");
  assert.equal(await find("table", "th").first().evaluate((el) => getComputedStyle(el).backgroundColor), "rgb(223, 229, 235)");
  assert.equal(await find("table", "tfoot td").first().evaluate((el) => getComputedStyle(el).fontWeight), "700");
  assert.equal(await find("table", "table.stripe td.dbar").count(), 2);
  assert.match(await find("table", "td.dbar").first().evaluate((el) => el.style.backgroundImage), /rgb\(247, 216, 216\)/);
  assert.match(await find("table", "tfoot").innerText(), /Total\s+\$1,924,338\s+12\.67%/);
  assert.deepEqual(errors, []);
  fs.mkdirSync(out, { recursive: true });
  await page.locator("#pagebox").screenshot({ path: path.join(out, "fidelity.png") });
  console.log("PASS 12: Devoluciones desc., barras rosas por columna, alternancia y total $1,924,338 / 12.67%");
  assert.equal(await find("table", ".vb").evaluate((el) => getComputedStyle(el).paddingBottom), "0px");
  const visto = await page.evaluate(async () => {
    S.report.pbi.baseTheme = { name: "Fluent2-CY26" };
    const v = { id: "cinco", type: "stackbar", x: 1, y: 1, w: 7, h: 4.5, format: { title: { show: false } }, fields: { groups: [{ table: "Datos", column: "Prioridad" }], values: [{ type: "measure", name: "Ventas" }] },
      pbi: { visualType: "barChart", z: 1, objects: { valueAxis: [{ properties: { show: { expr: { Literal: { Value: "false" } } }, showAxisTitle: { expr: { Literal: { Value: "false" } } } } }] } } };
    S.report.pages[0].visuals = [v];
    renderCanvas();
    await new Promise((r) => setTimeout(r, 1500));
    const et = (x) => fvd(v, x, "Ventas", null, "lab", x);
    return { desplaza: !!document.querySelector('.visual[data-id="cinco"] .vb div[style*="overflow-y:auto"]'), etiquetas: [et(288000), et(450000)] };
  });
  assert.deepEqual(visto, { desplaza: false, etiquetas: ["$288 mil", "$0.45 mill."] });
  console.log("PASS 13: cinco barras sin desplazar, «$288 mil» y «$0.45 mill.», y el total sin relleno por debajo");
  for (const [active, expected] of [["detail", 1], [0, 0], ["second", 1], ["unknown", 0]]) {
    await page.evaluate(async ({ active, expected }) => {
      const load = window.api;
      window.api = (method, url, body) => method === "GET" && url === "/api/report"
        ? Promise.resolve({ title: "Mismo título", filters: [], activePage: active, pages: [
          { id: "cover", name: "Portada", visuals: [], filters: [] },
          { id: "other", name: "Detalle", pbi: { name: active === "detail" ? "detail" : "second" }, visuals: [], filters: [] },
        ] })
        : load(method, url, body);
      S.page = 1 - expected;
      try { await loadAll(); } finally { window.api = load; }
    }, { active, expected });
    assert.equal(await page.evaluate(() => S.page), expected);
  }
  console.log("PASS H4: página guardada aplicada al abrir informes sucesivos, incluso con el mismo título");
} finally {
  await browser.close();
}
