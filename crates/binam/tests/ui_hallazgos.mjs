// Regresiones de la revision de codigo del 2026-12-22 (perdida de datos, tipos, confianza y visuales).  node ui_hallazgos.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8805";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch { /* sin almacenamiento */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const same = (got, want, msg) => check(JSON.stringify(got) === JSON.stringify(want), msg + (JSON.stringify(got) === JSON.stringify(want) ? "" : ": " + JSON.stringify(got)));
const ev = (f, a) => p.evaluate(f, a).catch((e) => "ERROR " + String(e).split("\n")[0]);
await p.goto(url + "/"); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model && S.report);

/* ---- 1. Guardar como (.binam) conserva los nombres que empiezan por _ ---- */
const proj = {
  tables: { _Medidas: { columns: [{ name: "x", values: [1] }] }, Ventas: { columns: [{ name: "_id", values: [1, 2] }, { name: "Importe", values: [5, 6] }] } },
  measures: { _Base: { home: "Ventas", expression: "SUM(Ventas[Importe])" }, Total: { home: "Ventas", expression: "[_Base]" } },
  relationships: [], report: { title: "t", pages: [{ id: "p1", name: "P", visuals: [] }] },
};
same(await ev(async (pj) => {
  await openFileText("tienda.binam", JSON.stringify(pj));
  S.report._temporal = 1;
  let sent;
  window.__BINAM_NATIVE__ = { recent: [], call: async (op, a) => { sent = a; return { path: "D:/x/t.binam", written: true }; } };
  window.ipc = { postMessage() {} };
  try { await PBFILE.saveAsNative(); } finally { delete window.__BINAM_NATIVE__; delete window.ipc; }
  const j = JSON.parse(sent.text);
  return [Object.keys(j.tables).sort(), Object.keys(j.measures).sort(), "_temporal" in j.report];
}, proj), [["Ventas", "_Medidas"], ["Total", "_Base"], false], "Guardar como conserva tablas y medidas con _ y descarta solo las claves internas del informe");

/* ---- 2. la deteccion de tipos no altera los decimales con punto ---- */
const detect = (name, columns, rows) => ev(async ([name, columns, rows]) => {
  const lit = (r) => "{" + r.map((x) => JSON.stringify(x)).join(", ") + "}";
  setView("pq");
  await HOME.commit([{ name, m: `let\n    Origen = #table(${lit(columns)}, {${rows.map(lit).join(", ")}})\nin\n    Origen`, detect: false }], true);
  selectQuery(name); await refresh();
  PQ.selCols = []; await A.detect(); await refresh();
  return PQ.err ? String(PQ.err.message || PQ.err) : PQ.run.rows;
}, [name, columns, rows]);
same(await detect("Decimales", ["Ciudad", "Importe"], [["Lima", "12.50"], ["Quito", "1234.5"]]), [["Lima", 12.5], ["Quito", 1234.5]], "texto y decimales con punto: 12.50 sigue siendo 12,5");
check(await ev(() => /type number\}\}, "en-US"\)/.test(PQ.list.find((q) => q.name === "Decimales").m)), "los decimales con punto fijan su cultura: no dependen de la de Windows");
same(await detect("FechaDecimal", ["Fecha", "Importe"], [["31/01/2024", "12.50"], ["01/02/2024", "1234.5"]]), [["2024-01-31", 12.5], ["2024-02-01", 1234.5]], "fecha española y decimales con punto en la misma tabla");

/* ---- 9. el orden dia/mes sale de la cultura del proyecto y es el mismo en toda la columna ---- */
const us = [["12/31/2024"], ["03/05/2024"]];
same(await detect("FechaUS", ["F"], us), us, "mes/día en un proyecto es-ES: queda como texto, sin mezclar criterios");
same(await ev(() => { const old = S.model.meta; S.model.meta = { ...old, culture: "es-ES", sourceQueryCulture: "en-US" }; try { PQ.run = { columns: ["F"], types: ["text"], rows: [["12/31/2024"], ["03/05/2024"]] }; const a = detectType(0); PQ.run.rows = [["31/12/2024"]]; return [a, detectType(0)]; } finally { S.model.meta = old; } }),
  ["type date", "type text"], "consultas en en-US: mes/día es fecha y día/mes queda como texto");

/* ---- 8. abrir un .binam actualiza título y Recientes ---- */
same(await ev(async (pj) => {
  localStorage.removeItem("binam.recent"); GDX.dirty.on = PQ.dirty = false;
  document.querySelector("#projname").value = "";
  await openFileText("tienda_obi.binam", JSON.stringify(pj));
  return [document.querySelector("#projname").value, START.recent().map((x) => x.name)];
}, proj), ["tienda_obi", ["tienda_obi.binam"]], "abrir un .binam pone el nombre del archivo y lo añade a Recientes");

