// Renderizado de tarjeta PBIR y formato de contenedor con propiedades guardadas.
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
const check = (ok, message, actual) => {
  console.log(`${ok ? "PASS" : "FAIL"} ${message}`, JSON.stringify(actual));
  if (ok) passed++; else failed++;
};
try {
  const context = await browser.newContext();
  await context.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const page = await context.newPage();
  await page.goto(process.argv[2] || "http://localhost:8787");
  await page.waitForSelector("#menutabs .mt");
  const r = await page.evaluate(async () => {
    const lit = (value) => ({ expr: { Literal: { Value: typeof value === "string" ? "'" + value + "'" : String(value) } } });
    const entry = (props) => [{ properties: Object.fromEntries(Object.entries(props).map(([key, value]) => [key, lit(value)])) }];
    const visual = {
      id: "card-format-example", type: "card", w: 6, h: 4,
      fields: { values: [{ type: "measure", name: "Ventas" }] },
      format: { title: { show: true, text: "Resumen" } },
      pbi: {
        visualType: "cardVisual",
        objects: {
          label: entry({ show: true, text: "Ventas netas", position: "belowValue", fontSize: 9 }),
          calloutValue: entry({ fontSize: 24, fontColor: "#123456", horizontalAlignment: "right" }),
          referenceLabel: entry({ text: "Meta ", value: 100 }),
          image: entry({ show: true, position: "Left", size: 20, imageUrl: "data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22%20viewBox=%220%200%201%201%22%3E%3C/svg%3E" }),
          fillCustom: entry({ fillColor: "#abcdef", transparency: 25 }),
          shapeCustomRectangle: entry({ tileShape: "rectangleRoundedByPixel", rectangleRoundedCurve: 12 }),
          padding: entry({ rightMargin: 9 }),
          divider: entry({ show: true, width: 2, color: "#56789a" })
        },
        container: {
          subTitle: entry({ show: true, text: "Este mes", fontSize: 9 }),
          divider: entry({ show: true, width: 2 }),
          dropShadow: entry({ show: true, preset: "BottomRight", distance: 3, color: "#112233", transparency: 70 }),
          glow: entry({ show: true, color: "#554433", blur: 5 }),
          visualTooltip: entry({ show: false }),
          visualHeader: entry({ show: false }),
          padding: entry({ top: 0, right: 12, bottom: 7, left: 3 }),
          image: entry({ show: true, transparency: 25, enhancedFit: "Fit",
            imageUrl: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" })
        }
      }
    };
    const root = h("div", { class: "visual" }, h("div", { class: "vh" }), h("div", { class: "vb" }));
    Object.assign(root.style, { width: "380px", height: "180px" });
    document.body.append(root);
    styleVisual(root, visual);
    const data = { columns: ["Ventas"], rows: [[85]] };
    const body = $(".vb", root);
    await DRAW.card(visual, body, data, S.tick);
    const wrap = $(".card-wrap", root), val = $(".card-val", root), lab = $(".card-lab", root);
    const style = getComputedStyle(wrap), valueStyle = getComputedStyle(val);
    const result = {
      text: [val.textContent, lab.textContent, $(".pbi-card-reference", root)?.textContent],
      categoryBelow: val.nextElementSibling === lab,
      value: [valueStyle.fontSize, valueStyle.color, valueStyle.textAlign],
      box: [style.backgroundColor, style.borderRadius, style.paddingRight],
      divider: getComputedStyle($(".pbi-card-divider", root)).borderTopWidth,
      image: wrap.firstElementChild?.tagName === "IMG",
      subtitle: $(".pbi-subtitle", root)?.textContent,
      titleDivider: getComputedStyle($(".pbi-title-divider", root)).borderTopWidth,
      shadow: root.style.boxShadow,
      tooltipOff: fo(visual, "tooltip", "show") === false,
      chrome: [root.classList.contains("noicons"), ...["top", "right", "bottom", "left"].map((side) => body.style.getPropertyValue("padding-" + side))],
      containerImage: [$(".pbi-container-image", root)?.style.opacity, $(".pbi-container-image", root)?.style.objectFit]
    };
    visual.pbi.container.visualTooltip = entry({ show: true });
    body.replaceChildren();
    await DRAW.card(visual, body, data, S.tick);
    $(".card-wrap", body).dispatchEvent(new MouseEvent("mouseenter"));
    result.tooltip = $(".vtip")?.textContent;
    TIP.hide();
    const slicer = {
      type: "slicer", pbi: { visualType: "slicer", objects: { header: entry({ show: true, text: "Región", textSize: 9, fontColor: "#123456" }) } }
    };
    const heading = pbiSlicerHeader(slicer, "Zona");
    result.header = [heading.textContent, heading.style.fontSize, heading.style.color];
    const shape = {
      type: "shape", pbi: { visualType: "shape", objects: {
        shape: entry({ tileShape: "ellipse" }),
        fillCustom: entry({ show: true, fillColor: "#abcdef", transparency: 25 })
      } }
    };
    const shapeBody = h("div");
    DRAW.shape(shape, shapeBody);
    result.shapeColor = $("g", shapeBody).getAttribute("fill");
    shape.pbi.objects.fillCustom = entry({ show: true, transparency: 25,
      image: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" });
    DRAW.shape(shape, shapeBody);
    const pattern = $("pattern", shapeBody);
    result.shapeImage = [pattern && $("g", shapeBody).getAttribute("fill") === "url(#" + pattern.id + ")",
      $("pattern image", shapeBody)?.getAttribute("opacity")];
    const chart = {
      type: "line", pbi: { visualType: "lineChart", objects: { smallMultiplesLayout: entry({ layoutType: "custom", rowCount: 1, columnCount: 3 }) } }
    };
    result.grid = [fo(chart, "small", "rows"), fo(chart, "small", "cols")];
    root.remove();
    return result;
  });
  check(r.text.join("|") === "85|Ventas netas|Meta 100" && r.categoryBelow, "valor, categoria debajo y referencia", r.text);
  check(r.value.join("|") === "32px|rgb(18, 52, 86)|right", "llamada a 24 pt alineada a la derecha", r.value);
  check(r.box.join("|") === "rgba(171, 205, 239, 0.75)|12px|9px", "relleno, radio y margen guardados", r.box);
  check(r.divider === "2px" && r.image, "divisor de 2 px e imagen a la izquierda", [r.divider, r.image]);
  check(r.subtitle === "Este mes" && r.titleDivider === "2px", "subtitulo y divisor del titulo", [r.subtitle, r.titleDivider]);
  check(r.shadow.includes("3px 3px 10px") && r.shadow.includes("0px 0px 5px"), "sombra inferior derecha y resplandor", r.shadow);
  check(r.tooltipOff && r.tooltip?.includes("Ventas netas"), "tooltip oculto o mostrado segun configuracion", r.tooltip);
  check(r.header.join("|") === "Región|12px|rgb(18, 52, 86)", "encabezado guardado del segmentador", r.header);
  check(r.grid.join("x") === "1x3", "cuadricula guardada de multiplos pequeños", r.grid);
  check(r.chrome.join("|") === "true|0px|12px|7px|3px", "iconos ocultos y espaciado del contenedor", r.chrome);
  check(r.containerImage.join("|") === "0.75|contain", "transparencia y ajuste de imagen del contenedor", r.containerImage);
  check(r.shapeColor === "rgba(171,205,239,0.75)" && r.shapeImage.join("|") === "true|0.75",
    "relleno de color y de imagen limitado al contorno de la forma", [r.shapeColor, r.shapeImage]);
  const dateCard = await page.evaluate(async () => {
    await api("POST", "/api/project", {
      tables: { T: { columns: [{ name: "N", values: [1] }] } }, relationships: [],
      measures: { FechaTexto: { home: "T", expression: 'FORMAT(DATE(2025,3,9), "yyyy-MM-dd")' } },
    });
    await loadAll();
    const card = addVisual("card");
    card.fields.values.push({ type: "measure", name: "FechaTexto" });
    renderAll();
    return card.id;
  });
  const callout = page.locator(`[data-id="${dateCard}"] .card-val`);
  await callout.waitFor();
  check(await callout.innerText() === "2025-03-09", "la tarjeta conserva el texto devuelto por FORMAT");
  for (const type of ["table", "matrix"]) {
    const id = await page.evaluate((type) => {
      const v = addVisual(type);
      v.fields.groups.push({ table: "T", column: "N" });
      v.fields.values.push({ type: "measure", name: "FechaTexto" });
      renderAll();
      return v.id;
    }, type);
    const celda = page.locator(`[data-id="${id}"] td.num`).first();
    await celda.waitFor();
    check(await celda.innerText() === "2025-03-09", `${type}: la celda conserva el texto devuelto por FORMAT`);
  }
} finally {
  await browser.close();
}
console.log(`${passed} passed, ${failed} failed`);
if (failed) process.exitCode = 1;
