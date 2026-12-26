// Todos los gráficos con datos: blancos, leyenda con información sobre herramientas, resaltado cruzado, orden, muchas categorías, mapas y desglose.
// Uso: node ui_visuals_all.mjs <url> <carpeta de capturas>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://127.0.0.1:8795", outdir = "."] = process.argv.slice(2);
let failed = 0;
const check = (ok, name, extra = "") => { console.log((ok ? "PASS " : "FAIL ") + name + (ok || extra === "" ? "" : " → " + JSON.stringify(extra))); if (!ok) failed++; };

const REG = ["", "Norte", "Sur", "Este"], CAN = ["Web", "Tienda"], CITY = [["Berlín", 52.52, 13.4], ["Madrid", 40.42, -3.7], ["Roma", 41.9, 12.5]];
const csv = ["Region,Canal,Producto,Ciudad,Lat,Lon,Importe,Margen,Meta"];
for (let i = 0; i < 240; i++) {
  const [c, la, lo] = CITY[i % 3];
  csv.push([REG[(i * 7 + (i >> 3)) % 4], CAN[(i >> 1) % 2], "P" + String(i % 60).padStart(2, "0"), c, la, lo, 10 + ((i * 37) % 91), ((i * 53) % 101) - 60, 40 + (i % 9)].join(","));
}

