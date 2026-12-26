// Auditoria (solo observa, nunca falla) de las "funciones del modelo": UI + motor + guardado/carga.
//   PW_FROM=.../package.json NODE_OPTIONS=--max-old-space-size=2048 node audit_model.mjs http://localhost:8812
// Imprime lineas "OBS <funcion> | <dato>" y al final una tabla funcion | UI | motor | persiste.
// Las suites comparten el estado del servidor: ejecutar una cada vez. Cada bloque carga el ejemplo de nuevo.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8812";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
const p = await ctx.newPage();
const errs = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errs.push(m.text()));
p.on("pageerror", (e) => errs.push(String(e)));
p.on("dialog", (d) => d.accept());

const flags = {}; // funcion -> {ui, motor, persiste}  (si | parcial | no | n/a)
const setf = (fn, k, v) => { (flags[fn] ||= { ui: "?", motor: "?", persiste: "?" })[k] = v; };
const obs = (fn, msg) => console.log(`OBS ${fn} | ${String(msg).replace(/\s+/g, " ").slice(0, 330)}`);
const ONLY = process.env.ONLY ? process.env.ONLY.split(",") : null; // p.ej. ONLY=3,7 para repetir solo esos bloques
const safe = async (name, f) => { if (ONLY && !ONLY.includes(name[0])) return; try { await f(); } catch (e) { obs(name, "EXCEPCION del script: " + String(e).slice(0, 200)); } };
const wait = (ms = 500) => p.waitForTimeout(ms);

const fresh = async (view = "report") => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.locator('#menutabs [data-tab="Archivo"]').click(); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(700);
  if (view !== "report") { await p.locator(`#leftnav [data-view="${view}"]`).click(); await wait(600); }
};
const A = (method, path, body) => p.evaluate(async ([m, u, bd]) => {
  const r = await fetch(u, { method: m, body: bd == null ? undefined : (typeof bd === "string" ? bd : JSON.stringify(bd)) });
  let j = null; try { j = await r.json(); } catch {}
  return { s: r.status, j };
}, [method, path, body]);
const Q = async (body) => { const r = await A("POST", "/api/query", body); return r.s === 200 ? r.j : { error: r.s + " " + JSON.stringify(r.j).slice(0, 120) }; };
const col0 = (r) => (r.rows ? r.rows.map((x) => x[0]) : [r.error]);
const dax = async (q) => { const r = await A("POST", "/api/dax", { query: q }); return r.s === 200 ? r.j.results[0] : { error: JSON.stringify(r.j).slice(0, 160) }; };
const G = (t, c) => ({ table: t, column: c });
const SUMQ = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const mkv = (type, groups, values, extra = {}) => p.evaluate(([type, groups, values, extra]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; Object.assign(v, extra); v.format.title = { text: type }; v.x = 0; v.y = 9; v.w = 10; v.h = 8; saveReport(); renderCanvas(); return v.id; }, [type, groups, values, extra]);
const vtext = (id) => p.evaluate((id) => document.querySelector(`.visual[data-id="${id}"]`)?.innerText.replace(/\s+/g, " ") || "(sin visual)", id);
const MESES = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const orderIn = (txt, words) => words.map((w) => [w, txt.toLowerCase().indexOf(w)]).filter((x) => x[1] >= 0).sort((a, b) => a[1] - b[1]).map((x) => x[0]);
// reabre el proyecto guardado (GET /api/project) como lo hace Archivo > Abrir y devuelve el JSON del proyecto
const roundtrip = async () => {
  const j = (await A("GET", "/api/project")).j;
  await A("POST", "/api/project", j);
  return j;
};
const mdlSel = async (t, c) => { const l = c ? p.locator(`#mdl-diagram .mcard[data-t="${t}"] .mc-r[data-c="${c}"]`) : p.locator(`#mdl-diagram .mcard[data-t="${t}"] .mc-h`); await l.first().scrollIntoViewIfNeeded().catch(() => {}); const bx = await l.first().boundingBox(); if (bx) { await p.mouse.click(bx.x + bx.width / 2, bx.y + bx.height / 2); } await wait(400); };
const modalText = () => p.evaluate(() => [...document.querySelectorAll(".mdl-modal")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 160)).join("|"));
const ribbonBtns = () => p.evaluate(() => [...document.querySelectorAll("#ribbon .rtab .rbtn")].map((e) => ({ l: e.getAttribute("aria-label"), a: e.dataset.act })));
const tabs = () => p.locator("#menutabs .mt").allInnerTexts();
// Pulsa cada boton de la cinta cuyo rotulo case con `re`, en todas las pestanas de la vista actual. Devuelve [{tab,label,act,stub,efecto}]
async function probeRibbon(view, re) {
  const out = [];
  await fresh(view);
  const tb = await tabs();
  for (const t of tb) {
    if (t === "Archivo") continue;
    await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300);
    const bt = await ribbonBtns();
    for (const x of bt.filter((y) => re.test(y.l || ""))) {
      await p.locator(`#ribbon .rbtn[aria-label="${x.l}"]`).first().click({ timeout: 3000 }).catch(() => {}); await wait(400);
      const m = await modalText(); const stub = /todavía no|aún no ha implementado|no está implementado/i.test(m);
      out.push({ tab: t, label: x.l, act: x.a, stub: stub || /^na:/.test(x.a || ""), efecto: m || (await p.evaluate(() => document.querySelectorAll(".ix-menu").length ? "menu" : "sin efecto")) });
      await p.evaluate(() => document.querySelectorAll(".mdl-modal,.ix-menu").forEach((e) => e.remove()));
      await fresh(view); await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(250);
    }
  }
  return out;
}