/* ---- 5. abrir otro documento con cambios pregunta antes de reemplazarlo ---- */
let imports = 0;
await p.route("**/api/import_pbip", (r) => { imports++; return r.fulfill({ json: { ok: true, load: {} } }); });
const openDirty = async (button, open) => {
  await ev(() => { GDX.dirty.on = true; });
  const before = imports;
  await ev((src) => { window.__open = Promise.resolve(eval(src)).then(() => "listo"); }, open);
  const asked = await p.waitForSelector("#close-save", { timeout: 3000 }).then(() => true, () => false);
  const early = imports - before;
  if (asked) await p.click(button);
  await ev(() => window.__open);
  return [asked, early, imports - before, await ev(() => GDX.dirty.on)];
};
same(await openDirty("#close-cancel", 'importPbip("C:/otro.pbix")'), [true, 0, 0, true], "abrir un .pbix con cambios pregunta y Cancelar conserva el informe");
same(await openDirty(".mdl-modal .md-h button, .mdl-modal [aria-label='Cerrar']", 'importPbip("C:/otro.pbix")'), [true, 0, 0, true], "cerrar el aviso con ✕ equivale a Cancelar");
same(await openDirty("#close-discard", 'importPbip("C:/otro.pbix")'), [true, 0, 1, false], "No guardar abre el .pbix y el documento nuevo no queda como modificado");
same(await openDirty("#close-cancel", `openFileText("otro.binam", ${JSON.stringify(JSON.stringify(proj))})`), [true, 0, 0, true], "abrir un .binam con cambios también pregunta");
same(await ev(async () => { GDX.dirty.on = true; await openFileText("datos.csv", "a,b\n1,2\n"); return [!!document.querySelector("#close-save"), S.model.tables.some((t) => t.name === "datos")]; }), [false, true], "importar un CSV añade una tabla sin preguntar");
await p.unroute("**/api/import_pbip");

/* ---- 13. actualizar los datos cuenta como cambio ---- */
same(await ev(async () => { GDX.dirty.on = false; await api("POST", "/api/refresh", ""); return GDX.dirty.on; }), true, "actualizar datos marca el informe como modificado");

/* ---- 6. segmentador importado: singleSelect=false acumula sin Ctrl ---- */
const ROWS = Array.from({ length: 12 }, (_, m) => ["R1", "R2", "R3", "R4", "R5"].map((g) => [m + 1, g, 1])).flat();
const demo = {
  tables: { T: { columns: ["Mes", "Region", "Valor"].map((name, i) => ({ name, values: ROWS.map((r) => r[i]) })) } },
  measures: { M: { home: "T", expression: "SUM(T[Valor])" } }, relationships: [], report: { title: "d", pages: [{ id: "p1", name: "P", visuals: [] }] },
};
await ev(async (pj) => { GDX.dirty.on = PQ.dirty = false; await openFileText("demo.binam", JSON.stringify(pj)); setView("report"); document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()); START.hide(); }, demo);
const slicer = async (props) => {
  await ev((props) => {
    page().visuals = [{ id: "s1", type: "slicer", x: 0, y: 0, w: 5, h: 10, fields: { groups: [{ type: "text", table: "T", column: "Region" }] }, format: {}, filters: [], pbi: { visualType: "slicer", objects: { selection: [{ properties: props }] } } }];
    S.cross = null; renderCanvas();
  }, props);
  const item = (t) => p.locator('.visual[data-id="s1"] .slicer label, #canvas .slicer label', { hasText: t }).first();
  await item("R1").waitFor({ timeout: 5000 });
  const got = [];
  for (const [t, box] of [["R1", 0], ["R2", 0], ["R3", 1]]) { await (box ? item(t).locator("input") : item(t)).click(); await p.waitForTimeout(250); got.push(await ev(() => [...(page().visuals[0].selected || [])].sort().join())); }
  return got;
};
const lit = (Value) => ({ expr: { Literal: { Value } } });
same(await slicer({ singleSelect: lit("false") }).catch(String), ["R1", "R1,R2", "R1,R2,R3"], "segmentador con singleSelect=false: cada clic se suma");
same(await slicer({}).catch(String), ["R1", "R2", "R3"], "segmentador por defecto: cada clic reemplaza al anterior");

