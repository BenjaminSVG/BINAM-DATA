import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage();
  await page.goto(process.argv[2] || "http://localhost:8795");
  await page.waitForFunction(() => !!globalThis.S?.report || typeof drawMatrix === "function");
  const result = await page.evaluate(async () => {
    const literal = (value) => ({ expr: { Literal: { Value: typeof value === "string" ? "'" + value + "'" : String(value) } } });
    const stop = (value, color) => ({ value: literal(value).expr, color: literal(color).expr });
    const gradient = { solid: { color: { expr: { FillRule: { FillRule: { linearGradient3: {
      min: stop(0, "#0000ff"), mid: stop(10, "#ffffff"), max: stop(30, "#ff0000"),
      nullColoringStrategy: { strategy: literal("asZero").expr },
    } } } } } } };
    const props = (obj) => [{ properties: Object.fromEntries(Object.entries(obj).map(([k, v]) => [k, literal(v)])) }];
    const fields = { groups: [{ table: "T", column: "Day" }], series: [{ table: "T", column: "Week" }], values: [{ type: "measure", name: "N" }] };
    const objects = {
      columnHeaders: props({ show: false, columnWidth: 42 }),
      rowHeaders: props({ columnWidth: 50, fontSize: 9 }),
      values: props({ showValues: false, fontSize: 9, valueRowPadding: 0, rowHeight: 26 }),
      subTotals: props({ rowSubtotals: false, columnSubtotals: false }),
      cellElements: [{ selector: { metadata: "T.N" }, properties: { backgroundColor: gradient } }],
    };
    const v = { id: "heat-fixture", type: "matrix", fields, pbi: { visualType: "pivotTable", objects } };
    const shell = h("div", { class: "visual", style: "position:fixed;left:0;top:0;width:320px;height:100px" });
    const body = h("div", { class: "vb" });
    shell.append(body); document.body.append(shell);
    const r = {
      columns: ["Day", "Week", "N"],
      rows: [["Mon", "W1", -4], ["Mon", "W3", 10], ["Fri", "W2", 20], ["Fri", "W3", 41]],
      mtot: { rows: [["Fri", 61], ["Mon", 6]], cols: [["W2", 20], ["W1", -4], ["W3", 51]], grand: [67] },
    };
    await drawMatrix(v, body, r, S.tick);
    const table = body.querySelector("table");
    const cells = [...table.querySelectorAll("td.num")];
    const out = {
      labels: [...table.querySelectorAll("td.mlab")].map((e) => e.textContent),
      colors: cells.map((e) => e.style.backgroundColor),
      blank: cells.every((e) => e.textContent === ""),
      noHeaders: table.tHead.getBoundingClientRect().height === 0,
      noTotals: !table.tFoot && table.rows[1].cells.length === 4,
      dimensions: [cells[0].offsetWidth, cells[0].offsetHeight, getComputedStyle(cells[0]).fontSize],
      fits: body.scrollWidth === body.clientWidth && body.scrollHeight === body.clientHeight,
    };
    shell.style.width = "110px"; shell.style.height = "45px";
    out.scrolls = body.scrollWidth > body.clientWidth && body.scrollHeight > body.clientHeight;
    shell.remove();
    return out;
  });
  const checks = [
    [result.labels.join(",") === "Fri,Mon", "orden de filas del modelo"],
    [JSON.stringify(result.colors) === JSON.stringify(["rgb(255, 128, 128)", "rgb(0, 0, 255)", "rgb(255, 0, 0)", "rgb(0, 0, 255)", "rgb(0, 0, 255)", "rgb(255, 255, 255)"]), "orden de columnas, degradado con centro, vacíos y límites"],
    [result.blank && result.noHeaders && result.noTotals, "valores, cabecera y totales ocultos"],
    [JSON.stringify(result.dimensions) === JSON.stringify([42, 26, "12px"]), "ancho, alto y fuente guardados"],
    [result.fits && result.scrolls, "scroll solo cuando la cuadrícula supera el espacio disponible"],
  ];
  const failed = checks.filter(([ok]) => !ok).length;
  for (const [ok, label] of checks) console.log((ok ? "PASS " : "FAIL ") + label);
  console.log(JSON.stringify(result));
  console.log(checks.length - failed + " passed, " + failed + " failed");
  process.exitCode = Number(failed > 0);
} finally {
  await browser.close();
}
