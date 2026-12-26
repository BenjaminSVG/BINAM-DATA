import { createRequire } from "node:module";
import fs from "node:fs";
import assert from "node:assert/strict";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://127.0.0.1:8787"] = process.argv.slice(2);
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  if (process.env.DEV_WEB) {
    await ctx.route(/\/[a-z0-9_]+\.(js|css)$/, (route) => {
      const name = new URL(route.request().url()).pathname.slice(1);
      const path = process.env.DEV_WEB + "/" + name;
      return fs.existsSync(path) ? route.fulfill({ path }) : route.continue();
    });
  }
  const p = await ctx.newPage();
  const errors = [];
  p.on("pageerror", (error) => errors.push(error.message));
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  await p.evaluate(() => ACT.sample());
  await p.waitForSelector(".visual .card-val");

  const bars = await p.evaluate(() => {
    const v = {
      id: "bars", fields: { groups: [{ column: "Categoría" }], values: [{ name: "Ventas" }, { name: "Meta" }] },
      format: { labels: { show: true, position: "outside" } },
    };
    const result = { columns: ["Categoría", "Ventas", "Meta"], rows: [["A", 30, 10], ["B", 20, 20]] };
    const host = h("div", { style: "width:500px;height:300px" });
    document.body.append(host);
    const out = ["stackbar", "bar", "pctbar"].map((type) => {
      host.replaceChildren();
      v.type = type;
      DRAW[type](norm(v), host, result);
      return [...host.querySelectorAll("rect.mk")].map((mark) =>
        ["x", "y", "width", "height"].map((key) => +mark.getAttribute(key)));
    });
    host.remove();
    return out;
  });
  assert.ok(bars.every((marks) => marks.length === 4));
  assert.equal(bars[0][0][1], bars[0][2][1]);
  assert.notEqual(bars[1][0][1], bars[1][2][1]);
  const width = (series, cat) => series[cat][2] + series[cat + 2][2];
  assert.ok(Math.abs(width(bars[2], 0) - width(bars[2], 1)) < 1);
  console.log("PASS barras horizontales apiladas, agrupadas y al 100 %");

  const slicerModes = await p.evaluate(() => {
    const table = { name: "Fechas de prueba", columns: [
      { name: "Fecha", type: "date" }, { name: "Número", type: "number" }, { name: "Texto", type: "text" },
    ] };
    S.model.tables.push(table);
    const fields = (names) => ({ groups: names.map((column) => ({ table: table.name, column })) });
    const draw = (mode, names, rows, extra = {}) => {
      const host = h("div");
      const v = norm({ type: "slicer", fields: fields(names), ...extra, pbi: {
        visualType: "slicer", objects: { data: [{ properties: { mode: { expr: { Literal: { Value: "'" + mode + "'" } } } } }] },
      } });
      DRAW.slicer(v, host, { rows });
      return host;
    };
    const range = (host) => [...host.querySelectorAll(".rbox .rb")].map((input) => input.value);
    try {
      return [
        range(draw("Between", ["Fecha"], [["2026-12-08T13:42:00"], [null], ["2026-12-01T00:30:00"]])),
        range(draw("Between", ["Número"], [[100.1], [null], [2.5], [12.3]])),
        [...draw("Basic", ["Texto"], [["Uno"], ["Dos"]], { _q: "Dos" }).querySelectorAll("label")].map((label) => label.textContent),
        draw("Dropdown", ["Texto", "Número"], [["Uno", 2], ["Dos", 3]], { _open: true }).querySelectorAll(".dd.hier .slh-car").length,
      ];
    } finally {
      S.model.tables.pop();
    }
  });
  assert.deepEqual(slicerModes, [["2026-12-01", "2026-12-08"], ["2.5", "100.1"], ["Dos"], 2]);
  console.log("PASS modos PBIR de lista, desplegable jerárquico e intervalos de fecha y número");

  const actionTargets = await p.evaluate(() => {
    const lit = (value) => ({ expr: { Literal: { Value: "'" + value + "'" } } });
    return [["Bookmark", "bookmark", "Marcador"], ["WebUrl", "webUrl", "https://example.com/"]].map(([type, field, target]) =>
      norm({ type: "button", pbi: { visualType: "actionButton", container: {
        visualLink: [{ properties: { type: lit(type), [field]: lit(target) } }],
      } } }).action);
  });
  assert.deepEqual(actionTargets, [{ type: "bookmark", target: "Marcador" }, { type: "url", target: "https://example.com/" }]);

  const ids = await p.evaluate(() => {
    const lit = (value) => ({ expr: { Literal: { Value: value } } });
    const rgb = (value) => ({ solid: { color: lit("'" + value + "'") } });
    const obj = (properties, id) => ({ properties, ...(id ? { selector: { id } } : {}) });
    addPage();
    const second = page();
    second.name = "Destino";
    const back = addVisual("button");
    back.pbi = { visualType: "actionButton", objects: {
      icon: [obj({ show: lit("true"), shapeType: lit("'back'"), lineColor: rgb("#1E293B"), iconSize: lit("20D") })],
    }, container: { visualLink: [obj({ show: lit("true"), type: lit("'Back'") })] } };
    S.page = 0;
    page().visuals = [];
    const set = (v, x, y, w, ht) => Object.assign(v, { x, y, w, h: ht, format: { title: { show: false } } });
    const nav = addVisual("navigator");
    set(nav, 1, 1, 10, 2);
    nav.pbi = { visualType: "pageNavigator", objects: { fill: [
      obj({ fillColor: rgb("#FFFFFF") }, "default"), obj({ fillColor: rgb("#0891B2") }, "selected"),
    ] } };
    const button = addVisual("button");
    set(button, 1, 4, 3, 2);
    button.pbi = { visualType: "actionButton", objects: { text: [obj({ text: lit("'Siguiente'") })] }, container: {
      visualLink: [obj({ type: lit("'PageNavigation'"), navigationSection: lit("'" + second.id + "'") })],
    } };
    const table = S.model.tables.find((t) => t.columns.some((c) => c.type === "text"));
    const field = { table: table.name, column: table.columns.find((c) => c.type === "text").name };
    const slicer = addVisual("slicer");
    set(slicer, 1, 7, 10, 3);
    slicer.fields.groups = [field];
    slicer.pbi = { visualType: "advancedSlicerVisual" };
    const shape = addVisual("shape");
    set(shape, 2.125, 11.25, 2.375, 2.125);
    shape.pbi = { visualType: "shape", objects: {
      shape: [obj({ tileShape: lit("'rightArrow'") }, "default")],
      fill: [obj({ fillColor: rgb("#0F172A"), transparency: lit("45D") })],
      outline: [obj({ lineColor: rgb("#334155"), weight: lit("2D") })],
    } };
    S.sel = null;
    renderAll();
    return { nav: nav.id, button: button.id, back: back.id, slicer: slicer.id, shape: shape.id };
  });
  const el = (id) => p.locator(`.visual[data-id="${id}"]`);
  const tile = el(ids.slicer).locator(".tile").first();
  await tile.waitFor();
  await tile.evaluate((n) => n.click());
  await el(ids.slicer).locator('.tile[aria-pressed="true"]').first().waitFor();
  assert.equal(await el(ids.nav).locator(".nav-b.on").evaluate((n) => getComputedStyle(n).backgroundColor), "rgb(8, 145, 178)");
  const geom = await el(ids.shape).evaluate((n) => [n.style.width, n.style.height, n.style.left, n.style.top]);
  assert.deepEqual(geom, ["152px", "68px", "136px", "360px"]);
  const outline = el(ids.shape).locator("svg g");
  assert.equal(await outline.getAttribute("stroke-width"), "2");
  assert.equal(await outline.getAttribute("fill"), "rgba(15,23,42,0.55)");
  assert.equal(await el(ids.shape).evaluate((n) => getComputedStyle(n).backgroundColor), "rgba(0, 0, 0, 0)");
  assert.equal(await el(ids.shape).locator("svg").getAttribute("aria-label"), "Flecha derecha");
  console.log("PASS mosaico, estado seleccionado del navegador y forma de tamaño exacto");

  await el(ids.button).locator(".btn-vb").dispatchEvent("click", { ctrlKey: true });
  await el(ids.back).locator(".btn-vb").waitFor();
  await el(ids.back).locator(".btn-vb").dispatchEvent("click", { ctrlKey: true });
  await el(ids.nav).locator(".nav-b.on").waitFor();
  await el(ids.nav).getByRole("button", { name: "Destino", exact: true }).dispatchEvent("click", { ctrlKey: true });
  await el(ids.back).locator(".btn-vb svg").waitFor();
  assert.deepEqual(errors, []);
  console.log("PASS navegación PBIR por botón, Atrás y navegador");
} finally {
  await browser.close();
}