/* ---- 7. los gráficos con dos dimensiones no se cortan en silencio ---- */
const F = (column) => ({ type: "text", table: "T", column });
const chart = (type, extra) => ev(async ([type, extra]) => {
  page().visuals = [{ id: "c1", type, x: 0, y: 0, w: 19, h: 20, fields: { groups: [{ type: "text", table: "T", column: "Mes" }], values: [{ type: "measure", name: "M", table: "T" }], ...extra }, format: { small: { rows: 2, cols: 3 } }, filters: [] }];
  S.cross = null; renderCanvas(); await new Promise((r) => setTimeout(r, 900));
  const v = page().visuals[0], q = queryFor(v), r = await api("POST", "/api/query", q);
  return [r.rows.length, r.truncated || 0];
}, [type, extra]);
for (const [type, extra] of [["column", { smallmult: [F("Region")] }], ["bar", { smallmult: [F("Region")] }], ["ribbon", { series: [F("Region")] }], ["combo", { smallmult: [F("Region")], y2: [] }]])
  same(await chart(type, extra), [60, 0], `${type}: 12 meses × 5 regiones son 60 filas`);
await chart("column", { smallmult: [F("Region")] });
same(await ev(() => [document.querySelectorAll(".smp").length, document.querySelectorAll(".smp .marks rect").length]), [5, 60], "columnas con múltiplos pequeños: 5 paneles con sus 12 barras");
// muchas combinaciones: se acota lo que se dibuja y se avisa
same(await ev(async () => {
  const real = window.fetch, limits = [];
  window.fetch = async (u, o) => {
    if (!String(u).includes("/api/query")) return real(u, o);
    const q = JSON.parse(o.body); limits.push(q.limit);
    const rows = []; for (let c = 0; c < 4; c++) for (let s = 0; s < (c === 3 ? 1 : 3); s++) rows.push(["C" + c, "S" + s, 1]);
    return new Response(JSON.stringify({ columns: ["Mes", "Region", "M"], rows, truncated: 7 }), { status: 200 });
  };
  try {
    page().visuals = [{ id: "c1", type: "stackcol", x: 0, y: 0, w: 19, h: 20, fields: { groups: [{ type: "text", table: "T", column: "Mes" }], series: [{ type: "text", table: "T", column: "Region" }], values: [{ type: "measure", name: "M", table: "T" }] }, format: {}, filters: [] }];
    renderCanvas(); await new Promise((r) => setTimeout(r, 900));
  } finally { window.fetch = real; }
  return [limits.length > 0 && limits.every((l) => l > 0), document.querySelectorAll("#canvas .marks rect").length, /demasiados valores/i.test(document.querySelector("#canvas").textContent)];
}), [true, 9, true], "eje o leyenda enormes: límite finito, sin categorías a medias y con aviso");

/* ---- 10. encabezados de Excel con años o con una celda vacía ---- */
same(await ev(() => [
  [["Producto", 2023, 2024], ["A", 10, 20]], [["Producto", null, "Total"], ["A", 10, 20]], [["Producto", "Total"], ["A", 1]],
  [["Informe anual", null, null], [null, null, null], ["Producto", 2023, 2024], ["A", 10, 20]], [[1.5, 2.5], [3, 4]], [["Título", null], ["a", "b"], ["c", "d"]],
].map((rows) => { const p = GDX.sheetHeader(rows); return [p.promote, p.skip]; })),
  [[true, 0], [true, 0], [true, 0], [false, 2], [false, 0], [false, 1]], "hojas: se promueven años y celdas vacías sueltas; bajo un título se sugiere la tabla");

/* ---- 11. la ayuda emergente solo omite la categoría si ya sale en su fila ---- */
same(await ev(() => {
  const text = (...a) => { TIP.show({ clientX: 5, clientY: 5 }, ...a); const t = TIP.el.textContent; TIP.hide(); return t; };
  return [text("5", [["Reseñas", "5", "#000"]], false), text("Norte", [["Región", "Norte", "#000", true], ["Ventas", "5"]], false)];
}), ["5Reseñas5", "RegiónNorteVentas5"], "ayuda emergente: categoría «5» con valor 5 conserva el encabezado");

/* ---- 12. estados KPI, líneas propias y barras largas, no solo la muestra ---- */
const table = (type, visualType, graphic) => ev(async ([type, visualType, graphic]) => {
  S.model.meta = { ...S.model.meta, kpiStatus: { E: { measure: "M", graphic } } };
  await api("POST", "/api/measures", { name: "E", home: "T", expression: "IF(MAX(T[Mes]) > 1, 1, -1)" });
  page().visuals = [{ id: "t1", type, x: 0, y: 0, w: 19, h: 20, fields: { groups: [{ type: "text", table: "T", column: "Mes" }], values: [{ type: "measure", name: "E", table: "T" }] }, format: {}, filters: [], ...(visualType ? { pbi: { visualType } } : {}) }];
  S.cross = null; renderCanvas(); await new Promise((r) => setTimeout(r, 700));
  return [...document.querySelectorAll("#canvas tbody tr")].slice(0, 2).map((tr) => tr.querySelector("[role=img]")?.getAttribute("aria-label") || tr.textContent);
}, [type, visualType, graphic]);
for (const [type, vt, graphic] of [["table", "table", "Traffic Light - Single"], ["table", "table", "Shapes"], ["table", "tableEx", "Status Arrow - Ascending"], ["matrix", "pivotTable", "Traffic Light - Single"]])
  same(await table(type, vt, graphic), ["Rojo", "Verde"], `estado KPI «${graphic}» en ${vt}`);