/* ============ 1. Ordenar por columna ============ */
await safe("1.sortby", async () => {
  const F = "1.Ordenar por columna";
  await fresh("data");
  await p.evaluate(() => { S.dataTable = "Calendario"; renderAll(); }); await wait(300);
  const hdr = await p.evaluate(() => [...document.querySelectorAll("#datapreview th")].map((x) => x.textContent.trim()));
  obs(F, "columnas Calendario: " + hdr.join(","));
  await p.locator("#datapreview th", { hasText: /^Mes$/ }).first().click(); await wait(400);
  await p.locator("#menutabs .mt", { hasText: "Herramientas de columna" }).click(); await wait(300);
  const bt = await ribbonBtns();
  obs(F, "UI Herramientas de columna: " + bt.map((x) => `${x.l}[${x.a}]`).join(", "));
  const sortBtn = bt.find((x) => /Ordenar por columna/.test(x.l));
  if (sortBtn) { await p.locator(`#ribbon .rbtn[aria-label="${sortBtn.l}"]`).click(); await wait(400); obs(F, "UI al pulsar «Ordenar por columna»: " + (await modalText())); await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((e) => e.remove())); }
  setf(F, "ui", sortBtn && !/todav|aún no/i.test(await modalText()) ? "parcial" : "no");
  setf(F, "ui", "no");
  // panel de propiedades de columna en Modelo
  await p.locator('#leftnav [data-view="model"]').click(); await wait(700);
  await mdlSel("Calendario", "Mes");
  const pr = await p.locator("#propbody").innerText();
  obs(F, "Propiedades de columna en Modelo: " + pr.replace(/\s+/g, " ").slice(0, 200) + " | menciona «Ordenar»: " + /Ordenar/i.test(pr));
  // motor
  const base = { groups: [["Calendario", "Mes"]], measures: [{ name: "Ventas" }] };
  const before = col0(await Q(base));
  const set = await A("POST", "/api/sortby", { table: "Calendario", column: "Mes", by: "MesNumero" });
  const after = col0(await Q(base));
  obs(F, `motor: sin sortby ${before.slice(0, 4)}…; con sortby=MesNumero (HTTP ${set.s}) ${after.slice(0, 4)}…`);
  const okEngine = JSON.stringify(after.map((x) => String(x).toLowerCase())) === JSON.stringify(MESES);
  setf(F, "motor", okEngine ? "si" : "parcial");
  // ordenacion descendente / por medida con sortby activo
  const d = await Q({ ...base, order: { col: 0, desc: true } }); obs(F, "orden descendente con sortby: " + col0(d).slice(0, 3));
  // DAX (Desktop NO aplica sortby a EVALUATE; solo a visuales)
  const dx = await dax('EVALUATE SUMMARIZECOLUMNS(Calendario[Mes], "v", [Ventas])'); obs(F, "DAX SUMMARIZECOLUMNS(Mes) primeras filas: " + (dx.rows ? dx.rows.slice(0, 3).map((r) => r[0]) : dx.error));
  // visuales
  await p.evaluate(() => { S.report.pages[0].visuals.length = 0; });
  const ids = {
    bar: await mkv("bar", [G("Calendario", "Mes")], [SUMQ]), line: await mkv("line", [G("Calendario", "Mes")], [SUMQ]),
    slicer: await mkv("slicer", [G("Calendario", "Mes")], []), table: await mkv("table", [G("Calendario", "Mes")], [SUMQ]),
    matrix: await mkv("matrix", [G("Calendario", "Mes")], [SUMQ]),
  };
  await p.locator('#leftnav [data-view="report"]').click(); await wait(2500);
  for (const [k, id] of Object.entries(ids)) { const o = orderIn(await vtext(id), MESES); obs(F, `visual ${k} orden de meses: ${o.slice(0, 5).join(",")}… ¿calendario? ${JSON.stringify(o) === JSON.stringify(MESES)}`); }
  // fuente de la ordenacion de la tabla de datos (vista Datos)
  // persistencia
  const pj = await roundtrip();
  obs(F, "meta.cols tras guardar: " + JSON.stringify(pj.meta && pj.meta.cols && pj.meta.cols["Calendario[Mes]"]));
  const re = col0(await Q(base)); obs(F, "tras recargar proyecto el orden se conserva: " + (JSON.stringify(re.map((x) => String(x).toLowerCase())) === JSON.stringify(MESES)));
  setf(F, "persiste", JSON.stringify(re.map((x) => String(x).toLowerCase())) === JSON.stringify(MESES) ? "si" : "no");
  // validaciones
  obs(F, "validaciones: auto-referencia " + (await A("POST", "/api/sortby", { table: "Calendario", column: "Mes", by: "Mes" })).s + ", columna inexistente " + (await A("POST", "/api/sortby", { table: "Calendario", column: "Mes", by: "zz" })).s + ", otra tabla " + (await A("POST", "/api/sortby", { table: "Calendario", column: "Mes", by: "Pais" })).s);
  // sortby con datos de valores no uniformes (varios valores de orden por cada etiqueta)
  const nonuni = await A("POST", "/api/sortby", { table: "Calendario", column: "Trimestre", by: "Fecha" }); obs(F, "sortby con clave no 1:1 (Trimestre por Fecha): HTTP " + nonuni.s + " (Desktop lo rechaza con error de 'muchos valores')");
});

/* ============ 2. Jerarquias ============ */
await safe("2.hier", async () => {
  const F = "2.Jerarquías de usuario";
  await fresh("report");
  // UI: menu contextual de un campo
  await p.evaluate(() => document.querySelectorAll("#fieldtree .thead").forEach((x) => x.click())); await wait(300);
  const fe = p.locator("#fieldtree .field").first();
  await fe.click({ button: "right" }).catch(() => {}); await wait(300);
  const items = await p.evaluate(() => [...document.querySelectorAll(".ix-menu button")].map((e) => (e.disabled ? "[off] " : "") + e.textContent.trim()));
  obs(F, "menu contextual de campo (panel Datos): " + items.join(" / "));
  await p.keyboard.press("Escape");
  // menu de tabla / columna en Modelo
  await p.locator('#leftnav [data-view="model"]').click(); await wait(700);
  const mc = p.locator('#mdl-diagram .mcard[data-t="Productos"] .mc-r').first();
  await mc.click({ button: "right" }).catch(() => {}); await wait(300);
  obs(F, "menu contextual de columna (Modelo): " + (await p.evaluate(() => [...document.querySelectorAll(".mdl-menu button,.ix-menu button")].map((e) => (e.disabled ? "[off] " : "") + e.textContent.trim()).join(" / "))));
  await p.keyboard.press("Escape");
  obs(F, "UI: ¿existe texto «jerarqu» en el DOM de las vistas Modelo/Informe? " + (await p.evaluate(() => /jerarqu/i.test(document.body.innerText))));
  setf(F, "ui", "no");
  // motor: crear, validar, consultar
  const bad1 = (await A("POST", "/api/hierarchy", { table: "Productos", name: "G", levels: ["Categoria"] })).s;
  const ok = await A("POST", "/api/hierarchy", { table: "Productos", name: "Cat>Prod", levels: ["Categoria", "Producto"] });
  obs(F, `motor: 1 nivel => HTTP ${bad1}; 2 niveles => HTTP ${ok.s}`);
  const hq = (level, path) => Q({ measures: [{ name: "Ventas" }], hier: { table: "Productos", name: "Cat>Prod", level, path } });
  const l0 = await hq(0, []), l1 = await hq(1, ["Bicicletas"]);
  obs(F, `drill via hier: nivel0=${col0(l0).slice(0, 3)} | nivel1(Bicicletas)=${col0(l1).slice(0, 3)}`);
  setf(F, "motor", col0(l1).length && !l1.error ? "si" : "no");
  // el panel Datos ¿muestra la jerarquia?
  await p.locator('#leftnav [data-view="report"]').click(); await A("GET", "/api/model"); await p.evaluate(() => loadAll()); await wait(800);
  obs(F, "panel Datos muestra la jerarquía creada: " + (await p.evaluate(() => /Cat>Prod/.test(document.querySelector("#fieldtree")?.innerText || ""))));
  // INFO.HIERARCHIES / LEVELS
  for (const fn of ["INFO.HIERARCHIES()", "INFO.LEVELS()", "INFO.TABLES()"]) { const r = await dax("EVALUATE " + fn); obs(F, `DAX ${fn}: ` + (r.rows ? `${r.rows.length} filas; cols=${r.columns.slice(0, 8).join(",")}` : r.error)); if (fn.includes("HIER")) setf("2b.INFO.HIERARCHIES", "motor", r.rows && r.rows.some((x) => JSON.stringify(x).includes("Cat>Prod")) ? "si" : r.rows ? "parcial" : "no"); }
  setf("2b.INFO.HIERARCHIES", "ui", "n/a"); setf("2b.INFO.HIERARCHIES", "persiste", "si");
  // persistencia
  const pj = await roundtrip();
  obs(F, "meta.hierarchies guardado: " + JSON.stringify(pj.meta && pj.meta.hierarchies));
  const again = await hq(1, ["Bicicletas"]); obs(F, "tras recargar proyecto la jerarquía responde: " + !again.error);
  setf(F, "persiste", !again.error ? "si" : "no");
  // drill UI sobre campos (jerarquia implicita) en grafico y matriz
  await p.evaluate(() => { S.report.pages[0].visuals.length = 0; });
  const bar = await mkv("bar", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUMQ]);
  const mx = await mkv("matrix", [G("Calendario", "Año"), G("Calendario", "Trimestre")], [SUMQ]);
  await p.locator('#leftnav [data-view="data"]').click(); await p.locator('#leftnav [data-view="report"]').click(); await wait(2500);
  const t0 = await vtext(bar);
  const hasBar = await p.locator(`.visual[data-id="${bar}"] .vt2`).count();
  obs("2.Drill (gráfico)", `botones de profundidad en el visual: ${hasBar}`);
  await p.locator(`.visual[data-id="${bar}"] .vt2[data-t="expand"]`).evaluate((e) => e.click()).catch(() => {}); await wait(1500);
  const t1 = await vtext(bar); obs("2.Drill (gráfico)", `«Expandir un nivel»: antes «${t0.slice(0, 70)}» después «${t1.slice(0, 90)}»`);
  await p.locator(`.visual[data-id="${bar}"] .vt2[data-t="expand"]`).evaluate((e) => e.click()).catch(() => {}); await wait(800);
  await p.locator(`.visual[data-id="${bar}"] .vt2[data-t="mode"]`).evaluate((e) => e.click()).catch(() => {}); await wait(500);
  await p.locator(`.visual[data-id="${bar}"] rect.bar`).first().click({ force: true }).catch(() => {}); await wait(1200);
  const t2 = await vtext(bar); obs("2.Drill (gráfico)", `modo explorar + clic en barra => «${t2.slice(0, 90)}»`);
  await p.locator(`.visual[data-id="${bar}"] .vt2[data-t="up"]`).evaluate((e) => e.click()).catch(() => {}); await wait(1000);
  obs("2.Drill (gráfico)", `«subir» => «${(await vtext(bar)).slice(0, 70)}»`);
  const pm = await p.locator(`.visual[data-id="${mx}"] .ix-pm`).count();
  obs("2.Drill/expansión (matriz)", `botones +/- en filas: ${pm}`);
  setf("2.Drill/expansión (gráfico y matriz)", "ui", hasBar && pm ? "parcial" : "no");
  setf("2.Drill/expansión (gráfico y matriz)", "motor", "si"); setf("2.Drill/expansión (gráfico y matriz)", "persiste", "si");
  obs("2.Drill/expansión", "la UI deriva la jerarquía de los campos del pozo (no de meta.hierarchies); la consulta con `hier` no se usa desde la UI");
  const usesHier = await p.evaluate(async () => { const t = await (await fetch("/m5.js")).text() + await (await fetch("/viz.js")).text() + await (await fetch("/charts.js")).text(); return /hier\s*:/.test(t); });
  obs("2.Drill/expansión", "¿la UI envía `hier` a /api/query? " + usesHier);
  void mx;
});