const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1600, height: 950 } }), errors = [];
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  await page.goto(url);
  await page.waitForFunction(() => typeof S !== "undefined" && !!S.report);
  await page.evaluate(async (text) => {
    await api("POST", "/api/import/csv?name=VT&culture=en-US", text);
    await loadAll();
    let busy = 0; const f = window.fetch;
    window.fetch = (...a) => { busy++; return f(...a).finally(() => setTimeout(() => busy--)); };
    window.settle = async () => { for (let quiet = 0; quiet < 4;) { await new Promise((r) => setTimeout(r, 25)); quiet = busy ? 0 : quiet + 1; } };
    const C = (column) => ({ type: "column", table: "VT", column, name: column }), A = (column, agg = "SUM") => ({ type: "agg", agg, table: "VT", column, name: agg + " " + column });
    window.F = { C, A };
    window.put = async (type, fields, format = {}, box = {}) => {
      const v = norm({ id: "vt" + (window.nv = (window.nv || 0) + 1), type, x: 0, y: 0, w: 9, h: 9, fields, format, ...box });
      S.report.pages[S.page].visuals.push(v); S.cross = null; renderCanvas(); await settle(); return v.id;
    };
    window.fresh = () => { addPage(); S.page = S.report.pages.length - 1; S.sel = S.cross = null; renderAll(); };
    window.el = (id) => document.querySelector(`.visual[data-id="${id}"] .vb`);
    window.tipOf = (e) => { TIP.hide(); e.dispatchEvent(new MouseEvent("mouseenter", { clientX: 5, clientY: 5 })); const t = TIP.el?.textContent || ""; e.dispatchEvent(new MouseEvent("mouseleave")); return t; };
    window.query = (groups, measure = ["SUM", "Importe"]) => api("POST", "/api/query", { groups: groups.map((g) => ["VT", g]), measures: [{ agg: measure[0], table: "VT", column: measure[1] }], filters: [], limit: 0 }).then((r) => r.rows);
  }, csv.join("\n"));

  // 1. todas las filas llegan al dibujo: ni porcentajes ni totales sobre una lista recortada
  const cut = await page.evaluate(async () => {
    fresh(); const out = {};
    for (const t of ["pie", "donut", "funnel", "treemap", "waterfall", "bar", "column"]) {
      const id = await put(t, { groups: [F.C("Producto")], values: [F.A("Importe")] });
      out[t] = el(id).querySelectorAll(".mk[data-cat]").length; S.report.pages[S.page].visuals = [];
    }
    return out;
  });
  for (const [t, n] of Object.entries(cut)) check(n === 60, `${t}: dibuja las 60 categorías`, n);

  // 2. categoría en blanco: rótulo de Desktop y seleccionable
  const blank = await page.evaluate(async () => {
    fresh(); const id = await put("column", { groups: [F.C("Region")], values: [F.A("Importe")] });
    const text = el(id).textContent; el(id).querySelector("rect.mk:not([data-cat])").dispatchEvent(new MouseEvent("click", { bubbles: true })); await settle();
    return { text, cross: S.cross?.values };
  });
  check(blank.text.includes("(En blanco)") && !blank.text.includes("null"), "el valor en blanco se rotula «(En blanco)»");
  check(JSON.stringify(blank.cross) === "[null]", "la categoría en blanco se puede seleccionar", blank.cross);

  // 3. con leyenda, la información sobre herramientas incluye los campos añadidos
  const tips = await page.evaluate(async () => {
    fresh(); const out = {};
    for (const t of ["stackcol", "bar", "pctbar", "line", "ribbon", "treemap", "map"]) {
      const id = await put(t, { groups: [F.C(t === "map" ? "Ciudad" : "Region")], series: [F.C("Canal")], values: [F.A("Importe")], tooltips: [F.A("Meta")] });
      out[t] = tipOf(el(id).querySelector(".band") || el(id).querySelector("rect.mk,circle.mk")); S.report.pages[S.page].visuals = [];
    }
    return out;
  });
  for (const [t, x] of Object.entries(tips)) check(/Meta/.test(x), `${t}: el campo de información aparece con leyenda`, x);

  // 4. resaltado cruzado: la parte resaltada es la proporción real
  const hl = await page.evaluate(async () => {
    const out = {}, all = new Map(await query(["Region"])), web = new Map((await query(["Region", "Canal"])).filter((r) => r[1] === "Web").map((r) => [r[0], r[2]])), want = web.get("Norte") / all.get("Norte");
    for (const t of ["stackbar", "stackcol", "column", "bar", "funnel", "pctcol", "combostack"]) {
      fresh();
      const src = await put("column", { groups: [F.C("Canal")], values: [F.A("Importe")] }, {}, { w: 5 });
      const id = await put(t, { groups: [F.C("Region")], values: [F.A("Importe")], ...(t === "combostack" ? { y2: [F.A("Margen")] } : {}) }, {}, { x: 6 });
      S.cross = { vid: src, page: S.page, table: "VT", column: "Canal", values: ["Web"] }; renderCanvas(); await settle();
      const mk = el(id).querySelector('rect.mk[data-cat="Norte"]'), h = mk?.nextElementSibling, k = ["stackbar", "bar", "funnel"].includes(t) ? "width" : "height";
      out[t] = { got: h?.classList.contains("hl") ? h.getAttribute(k) / mk.getAttribute(k) : null, want };
    }
    for (const t of ["pie", "donut", "treemap", "ribbon", "waterfall"]) {
      fresh();
      const src = await put("column", { groups: [F.C("Canal")], values: [F.A("Importe")] }, {}, { w: 5 }), id = await put(t, { groups: [F.C("Region")], values: [F.A("Importe")] }, {}, { x: 6 });
      S.cross = { vid: src, page: S.page, table: "VT", column: "Canal", values: ["Web"] }; renderCanvas(); await settle();
      out[t] = { n: el(id).querySelectorAll(".hl").length };
    }
    return out;
  });
  for (const [t, x] of Object.entries(hl)) check("n" in x ? x.n >= 4 : x.got != null && Math.abs(x.got - x.want) < 0.01, `${t}: resalta la parte seleccionada`, x);

  // 5. clic en una línea filtra los demás visuales (antes se tomaba por espacio en blanco)
  await page.evaluate(async () => { fresh(); window.lid = await put("line", { groups: [F.C("Region")], values: [F.A("Importe")] }); });
  await page.locator(`.visual[data-id="${await page.evaluate(() => lid)}"] .band[data-cat="Norte"]`).click();
  await page.evaluate(() => settle());
  check((await page.evaluate(() => S.cross?.values?.[0])) === "Norte", "clic en una línea selecciona su categoría");

  // 6. orden por valor con leyenda = por total de la categoría
  const order = await page.evaluate(async () => {
    fresh(); const id = await put("stackcol", { groups: [F.C("Region")], series: [F.C("Canal")], values: [F.A("Importe")] }), v = visual(id), res = {};
    const total = (await query(["Region"])).sort((a, b) => b[1] - a[1]).map((r) => r[0] ?? "(En blanco)");
    for (const desc of [true, false]) { v._o = { col: 1, desc }; redrawVisual(v); await settle(); res[desc] = [...new Set([...el(id).querySelectorAll("rect.mk")].map((e) => [+e.getAttribute("x"), e.dataset.cat ?? "(En blanco)"]).sort((a, b) => a[0] - b[0]).map((x) => x[1]))]; }
    return { total, res };
  });
  check(JSON.stringify(order.res.true) === JSON.stringify(order.total) && JSON.stringify(order.res.false) === JSON.stringify([...order.total].reverse()), "ordenar por valor con leyenda usa el total de cada categoría", order);

  // 7. 100 % con negativos: conserva el signo
  const neg = await page.evaluate(async () => { fresh(); const id = await put("pctcol", { groups: [F.C("Producto")], series: [F.C("Canal")], values: [F.A("Margen")] }); return [...el(id).querySelectorAll("text")].map((t) => t.textContent).filter((t) => /%$/.test(t)); });
  check(neg.some((t) => /^[-−]/.test(t)) && neg.includes("100 %"), "el 100 % coloca los negativos bajo el eje", neg);

  // 8. desglose de la cascada: total, cambios y total siguiente cuadran
  const wf = await page.evaluate(async () => {
    fresh(); const id = await put("waterfall", { groups: [F.C("Region")], values: [F.A("Importe")], breakdown: [F.C("Canal")] });
    const steps = waterfallSteps([["a", 10], ["b", 4]], [["a", "x", 7], ["a", "y", 3], ["b", "x", 1], ["b", "y", 3]]), many = waterfallSteps([["a", 0], ["b", 28]], [1, 2, 3, 4, 5, 6, 7].map((n) => ["b", "i" + n, n]));
    return { bars: el(id).querySelectorAll("rect.mk").length, steps: steps.map((s) => [s.c, s.a, s.b]), many: many.map((s) => [s.c, s.d]) };
  });
  check(wf.bars === 10, "cascada con desglose: 4 totales y 2 cambios entre cada par", wf.bars);
  check(JSON.stringify(wf.steps) === '[["a",0,10],["x",10,4],["b",0,4]]' && JSON.stringify(wf.many.slice(-2)) === '[["Otros",3],["b",28]]', "los cambios del desglose suman la diferencia y el resto va a «Otros»", wf);

  // 9. mapas: leyenda, promedio de coordenadas y nombres de país
  const map = await page.evaluate(async () => {
    fresh(); const id = await put("map", { groups: [F.C("Ciudad")], series: [F.C("Canal")], values: [F.A("Importe")], lat: [F.A("Lat", "AVERAGE")], lon: [F.A("Lon", "AVERAGE")] });
    const e = el(id), v = visual(id), a = { bubbles: e.querySelectorAll("circle.mk").length, slices: e.querySelectorAll(".mpie path").length, legend: e.querySelector(".maplegend")?.textContent, names: e.querySelectorAll(".mname").length };
    v.format = { mapopts: { labels: false }, legend: { show: false } }; redrawVisual(v); await settle();
    const nv = norm({ id: "x", type: "map", fields: {} }); place_field(nv, "lat", { kind: "column", table: "VT", column: "Lat", type: "number" }, 1);
    return { ...a, off: el(id).querySelectorAll(".mname,.maplegend").length, agg: nv.fields.lat[0].agg };
  });
  check(map.bubbles === 3 && map.slices === 6 && map.legend === "TiendaWeb", "mapa con leyenda: una burbuja por ubicación repartida por serie", map);
  check(map.names > 0 && map.off === 0, "«Mostrar etiquetas» y la leyenda del mapa se pueden quitar", map);
  check(map.agg === "AVERAGE", "latitud y longitud nacen como promedio", map.agg);

  // 10. muchas categorías: tamaño mínimo y desplazamiento
  const many = await page.evaluate(async () => {
    fresh(); const b = await put("bar", { groups: [F.C("Producto")], values: [F.A("Importe")] }, {}, { w: 6, h: 8 }), c = await put("column", { groups: [F.C("Producto")], values: [F.A("Importe")] }, {}, { x: 7, w: 6, h: 8 });
    const size = (id, k) => Math.min(...[...el(id).querySelectorAll("rect.mk")].map((e) => +e.getAttribute(k))), x = el(c).querySelector(".xscroll > div");
    return { bar: size(b, "height"), col: size(c, "width"), scroll: x && x.scrollWidth > x.clientWidth };
  });
  check(many.bar >= 14 && many.col >= 14 && many.scroll, "60 categorías siguen legibles con desplazamiento", many);

  // 11. el color de etiqueta elegido llega a las etiquetas de dentro
  const ink = await page.evaluate(async () => { const out = {}; for (const t of ["stackcol", "treemap", "funnel"]) { fresh(); const id = await put(t, { groups: [F.C("Region")], values: [F.A("Importe")] }, { labels: { show: true, color: "#12ab56" } }); out[t] = el(id).innerHTML.includes('fill="#12ab56"'); } return out; });
  for (const [t, ok] of Object.entries(ink)) check(ok, `${t}: respeta el color de etiqueta`);

  // 12. controles que fallaban o no hacían nada
  const ctl = await page.evaluate(async () => {
    fresh();
    const m = await put("matrix", { groups: [F.C("Region")], values: [F.A("Importe")] }, { matrixgrid: { gridVertical: true }, tbl: { dataBars: true } }), out = { err: el(m).querySelector(".err")?.textContent, bars: el(m).querySelectorAll("td.dbar").length };
    const c = await put("card", { values: [F.A("Importe")] }, { numbers: { num: "int", decimals: "3" } }, { pbi: { visualType: "cardVisual" }, x: 10 }), v = visual(c), one = el(c).textContent;
    v.format = {}; redrawVisual(v); await settle(); out.card = one !== el(c).textContent;
    const s = await put("slicer", { groups: [F.C("Region")] }, { slicer: { style: "tiles" } }, { pbi: { visualType: "advancedSlicerVisual" }, x: 10, y: 10 }), sv = visual(s), bg = () => document.querySelector(`.visual[data-id="${s}"]`).style.background;
    out.off = fo(sv, "background", "show"); sv.format.background = { show: true, color: "#12ab56" }; redrawVisual(sv); await settle(); out.bg = bg();
    out.an = ["stackcol", "pctcol", "bar", "line"].map((t) => analyticsSections(t).length);
    return out;
  });
  check(!ctl.err && ctl.bars === 4, "matriz: cuadrícula y barras de datos se aplican", ctl);
  check(ctl.card, "tarjeta: «Formato de datos» cambia el valor");
  check(ctl.off === false && /18, 171, 86/.test(ctl.bg), "segmentador de botones: el fondo nace apagado y se puede activar", ctl);
  check(JSON.stringify(ctl.an) === "[1,1,7,10]", "Analítica solo ofrece lo que cada gráfico dibuja", ctl.an);

  const slicer = await page.evaluate(async () => {
    fresh();
    const id = await put("slicer", { groups: [F.C("Region"), F.C("Canal")] }, { slicer: { style: "dropdown" } }, { h: 2 });
    await put("card", { values: [F.A("Importe")] }, {}, { y: 2 });
    return id;
  });
  const dropdown = page.locator(`.visual[data-id="${slicer}"]`);
  await dropdown.locator(".sl-dd").click();
  await dropdown.locator(".slh-car").last().click();
  const child = dropdown.locator('.slh-row[data-lv="1"] input').last();
  check(await child.evaluate((el) => {
    const r = el.getBoundingClientRect();
    return r.top > el.closest(".visual").getBoundingClientRect().bottom &&
      document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2) === el;
  }), "el segmentador desplegable permite alcanzar un hijo fuera del marco y sobre otro visual");
  await page.screenshot({ path: outdir + "/slicer-dropdown.png" });
  await child.check();
  check(await page.evaluate((id) => slicerFilters(visual(id)).length === 2, slicer), "elegir el hijo del desplegable aplica sus dos niveles");

  await page.screenshot({ path: outdir + "/visuals_all.png" });
  check(errors.length === 0, "sin errores de consola", errors.slice(0, 5));
} finally { await browser.close(); }
console.log(failed ? `${failed} comprobaciones fallidas` : "OK");
process.exit(failed ? 1 : 0);