same(await ev(() => [hlOn({ type: "line" }), hlOn({ type: "line", pbi: { visualType: "lineChart" } }), hlOn({ type: "column" })]), [false, false, true], "las líneas filtran, también las creadas en Binam Data");
for (const vt of [null, "clusteredBarChart"])
  same(await ev(async (vt) => {
    const host = h("div", { style: "width:400px;height:200px" }); document.body.append(host);
    const v = norm({ id: "b1", type: "bar", fields: { groups: [{ table: "T", column: "Mes" }], values: [{ type: "measure", name: "M" }] }, format: {}, ...(vt ? { pbi: { visualType: vt } } : {}) });
    DRAW.bar(v, host, { columns: ["Mes", "M"], rows: Array.from({ length: 30 }, (_, i) => ["C" + i, i + 1]) }, S.tick, null);
    const r = Math.min(...[...host.querySelectorAll(".marks rect")].map((x) => +x.getAttribute("height"))), scroll = [...host.querySelectorAll("div")].some((d) => d.style.overflowY === "auto");
    host.remove(); return [r > 8, scroll];
  }, vt), [true, true], `30 barras horizontales en ${vt || "un visual propio"}: alto mínimo y desplazamiento`);

/* ---- 14. barra de fórmulas ---- */
const paste = (el, text) => { const dt = new DataTransfer(); dt.setData("text", text); const e = new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }); el.dispatchEvent(e); return e.defaultPrevented; };
same(await ev((src) => {
  const paste = eval("(" + src + ")"), $q = (s) => document.querySelector(s), state = () => [$q("#fb-name").value, $q("#fb-expr").value];
  const open = (expr) => { fbClose(); fbOpen({ kind: "measure", name: "M1", table: "T", expr }); };
  const out = [];
  open("SUM(T[Valor])"); $q("#fb-expr").select(); out.push(paste($q("#fb-expr"), "Total = SUM(T[Valor])"), state());
  open("SUM(T[Valor])"); $q("#fb-expr").setSelectionRange(3, 3); out.push(paste($q("#fb-expr"), "a = 1"));
  open(""); out.push(paste($q("#fb-expr"), "VAR x = 1 RETURN x"), paste($q("#fb-expr"), "IF(a = 1, 2)"));
  open("SUM(T[Valor])"); const n = $q("#fb-name"); n.value = "M1="; n.dispatchEvent(new Event("input", { bubbles: true })); out.push(state(), document.activeElement.id);
  fbClose(); return out;
}, paste.toString()), [true, ["Total", "SUM(T[Valor])"], false, false, false, ["M1", "SUM(T[Valor])"], "fb-expr"], "pegar «Total = …» en la expresión la separa; escribir = en el nombre no borra la fórmula");

/* ---- 15. etiquetas de ejes ---- */
same(await ev(() => {
  const draw = (decimals) => {
    const host = h("div", { style: "width:500px;height:300px" }); document.body.append(host);
    const v = norm({ id: "c1", type: "combo", fields: { groups: [{ table: "T", column: "Mes" }], values: [{ type: "measure", name: "M" }], y2: [{ type: "measure", name: "N" }] }, pbi: { visualType: "lineClusteredColumnComboChart" }, format: decimals == null ? {} : { yAxis: { decimals }, y2Axis: { decimals } } });
    DRAW.combo(v, host, { columns: ["Mes", "M", "N"], rows: [["a", 1000000, 1000000], ["b", 1010000, 1010000], ["c", 1020000, 1020000]] }, S.tick, null);
    const t = [...host.querySelectorAll("text")].filter((x) => /\d/.test(x.textContent)), side = (f) => t.filter((x) => f(+x.getAttribute("x"))).map((x) => x.textContent);
    host.remove(); return [side((x) => x < 120), side((x) => x > 380)];
  };
  const auto = draw(null), fixed = draw(0);
  return [auto[1].length > 2, new Set(auto[1]).size === auto[1].length, ...fixed.map((a) => a.length > 1 && a.every((x) => !/[.,]\d/.test(x)))];
}), [true, true, true, true], "eje Y secundario sin marcas repetidas y con los decimales que elige el usuario");

check(errors.length === 0, "sin errores de script: " + errors.join(" | ").slice(0, 200));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