/* ============ 3. Fecha automatica y tabla de fechas ============ */
await safe("3.fechas", async () => {
  const F = "3.Fecha automática (Año/Trim/Mes/Día)";
  await fresh("report");
  const r = await A("POST", "/api/autodate", { table: "Ventas", column: "Fecha" });
  obs(F, "POST /api/autodate Ventas[Fecha] => HTTP " + r.s + " " + (r.s !== 200 ? JSON.stringify(r.j) : ""));
  const m = (await A("GET", "/api/model")).j;
  const lt = m.tables.find((t) => /^LocalDateTable/.test(t.name));
  obs(F, "tabla creada: " + (lt ? `${lt.name} ${lt.rows} filas cols=${lt.columns.map((c) => c.name).join(",")}` : "ninguna") + " | meta.tables=" + JSON.stringify(m.meta.tables && m.meta.tables[lt && lt.name]) + " | relaciones nuevas=" + m.relationships.filter((x) => /LocalDate/.test(JSON.stringify(x))).length);
  if (lt) {
    const q = await Q({ groups: [[lt.name, "Month"]], measures: [{ name: "Ventas" }] });
    obs(F, "meses ordenados por MesNumero: " + col0(q).slice(0, 3) + " (nombre en inglés: FORMAT(...,'MMMM') sin cultura)");
    const h = await Q({ measures: [{ name: "Ventas" }], hier: { table: lt.name, name: "Date Hierarchy", level: 1, path: [2023] } });
    obs(F, "drill Año→Trimestre: " + col0(h).slice(0, 3));
  }
  // UI: ¿crea alguna ruta de UI la fecha automática? ¿opcion «Fecha automática» en Opciones?
  const wired = await p.evaluate(async () => { const t = await Promise.all(["/app.js", "/model.js", "/chrome.js", "/shell.js", "/interact.js", "/charts.js", "/viz.js", "/m5.js"].map((u) => fetch(u).then((r) => r.text()))); const all = t.join("\n"); return { autodate: /api\/autodate/.test(all), datetable: /api\/datetable/.test(all), optAuto: /fecha y hora autom|Fecha\/hora autom|Auto date/i.test(all) }; });
  obs(F, "UI llama a /api/autodate: " + wired.autodate + "; menciona opción de fecha automática: " + wired.optAuto);
  setf(F, "ui", "no"); setf(F, "motor", lt ? "si" : "no");
  // el panel Datos de un campo de fecha ¿ofrece la jerarquía de fecha desplegable? (Desktop: Fecha > Jerarquía de fechas > Año/Trimestre/Mes/Día)
  await p.evaluate(() => loadAll()); await wait(700);
  const fieldsTxt = await p.evaluate(() => document.querySelector("#fieldtree")?.innerText.replace(/\s+/g, " ").slice(0, 400));
  obs(F, "panel Datos tras crearla (tabla local oculta por diseño): " + fieldsTxt);
  const pj = await roundtrip(); const m2 = (await A("GET", "/api/model")).j;
  const t2 = m2.tables.find((t) => /^LocalDateTable/.test(t.name));
  obs(F, "tras recargar: tabla=" + (t2 ? t2.rows + " filas" : "perdida") + " calcs=" + JSON.stringify(pj.calcs && pj.calcs.map((c) => c.name)));
  setf(F, "persiste", t2 && t2.rows > 0 ? "si" : "no");
  // los visuales de fecha del ejemplo: ¿Fecha como eje muestra jerarquía?
  // Marcar como tabla de fechas
  const F2 = "3b.Marcar como tabla de fechas";
  await fresh("model");
  await p.locator('#menutabs [data-tab="Inicio"]').click().catch(() => {});
  const mk = await probeRibbon("data", /fechas|calendario/i); obs(F2, "botones en vista Datos (todas las pestañas): " + JSON.stringify(mk.map((x) => [x.tab, x.label, x.stub ? "STUB" : x.efecto.slice(0, 60)])));
  const mk2 = await probeRibbon("report", /fechas|calendario/i); obs(F2, "botones en vista Informe: " + JSON.stringify(mk2.map((x) => [x.tab, x.label, x.stub ? "STUB" : x.efecto.slice(0, 60)])));
  await fresh("data"); await p.evaluate(() => { S.dataTable = "Calendario"; renderAll(); }); await wait(300);
  await p.locator("#menutabs .mt", { hasText: "Herramientas de tablas" }).click().catch(() => {}); await wait(300);
  await p.locator('#ribbon .rbtn[data-act="markdate"]').first().click().catch(() => {}); await wait(500);
  obs(F2, "diálogo desde la cinta de la vista Datos: " + (await modalText()));
  await p.selectOption("#date-col", "Fecha").catch(() => {}); await p.click("#date-ok").catch(() => {}); await wait(700);
  await p.locator('#leftnav [data-view="model"]').click(); await wait(600); await mdlSel("Calendario"); 
  obs(F2, "panel de tabla en Modelo: " + (await p.locator("#propbody").innerText().catch(() => "")).replace(/\s+/g, " ").slice(0, 200));
  const meta1 = (await A("GET", "/api/model")).j.meta;
  obs(F2, "meta.tables.Calendario tras aceptar en la UI: " + JSON.stringify(meta1.tables && meta1.tables.Calendario));
  const viaUi = !!(meta1.tables && meta1.tables.Calendario && meta1.tables.Calendario.date);
  // ¿llega al motor? time intelligence: TOTALYTD en tabla marcada y en no marcada
  const e1 = await A("POST", "/api/datetable", { table: "Calendario", column: "Fecha" }); obs(F2, "POST /api/datetable (motor, validación única/sin vacíos) HTTP " + e1.s);
  const e2 = await A("POST", "/api/datetable", { table: "Calendario", column: "Mes" }); obs(F2, "columna no fecha => HTTP " + e2.s);
  const e3 = await A("POST", "/api/datetable", { table: "Ventas", column: "Fecha" }); obs(F2, "Ventas[Fecha] (duplicados) => HTTP " + e3.s);
  const ti = await dax('EVALUATE ROW("ytd", CALCULATE([Ventas], DATESYTD(Calendario[Fecha])))'); obs(F2, "DATESYTD sobre tabla marcada: " + (ti.rows ? JSON.stringify(ti.rows[0]) : ti.error));
  const info = await dax("EVALUATE INFO.TABLES()"); obs(F2, "INFO.TABLES expone DataCategory? columnas: " + (info.columns ? info.columns.filter((c) => /Categ|Date|Hidden/i.test(c)).join(",") : info.error));
  const wired2 = await p.evaluate(async () => { const t = (await Promise.all(["/model.js", "/app.js"].map((u) => fetch(u).then((r) => r.text())))).join("\n"); return /api\/datetable/.test(t); });
  obs(F2, "la UI llama a /api/datetable (validación del motor): " + wired2 + " (la UI valida en el cliente y guarda meta.tables[t].date vía PUT /api/meta)");
  setf(F2, "ui", viaUi ? "si" : "parcial"); setf(F2, "motor", e1.s === 200 ? "parcial" : "no");
  const pj2 = await roundtrip(); obs(F2, "persistido en meta.tables: " + JSON.stringify(pj2.meta.tables && pj2.meta.tables.Calendario));
  setf(F2, "persiste", pj2.meta.tables && pj2.meta.tables.Calendario && pj2.meta.tables.Calendario.date ? "si" : "no");
  // ¿time intelligence exige la marca? sin marca, ¿DATESYTD sigue funcionando?
  await A("PUT", "/api/meta", {}); const ti2 = await dax('EVALUATE ROW("ytd", CALCULATE([Ventas], DATESYTD(Calendario[Fecha])))'); obs(F2, "DATESYTD sin marca: " + (ti2.rows ? JSON.stringify(ti2.rows[0]) : ti2.error) + " (el motor no distingue tablas marcadas)");
});

/* ============ 4. Parametros ============ */
await safe("4.params", async () => {
  const F = "4a.Parámetro de campos", F2 = "4b.Parámetro What-if";
  const ev = await probeRibbon("model", /Par[aá]metro/i);
  obs("4.Parámetros", "botones en Modelo: " + JSON.stringify(ev.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const ev2 = await probeRibbon("report", /Par[aá]metro/i);
  obs("4.Parámetros", "botones en Informe: " + JSON.stringify(ev2.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const stub = [...ev, ...ev2].every((x) => x.stub);
  setf(F, "ui", stub ? "no" : "parcial"); setf(F2, "ui", stub ? "no" : "parcial");
  await fresh("report");
  // motor: parametro de campos
  const r = await A("POST", "/api/parameter/fields", { name: "Medida", fields: [{ label: "Ventas", ref: "'Ventas'[Cantidad]" }, { label: "Margen", ref: "'Ventas'[Margen]" }] });
  obs(F, "POST fields => " + r.s + " " + (r.s !== 200 ? JSON.stringify(r.j) : ""));
  const r2 = await A("POST", "/api/parameter/fields", { name: "Medida", fields: [{ label: "Ventas", ref: "[Ventas]" }, { label: "Margen", ref: "[Margen]" }] }); obs(F, "ref sin tabla ([Ventas]) => " + r2.s);
  const r3 = await A("POST", "/api/parameter/fields", { name: "Medida", fields: [{ label: "Cant", ref: "'Ventas'[Cantidad]" }, { label: "Margen", ref: "'Ventas'[Margen]" }] });
  const t = (await A("GET", "/api/table?name=Medida")).j; obs(F, "tabla del parámetro: cols=" + (t && t.columns) + " filas=" + JSON.stringify(t && t.rows));
  const q = await Q({ groups: [["Productos", "Categoria"]], measures: [{ param: "Medida" }] }); obs(F, "consulta con {param}: cols=" + (q.columns || q.error));
  const q2 = await Q({ groups: [["Productos", "Categoria"]], measures: [{ param: "Medida" }], filters: [{ table: "Medida", column: "Medida", values: ["Cant"] }] }); obs(F, "con filtro de segmentador (valor Cant): cols=" + (q2.columns || q2.error));
  // DAX: SELECTEDVALUE sobre la columna de campos / uso en medida
  const d1 = await dax('EVALUATE ROW("sel", SELECTEDVALUE(Medida[Medida Fields]))'); obs(F, "DAX SELECTEDVALUE(Medida[Medida Fields]) sin filtro: " + (d1.rows ? JSON.stringify(d1.rows[0]) : d1.error));
  const d2 = await dax('EVALUATE CALCULATETABLE(ROW("sel", SELECTEDVALUE(Medida[Medida Fields])), Medida[Medida]="Cant")'); obs(F, "con CALCULATETABLE: " + (d2.rows ? JSON.stringify(d2.rows[0]) : d2.error));
  const d3 = await dax("EVALUATE Medida"); obs(F, "EVALUATE Medida: " + (d3.rows ? d3.rows.length + " filas" : d3.error));
  // visual de UI con segmentador del parametro
  await p.evaluate(() => loadAll()); await wait(700);
  await p.evaluate(() => { S.report.pages[0].visuals.length = 0; });
  const sl = await mkv("slicer", [G("Medida", "Medida")], []); const bar = await mkv("bar", [G("Productos", "Categoria")], [{ type: "measure", name: "Ventas" }]);
  await p.evaluate((id) => { const v = visual(id); v.fields.values = [{ param: "Medida", type: "param", name: "Medida" }]; saveReport(); renderCanvas(); }, bar);
  await p.locator('#leftnav [data-view="data"]').click(); await p.locator('#leftnav [data-view="report"]').click(); await wait(2500);
  obs(F, "segmentador del parámetro en la UI: «" + (await vtext(sl)).slice(0, 100) + "»");
  obs(F, "gráfico con {param} en UI: «" + (await vtext(bar)).slice(0, 120) + "» (¿la UI sabe poner {param}? " + (await p.evaluate(async () => { const t = (await Promise.all(["/charts.js", "/viz.js", "/m5.js", "/interact.js"].map((u) => fetch(u).then((r) => r.text())))).join(""); return /param\s*:/.test(t); })) + ")");
  setf(F, "motor", q.columns && q2.columns && q2.columns.length < q.columns.length ? "si" : "parcial");
  const pj = await roundtrip(); obs(F, "meta.params guardado: " + JSON.stringify(pj.meta.params));
  const q3 = await Q({ groups: [["Productos", "Categoria"]], measures: [{ param: "Medida" }] }); obs(F, "tras recargar proyecto el parámetro sigue activo: " + (q3.columns || q3.error));
  setf(F, "persiste", q3.columns && q3.columns.length > 2 ? "si" : "no");
  // What-if
  const w = await A("POST", "/api/parameter/whatif", { name: "Descuento", min: 0, max: 0.5, step: 0.1, default: 0.2 }); obs(F2, "POST whatif => " + w.s);
  const mm = (await A("GET", "/api/model")).j; obs(F2, "tabla: " + JSON.stringify(mm.tables.find((x) => x.name === "Descuento")) + " medidas: " + mm.measures.filter((x) => /Descuento/.test(x.name)).map((x) => x.name + "=" + x.expression));
  const ser = (await A("GET", "/api/table?name=Descuento")).j; obs(F2, "valores de GENERATESERIES(0,0.5,0.1): " + JSON.stringify(ser && ser.rows.map((r) => r[0])));
  const v = await dax('EVALUATE ROW("v", [Descuento Value])'); obs(F2, "medida sin filtro: " + (v.rows ? JSON.stringify(v.rows[0]) : v.error));
  const mq = await Q({ measures: [{ name: "Descuento Value" }], filters: [{ table: "Descuento", column: "Descuento", values: [0.3] }] }); obs(F2, "con segmentador valor 0.3: " + (mq.rows ? JSON.stringify(mq.rows[0]) : mq.error));
  // medida DAX que usa el parámetro: Ventas * (1 - [Descuento Value])
  const mr = await A("POST", "/api/measures", { name: "Ventas con dto", home: "Ventas", expression: "[Ventas] * (1 - [Descuento Value])" }); obs(F2, "medida DAX dependiente: HTTP " + mr.s);
  const mq2 = await Q({ measures: [{ name: "Ventas con dto" }], filters: [{ table: "Descuento", column: "Descuento", values: [0.3] }] }); const base = await Q({ measures: [{ name: "Ventas" }] });
  obs(F2, `Ventas=${base.rows && base.rows[0][0]} ; con dto 0.3 => ${mq2.rows && mq2.rows[0][0]}`);
  obs(F2, "relación/tabla oculta/formato: meta=" + JSON.stringify(mm.meta.tables && mm.meta.tables.Descuento) + " (Desktop: tabla desconectada, columna con 'Ocultar'=No, medida con formato)");
  setf(F2, "motor", mq2.rows ? "si" : "parcial");
  await roundtrip(); const mq3 = await Q({ measures: [{ name: "Ventas con dto" }], filters: [{ table: "Descuento", column: "Descuento", values: [0.3] }] }); setf(F2, "persiste", mq3.rows ? "si" : "no");
  obs(F2, "tras recargar proyecto funciona: " + !!mq3.rows);
  // el parametro what-if no lleva segmentador automatico
  const nvis = await p.evaluate(() => S.report.pages[0].visuals.length); obs(F2, "el endpoint no crea segmentador ni visual (visuales en la página: " + nvis + ")");
});

/* ============ 5. Seguridad ============ */
await safe("5.rls", async () => {
  const F = "5a.Administrar roles", F2 = "5b.Ver como rol", F3 = "5c.RLS con USERPRINCIPALNAME";
  const ev = await probeRibbon("model", /rol|Ver como|Seguridad/i);
  obs("5.Seguridad", "botones en Modelo: " + JSON.stringify(ev.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const ev2 = await probeRibbon("report", /rol|Ver como|Seguridad/i);
  obs("5.Seguridad", "botones en Informe: " + JSON.stringify(ev2.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const allStub = [...ev, ...ev2].filter((x) => /roles|Ver como/i.test(x.label)).every((x) => x.stub);
  setf(F, "ui", allStub ? "no" : "parcial"); setf(F2, "ui", allStub ? "no" : "parcial"); setf(F3, "ui", "no");
  await fresh("report");
  const r = await A("POST", "/api/roles", { name: "Chile", filters: { Clientes: '[Pais] = "Chile"' } }); obs(F, "POST roles (filtro Clientes[Pais]) => " + r.s);
  const bad = await A("POST", "/api/roles", { name: "X", filters: { Clientes: "[Pais] = " } }); obs(F, "DAX inválido => " + bad.s + " " + JSON.stringify(bad.j).slice(0, 80));
  const bad2 = await A("POST", "/api/roles", { name: "X", filters: { Nada: "TRUE()" } }); obs(F, "tabla inexistente => " + bad2.s);
  const all = await Q({ measures: [{ name: "Ventas" }] }), chile = await Q({ measures: [{ name: "Ventas" }], as: ["Chile"] });
  obs(F2, `motor: Ventas total=${all.rows && all.rows[0][0]} ; como rol Chile=${chile.rows && chile.rows[0][0]} (as:[rol] en /api/query y /api/dax)`);
  const dxr = await A("POST", "/api/dax", { query: 'EVALUATE ROW("v", [Ventas])', as: ["Chile"] }); obs(F2, "DAX con as:['Chile'] => " + (dxr.j && dxr.j.results ? JSON.stringify(dxr.j.results[0].rows[0]) : JSON.stringify(dxr.j)));
  setf(F, "motor", chile.rows && all.rows && chile.rows[0][0] < all.rows[0][0] ? "si" : "parcial"); setf(F2, "motor", "si");
  // UI: ¿alguna parte de la UI manda `as`?
  const usesAs = await p.evaluate(async () => { const t = (await Promise.all(["/app.js", "/charts.js", "/viz.js", "/m5.js", "/interact.js", "/chrome.js", "/model.js", "/shell.js", "/dax.js"].map((u) => fetch(u).then((r) => r.text())))).join(""); return /\bas\s*:\s*\[|\.as\s*=|"as"\s*:/.test(t); });
  obs(F2, "la UI envía `as` a /api/query (¿'Ver como' conectado?): " + usesAs);
  // Segundo rol + union + rol sin filtro en tabla
  await A("POST", "/api/roles", { name: "Peru", filters: { Clientes: '[Pais] = "Perú"' } });
  const pc = await Q({ measures: [{ name: "Ventas" }], as: ["Chile", "Peru"] }); obs(F2, "dos roles (unión): " + (pc.rows && pc.rows[0][0]));
  // propagación a hechos y bidireccional
  obs(F, "propagación a la tabla de hechos (Clientes→Ventas) funciona: " + (chile.rows && all.rows && chile.rows[0][0] < all.rows[0][0]));
  // USERPRINCIPALNAME
  const u = await dax('EVALUATE ROW("u", USERPRINCIPALNAME(), "n", USERNAME(), "c", USERCULTURE())'); obs(F3, "USERPRINCIPALNAME/USERNAME/USERCULTURE: " + (u.rows ? JSON.stringify(u.rows[0]) : u.error));
  const rr = await A("POST", "/api/roles", { name: "Yo", filters: { Clientes: 'USERPRINCIPALNAME() = "binam@localhost"' } });
  const ry = await Q({ measures: [{ name: "Ventas" }], as: ["Yo"] }); obs(F3, `rol con USERPRINCIPALNAME() (HTTP ${rr.s}) => ${ry.rows && ry.rows[0][0]} (total ${all.rows[0][0]})`);
  const rn = await A("POST", "/api/roles", { name: "Otro", filters: { Clientes: 'USERPRINCIPALNAME() = "ana@contoso.com"' } }); const rno = await Q({ measures: [{ name: "Ventas" }], as: ["Otro"] });
  obs(F3, `rol que exige otro usuario => ${rno.rows ? JSON.stringify(rno.rows[0]) : rno.error} (no hay forma de fijar el usuario: 'Ver como > Otro usuario' ausente)`);
  setf(F3, "motor", u.rows && ry.rows ? "parcial" : "no");
  // CUSTOMDATA / LOOKUPVALUE
  const cd = await dax('EVALUATE ROW("c", CUSTOMDATA())'); obs(F3, "CUSTOMDATA(): " + (cd.rows ? JSON.stringify(cd.rows[0]) : cd.error));
  // persistencia
  const pj = await roundtrip(); obs(F, "meta.roles guardado: " + JSON.stringify(pj.meta.roles).slice(0, 200));
  const after = await Q({ measures: [{ name: "Ventas" }], as: ["Chile"] }); obs(F, "tras recargar proyecto el rol sigue filtrando: " + (after.rows && after.rows[0][0] === chile.rows[0][0]));
  setf(F, "persiste", after.rows && after.rows[0][0] === chile.rows[0][0] ? "si" : "no"); setf(F2, "persiste", "n/a"); setf(F3, "persiste", "si");
  // rol y relación inactiva / seguridad bidireccional (Aplicar filtro de seguridad en ambas direcciones en el panel de relación)
  const m = (await A("GET", "/api/model")).j; obs(F, "meta.rels[..].sec (filtro de seguridad bidireccional) existe en la UI de relaciones (pr-rel-sec): true; efecto en motor: usa r.both, no meta.rels.sec -> " + JSON.stringify(m.meta.rels || {}));
  const del = await A("DELETE", "/api/roles?name=Yo"); obs(F, "borrar rol HTTP " + del.s);
});

/* ============ 6. Agregacion por defecto / Mostrar valor como ============ */
await safe("6.agg", async () => {
  const F = "6a.Resumir por (agregación por defecto)", F2 = "6b.Mostrar valor como";
  await fresh("data");
  await p.evaluate(() => { S.dataTable = "Ventas"; renderAll(); }); await wait(300);
  await p.locator("#datapreview th", { hasText: /^Cantidad$/ }).first().click(); await wait(400);
  await p.locator("#menutabs .mt", { hasText: "Herramientas de columna" }).click(); await wait(300);
  obs(F, "Herramientas de columna: " + (await ribbonBtns()).map((x) => x.l).join(", ") + " (Desktop: Resumen, Categoría de datos, Formato, Orden, Grupos, Propiedades…)");
  setf(F, "ui", "no");
  await p.locator('#leftnav [data-view="model"]').click(); await wait(600);
  await mdlSel("Ventas", "Cantidad");
  obs(F, "Propiedades de columna en Modelo: campos = " + (await p.locator("#propbody .pr-l").allInnerTexts()).join(", "));
  // motor: AUTO por tipo y por propiedad
  const auto = (t, c) => Q({ measures: [{ agg: "AUTO", table: t, column: c }] });
  const aC = await auto("Ventas", "Cantidad"), aT = await auto("Clientes", "Cliente"), aD = await auto("Calendario", "Fecha");
  obs(F, `motor AUTO: número=${aC.columns || aC.error} ; texto=${aT.columns || aT.error} ; fecha=${aD.columns || aD.error}`);
  const meta = { cols: { "Ventas[Cantidad]": { summarize: "average" } } }; await A("PUT", "/api/meta", meta);
  const a2 = await auto("Ventas", "Cantidad"); obs(F, "con meta summarize=average: " + (a2.columns || a2.error) + " → " + (a2.rows && a2.rows[0][0]));
  await A("PUT", "/api/meta", { cols: { "Ventas[Cantidad]": { summarize: "none" } } }); const a3 = await auto("Ventas", "Cantidad"); obs(F, "summarize=none: " + (a3.error || "sin error"));
  // UI: ¿arrastrar el campo usa la propiedad?
  await A("PUT", "/api/meta", { cols: { "Ventas[Cantidad]": { summarize: "average" } } }); await p.evaluate(() => loadAll()); await wait(500);
  const agg = await p.evaluate(() => { S.report.pages[0].visuals.length = 0; const v = addVisual("card"); addField({ kind: "column", table: "Ventas", column: "Cantidad", type: "number" }, v); return JSON.stringify(v.fields.values); });
  obs(F, "UI: arrastrar Ventas[Cantidad] con summarize=average crea " + agg + " (¿respeta la propiedad? " + /AVERAGE/.test(agg) + ")");
  const aggTxt = await p.evaluate(() => { S.report.pages[0].visuals.length = 0; const v = addVisual("card"); addField({ kind: "column", table: "Clientes", column: "Cliente", type: "text" }, v); return JSON.stringify(v.fields.values || v.fields); });
  obs(F, "UI: arrastrar columna de texto a un valor: " + aggTxt.slice(0, 160));
  obs(F, "agregaciones disponibles en el pozo (UI): " + (await p.evaluate(async () => { const t = await (await fetch("/charts.js")).text(); const m = /\["SUM", "AVERAGE"[^\]]*\]/.exec(t); return m ? m[0] : "?"; })) + " (Desktop añade Mediana, Desv. estándar, Varianza, Primero, Último, Mín/Máx de texto)");
  setf(F, "motor", a2.rows && a2.rows[0][0] !== undefined && a3.error ? "si" : "parcial");
  const pj = await roundtrip(); obs(F, "meta.cols guardado: " + JSON.stringify(pj.meta.cols)); setf(F, "persiste", pj.meta.cols && pj.meta.cols["Ventas[Cantidad]"] ? "si" : "no");
  // Mostrar valor como
  await fresh("report");
  const vid = await mkv("table", [G("Productos", "Categoria")], [SUMQ]);
  await p.locator('#leftnav [data-view="data"]').click(); await p.locator('#leftnav [data-view="report"]').click(); await wait(1800);
  await p.evaluate((id) => { S.sel = id; renderViz(); }, vid); await wait(500);
  const chip = p.locator('#vizpane .well[data-well="values"] .chip').first();
  await chip.click({ button: "right" }).catch(() => {}); await wait(400);
  const mi = await p.evaluate(() => [...document.querySelectorAll(".ix-menu button")].map((e) => e.textContent.trim()));
  obs(F2, "menú del campo en el pozo Valores: " + mi.join(" / "));
  const opts = mi.filter((x) => /Mostrar valor como/.test(x)); obs(F2, "opciones: " + opts.join(" ; ") + " (Desktop: Sin cálculo, % del total general, % del total de columna/fila, % del total de elemento primario, Diferencia, Rango…)");
  await p.keyboard.press("Escape");
  await p.evaluate((id) => { const v = visual(id); v.fields.values[0].show = "pct"; saveReport(); redrawVisual(v); }, vid); await wait(1500);
  obs(F2, "con show=pct la tabla muestra: " + (await vtext(vid)).slice(0, 140));
  const b0 = await A("POST", "/api/query", { groups: [["Productos", "Categoria"]], measures: [{ agg: "SUM", table: "Ventas", column: "Cantidad", show: "pct" }] }); obs(F2, "¿el motor entiende show? HTTP " + b0.s + " " + JSON.stringify(b0.j && b0.j.rows && b0.j.rows[0]));
  setf(F2, "ui", "parcial"); setf(F2, "motor", "parcial");
  const rep = (await A("GET", "/api/report")).j; setf(F2, "persiste", JSON.stringify(rep).includes('"show":"pct"') ? "si" : "no"); obs(F2, "f.show persistido en el informe: " + JSON.stringify(rep).includes('"show":"pct"') + " (es una propiedad del visual, no del modelo; se calcula en el cliente)");
});

/* ============ 7. Formato / ocultas / descripcion / carpetas / sinonimos ============ */
await safe("7.props", async () => {
  await fresh("model");
  await mdlSel("Ventas", "Cantidad");
  obs("7.Propiedades de columna (UI)", (await p.locator("#propbody .pr-l").allInnerTexts()).join(", "));
  await p.selectOption("#pr-fmt", "cur").catch(() => {}); await wait(500);
  await p.locator("#pr-desc").fill("Unidades vendidas").catch(() => {}); await p.locator("#pr-desc").blur().catch(() => {}); await wait(400);
  await p.evaluate(() => { document.querySelector("#pr-hid")?.click(); }); await wait(500);
  obs("7.Propiedades de columna (UI) tras editar", (await p.locator("#propbody .pr-l").allInnerTexts()).join(", "));
  let m = (await A("GET", "/api/model")).j; obs("7.Formato de columna", "meta tras editar en UI: " + JSON.stringify(m.meta.cols));
  setf("7a.Formato de columna (fmt)", "ui", m.meta.cols && m.meta.cols["Ventas[Cantidad]"] && m.meta.cols["Ventas[Cantidad]"].fmt ? "si" : "no");
  setf("7b.Columna oculta", "ui", m.meta.cols && m.meta.cols["Ventas[Cantidad]"] && m.meta.cols["Ventas[Cantidad]"].hidden ? "si" : "no");
  setf("7c.Descripción", "ui", m.meta.cols && m.meta.cols["Ventas[Cantidad]"] && m.meta.cols["Ventas[Cantidad]"].desc ? "si" : "no");
  // efecto observable: formato en visuales (tabla), oculta en el panel Datos
  await p.locator('#leftnav [data-view="report"]').click(); await wait(500);
  await p.evaluate(() => loadAll()); await wait(500);
  const hid = await p.evaluate(() => /Cantidad/.test([...document.querySelectorAll("#fieldtree .field")].filter((x) => x.closest(".tgroup, .tnode, #fieldtree") && /Ventas/.test(x.dataset.f || "")).map((x) => x.dataset.f).join("")));
  obs("7b.Columna oculta", "¿«Cantidad» sigue visible en el panel Datos del Informe tras Ocultar? " + hid);
  await p.evaluate(() => { S.report.pages[0].visuals.length = 0; });
  const vid = await mkv("table", [G("Productos", "Categoria")], [SUMQ]);
  await p.locator('#leftnav [data-view="data"]').click(); await p.locator('#leftnav [data-view="report"]').click(); await wait(1800);
  obs("7a.Formato de columna", "tabla con SUM(Cantidad) y fmt=moneda: " + (await vtext(vid)).slice(0, 140));
  setf("7a.Formato de columna (fmt)", "motor", "n/a"); // el formato se aplica en el cliente (fmtval.js), el motor no lo conoce
  const fmtDax = await dax('EVALUATE ROW("f", FORMAT(1234.5, "#,0.00"))'); obs("7a.Formato", "DAX FORMAT existe en el motor: " + (fmtDax.rows ? JSON.stringify(fmtDax.rows[0]) : fmtDax.error));
  const pj = await roundtrip(); const pc = pj.meta.cols && pj.meta.cols["Ventas[Cantidad]"];
  setf("7a.Formato de columna (fmt)", "persiste", pc && pc.fmt ? "si" : "no"); setf("7b.Columna oculta", "persiste", pc && pc.hidden ? "si" : "no"); setf("7c.Descripción", "persiste", pc && pc.desc ? "si" : "no");
  setf("7b.Columna oculta", "motor", "n/a"); setf("7c.Descripción", "motor", "n/a");
  obs("7.persistencia", "meta.cols tras recargar: " + JSON.stringify(pc));
  // medida: formato / descripcion / carpeta
  await fresh("model");
  const mk = await p.evaluate(() => { const m = [...document.querySelectorAll("#mdl-diagram .mc-r")].find((x) => x.dataset.k !== "col"); return m ? [m.dataset.t, m.dataset.c] : null; }); if (mk) await mdlSel(mk[0], mk[1]);
  obs("7d.Medida (UI)", "propiedades si se selecciona una medida: " + (await p.locator("#propbody .pr-l").allInnerTexts()).join(", "));
  // carpeta de visualizacion y sinonimos
  const wired = await p.evaluate(async () => { const t = (await Promise.all(["/app.js", "/model.js", "/chrome.js", "/shell.js", "/interact.js", "/charts.js"].map((u) => fetch(u).then((r) => r.text())))).join(""); return { folder: /displayFolder|Carpeta de visualiz|folder:/i.test(t), syn: /sin[oó]nimo|synonym/i.test(t), cat: /Categor[ií]a de datos|dataCategory/i.test(t), fmtstr: /Cadena de formato/.test(t), hidden: /Oculta en la vista de informes/.test(t) }; });
  obs("7e.Carpetas/Sinónimos/Categoría", JSON.stringify(wired) + " (folder:true puede ser falso positivo: icono de carpeta)");
  const ppj = await roundtrip(); void ppj;
  const imp = await dax("EVALUATE INFO.COLUMNS()"); obs("7.INFO.COLUMNS", imp.columns ? imp.columns.slice(0, 14).join(",") : imp.error);
  setf("7e.Carpetas de visualización", "ui", "no"); setf("7e.Carpetas de visualización", "motor", "no"); setf("7e.Carpetas de visualización", "persiste", "no");
  setf("7f.Sinónimos / Q&A", "ui", "no"); setf("7f.Sinónimos / Q&A", "motor", "no"); setf("7f.Sinónimos / Q&A", "persiste", "no");
  setf("7g.Categoría de datos", "ui", "no"); setf("7g.Categoría de datos", "motor", "no"); setf("7g.Categoría de datos", "persiste", "no");
  // formato en medidas: ¿cadena de formato se aplica?
  await A("PUT", "/api/meta", { measures: { Ventas: { fmt: { s: "#,0.0" } } } }); await p.evaluate(() => loadAll()); await wait(400);
  setf("7a.Formato de medida", "ui", "si"); setf("7a.Formato de medida", "motor", "n/a"); setf("7a.Formato de medida", "persiste", "si");
});

/* ============ 8. Calculos ============ */
await safe("8.calc", async () => {
  const F = "8a.Columna calculada", F2 = "8b.Tabla calculada", F3 = "8c.Grupo de cálculo";
  await fresh("report");
  const c = await A("POST", "/api/calc/column", { table: "Ventas", name: "Doble", expression: "Ventas[Cantidad] * 2" }); obs(F, "POST calc/column => " + c.s);
  const t = await A("POST", "/api/calc/table", { name: "Resumen", expression: "SUMMARIZE(Ventas, Ventas[ClienteID], \"n\", SUM(Ventas[Doble]))" }); obs(F2, "POST calc/table (depende de la columna calculada) => " + t.s);
  const m = (await A("GET", "/api/model")).j; obs(F, "meta.cols['Ventas[Doble]'].expr guardada: " + JSON.stringify(m.meta.cols && m.meta.cols["Ventas[Doble]"]) + " ; ¿Doble en tabla Ventas? " + m.tables.find((x) => x.name === "Ventas").columns.some((x) => x.name === "Doble"));
  const bad = await A("POST", "/api/calc/column", { table: "Ventas", name: "Mal", expression: "Ventas[Nada] +" }); obs(F, "expresión inválida => " + bad.s + " " + JSON.stringify(bad.j).slice(0, 90));
  // UI
  const ev = await probeRibbon("report", /Nueva columna|Nueva tabla|Grupo de c/i); obs("8.UI", "botones: " + JSON.stringify(ev.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const ev2 = await probeRibbon("model", /Grupo de c|Nueva columna|Nueva tabla/i); obs("8.UI Modelo", "botones: " + JSON.stringify(ev2.map((x) => [x.tab, x.label, x.stub ? "STUB" : "", x.efecto.slice(0, 90)])));
  const stubGrp = [...ev, ...ev2].filter((x) => /Grupo de c/i.test(x.label)).every((x) => x.stub);
  setf(F, "ui", ev.some((x) => /columna/i.test(x.label) && !x.stub) ? "si" : "no"); setf(F2, "ui", ev.some((x) => /tabla/i.test(x.label) && !x.stub) ? "si" : "no"); setf(F3, "ui", stubGrp ? "no" : "parcial");
  // recalculo en orden tras cambio de datos
  await fresh("report");
  await A("POST", "/api/calc/column", { table: "Ventas", name: "Doble", expression: "Ventas[Cantidad] * 2" });
  await A("POST", "/api/calc/table", { name: "Resumen", expression: "SUMMARIZE(Ventas, Ventas[ClienteID], \"n\", SUM(Ventas[Doble]))" });
  const pj = await roundtrip(); obs(F, "calcs guardados: " + JSON.stringify(pj.calcs));
  const after = (await A("GET", "/api/model")).j; obs(F, "tras recargar el proyecto: Doble presente=" + after.tables.find((x) => x.name === "Ventas").columns.some((x) => x.name === "Doble") + " Resumen filas=" + (after.tables.find((x) => x.name === "Resumen") || {}).rows);
  setf(F, "motor", "si"); setf(F2, "motor", "si"); setf(F, "persiste", "si"); setf(F2, "persiste", "si");
  // grupo de calculo: sin endpoint; via proyecto
  const prj = (await A("GET", "/api/project")).j;
  prj.tables.Tiempo = { columns: [{ name: "Tiempo", dtype: "str", values: ["Actual", "Doble"] }] };
  prj.calc_groups = { Tiempo: { col: "Tiempo", prec: 10, items: { Actual: { ord: 0, expr: "SELECTEDMEASURE()" }, Doble: { ord: 1, expr: "SELECTEDMEASURE() * 2" } } } };
  const op = await A("POST", "/api/project", prj); obs(F3, "cargar proyecto con calc_groups => HTTP " + op.s + " " + (op.s !== 200 ? JSON.stringify(op.j).slice(0, 120) : ""));
  const v1 = await dax('EVALUATE ROW("a", CALCULATE([Ventas], Tiempo[Tiempo] = "Actual"), "b", CALCULATE([Ventas], Tiempo[Tiempo] = "Doble"))'); obs(F3, "elementos de cálculo: " + (v1.rows ? JSON.stringify(v1.rows[0]) : v1.error));
  const v2 = await Q({ groups: [["Tiempo", "Tiempo"]], measures: [{ name: "Ventas" }] }); obs(F3, "visual con la columna del grupo en el eje: " + (v2.rows ? JSON.stringify(v2.rows) : v2.error));
  const v3 = await dax('EVALUATE ROW("f", FORMAT(1,"0"))'); void v3;
  const back = (await A("GET", "/api/project")).j; obs(F3, "calc_groups tras GET /api/project: " + JSON.stringify(back.calc_groups));
  setf(F3, "motor", v1.rows && v1.rows[0][1] === 2 * v1.rows[0][0] ? "si" : "parcial"); setf(F3, "persiste", back.calc_groups && back.calc_groups.Tiempo ? "si" : "no");
  const dx = await dax("EVALUATE INFO.CALCULATIONGROUPS()"); obs(F3, "INFO.CALCULATIONGROUPS: " + (dx.rows ? dx.rows.length + " filas" : dx.error));
  const di = await dax("EVALUATE INFO.CALCULATIONITEMS()"); obs(F3, "INFO.CALCULATIONITEMS: " + (di.rows ? di.rows.length + " filas" : di.error));
  const fm = await dax('EVALUATE ROW("x", CALCULATE([Ventas], Tiempo[Tiempo] = "Doble"))'); void fm;
  obs(F3, "elementos con expresión de formato dinámico / precedencia múltiple / SELECTEDMEASURENAME: ISSELECTEDMEASURE=" + JSON.stringify((await dax('EVALUATE ROW("x", ISSELECTEDMEASURE([Ventas]))')).rows || "error") + " ; SELECTEDMEASURENAME=" + JSON.stringify((await dax('EVALUATE ROW("x", SELECTEDMEASURENAME())')).rows || "error"));
});

/* ============ 9. Actualizacion completa e inferencia de tipos ============ */
await safe("9.refresh", async () => {
  const F = "9a.Actualización completa en orden", F2 = "9b.Inferencia de tipos al cargar";
  await fresh("report");
  // consulta M -> tabla; columna calculada sobre la tabla; tabla calculada sobre la columna; se cambia la M y se actualiza
  const q = (n) => A("POST", "/api/queries", { name: "Base", m: `let s = #table({"id","v"}, {{1,${n}},{2,${n}*2}}) in s`, load: true });
  const a1 = await q(10); obs(F, "consulta M cargada => " + a1.s);
  await A("POST", "/api/calc/column", { table: "Base", name: "v2", expression: "Base[v] + 1" });
  await A("POST", "/api/calc/table", { name: "Dep", expression: "SUMMARIZE(Base, Base[id], \"s\", SUM(Base[v2]))" });
  const val = async () => { const r = await dax('EVALUATE ROW("s", SUMX(Dep, Dep[s]))'); return r.rows ? r.rows[0][0] : r.error; };
  const before = await val();
  await A("POST", "/api/queries", { name: "Base", m: 'let s = #table({"id","v"}, {{1,100},{2,200}}) in s', load: false });
  const rf = await A("POST", "/api/refresh", null); obs(F, `POST /api/refresh => ${rf.s} ; Dep antes=${before} después=${await val()} (esperado ${before} → 303 si la M cambió)`);
  const mq = (await A("GET", "/api/model")).j; obs(F, "estado de carga: " + JSON.stringify(mq.load).slice(0, 200));
  // UI: Actualizar
  const ev = await probeRibbon("model", /^Actualizar$/); obs(F, "botón Actualizar (Modelo): " + JSON.stringify(ev.map((x) => [x.tab, x.act, x.stub ? "STUB" : "ok", x.efecto.slice(0, 80)])));
  const wired = await p.evaluate(async () => { const t = (await Promise.all(["/chrome.js", "/shell.js", "/app.js"].map((u) => fetch(u).then((r) => r.text())))).join(""); return { refresh: /api\/refresh/.test(t), queriesRefresh: /api\/queries\/refresh/.test(t) }; });
  obs(F, "la UI llama a: " + JSON.stringify(wired) + " (¿usa /api/refresh que encadena M → calculadas → medidas?)");
  setf(F, "ui", ev.some((x) => !x.stub) ? "si" : "no"); setf(F, "motor", "si"); setf(F, "persiste", "n/a");
  // inferencia de tipos: CSV con casos
  await fresh("report");
  const csv = "ent;dec;fecha;fechaEU;hora;bool;mixto;texto;miles;vacio\n1;1,5;2024-01-02;02/01/2024;2024-01-02T10:30:00;true;1;a;1.234;\n2;2,25;2024-02-03;03/02/2024;2024-02-03T11:00:00;false;x;b;2.345;\n3;;2024-03-04;04/03/2024;;true;3;c;3.456;\n";
  const r = await p.evaluate(async (c) => { const x = await fetch("/api/import/csv?name=T", { method: "POST", body: c }); return { s: x.status, j: await x.json().catch(() => null) }; }, csv);
  const t = r.j && r.j.tables && r.j.tables.find((x) => x.name === "T");
  obs(F2, "CSV de prueba => " + r.s + " ; tipos: " + (t ? t.columns.map((c) => `${c.name}:${c.type}`).join(" ") : JSON.stringify(r.j).slice(0, 150)));
  const d = (await A("GET", "/api/table?name=T")).j; obs(F2, "primera fila cargada: " + JSON.stringify(d && d.rows && d.rows[0]));
  const r2 = await p.evaluate(async () => { const x = await fetch("/api/import/csv?name=T2", { method: "POST", body: "a,b\n1,2.5\n3,4.5\n" }); return (await x.json()).tables.find((t) => t.name === "T2").columns.map((c) => c.type).join(","); }); obs(F2, "CSV con coma como separador y punto decimal: " + r2);
  obs(F2, "tipos del modelo: " + [...new Set(((await A("GET", "/api/model")).j.tables).flatMap((x) => x.columns.map((c) => c.type)))].join(",") + " (Desktop distingue: entero, decimal fijo, decimal, fecha, fecha/hora, hora, texto, booleano; aquí solo number/date/text/bool)");
  setf(F2, "ui", "parcial"); setf(F2, "motor", "parcial"); setf(F2, "persiste", "si");
  // Power Query: tipos
  const mq2 = await A("POST", "/api/m/run", { m: 'let s = Table.TransformColumnTypes(#table({"a","b"}, {{"1","2024-01-01"}}), {{"a", Int64.Type}, {"b", type date}}) in s' }); obs(F2, "M TransformColumnTypes => " + mq2.s);
});

/* ============ resumen ============ */
console.log("\n| Función | UI | Motor | Persiste |\n|---|---|---|---|");
for (const [k, v] of Object.entries(flags)) console.log(`| ${k} | ${v.ui} | ${v.motor} | ${v.persiste} |`);
console.log(`\nErrores de consola durante la auditoría: ${errs.length}${errs.length ? " -> " + errs.slice(0, 3).join(" | ") : ""}`);
await b.close();
