// Interfaz de DirectQuery (T6, docs/DIRECTQUERY.md; distintivos medidos en Desktop 2.160, notes/49): node ui_dq.mjs <url> <outdir>
// Partes 1-8: servidor falso por page.route (respuestas /api/query, /api/dq/*, /api/queries, /api/m/run) sobre el proyecto de ejemplo con metadatos de almacenamiento inyectados.
// Parte 9: servidor REAL con un proyecto DirectQuery de un origen que nunca resuelve (127.0.0.1:9, sin sockets: la red esta apagada): DQ070 -> confirmacion real -> DQ050 legible.
// Sin SQL Server real: lo que se prueba es la interfaz y el contrato del motor, no el rendimiento ni la semantica de un servidor de verdad.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", e.stack); });
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 400) => p.waitForTimeout(ms);
const SRC = 'let\n    Origen = Sql.Database("srv-falso.invalid", "bd"),\n    T = Origen{[Item="Ventas",Schema="dbo"]}[Data]\nin\n    T';
const SRC2 = SRC.replace("Ventas", "Clientes");
const ORIGIN = 'tds://srv-falso.invalid:1433<img src=x onerror="window.__pwn=1">';
const model = () => p.evaluate(() => JSON.parse(JSON.stringify(S.model)));
let inject = null; // {st, qs}: el servidor falso añade metadatos de almacenamiento a GET /api/model (el servidor real no tiene tablas DirectQuery)
await p.route("**/api/model", async (r) => {
  if (r.request().method() !== "GET" || !inject) return r.fallback();
  const resp = await r.fetch(), j = await resp.json();
  j.meta = { ...(j.meta || {}), storage: inject.st }; j.queries = inject.qs;
  return r.fulfill({ response: resp, json: j });
});
const setStorage = async (st, qs) => { inject = { st, qs }; await p.evaluate(async () => { S.model = await api("GET", "/api/model"); renderAll(); }); };
const MIX = { Ventas: { mode: "directQuery", source: SRC }, Clientes: { mode: "dual", source: SRC2 } };

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
const hasDQ = await p.evaluate(() => typeof DQ === "object" && typeof DQ.modeOf === "function");
check(hasDQ, "dq.js carga y publica un unico global DQ");

/* ================= 1-2. vista de modelo: tarjetas, tooltip, barra de estado, propiedades ================= */
await setStorage(MIX, [{ name: "Ventas", m: SRC, storage: "directQuery" }]);
await p.locator('#leftnav [data-view="model"]').click(); await settle(900);
const card = (t) => p.locator(`.mcard[data-t="${t}"]`);
check((await card("Ventas").getAttribute("class")).includes("dq-directquery") && (await card("Clientes").getAttribute("class")).includes("dq-dual") && !/dq-/.test(await card("Productos").getAttribute("class")), "tarjetas: DirectQuery y Dual con su clase; Importar sin distintivo");
const bar = (t) => card(t).evaluate((el) => { const s = getComputedStyle(el, "::before"); return { h: s.height, bg: s.backgroundColor, img: s.backgroundImage, c: s.content }; });
const bv = await bar("Ventas"), bc = await bar("Clientes"), bp = await bar("Productos");
check(bv.h === "3px" && bv.bg === "rgb(15, 108, 189)" && bv.img === "none", "DirectQuery: barra azul CONTINUA arriba de la tarjeta (" + JSON.stringify(bv) + ")");
check(bc.h === "3px" && /repeating-linear-gradient/.test(bc.img), "Dual: barra azul DISCONTINUA (degradado repetido)");
check(bp.c === "none" || bp.c === "normal", "Importar: sin barra");
check((await p.locator(".mcard .dq-ico").count()) === 2 && (await card("Ventas").locator(".dq-ico").getAttribute("data-mode")) === "directquery" && (await card("Clientes").locator(".dq-ico").getAttribute("data-mode")) === "dual", "iconos propios: uno por tarjeta DirectQuery y Dual, ninguno en Importar");
check((await card("Ventas").locator(".mc-h").getAttribute("title")).endsWith("Modo de almacenamiento: DirectQuery") && (await card("Clientes").locator(".mc-h").getAttribute("title")).endsWith("Modo de almacenamiento: Dual") && (await card("Productos").locator(".mc-h").getAttribute("title")).endsWith("Modo de almacenamiento: Importar"), "tooltip: «Modo de almacenamiento: DirectQuery/Dual/Importar»");
check((await p.locator("#st-dq").innerText()) === "Modo de almacenamiento: Mixto", "barra de estado con mezcla: «Modo de almacenamiento: Mixto»");

await card("Ventas").locator(".mc-h").click(); await settle(300);
const opts = await p.locator("#pr-storage option").allInnerTexts();
check(JSON.stringify(opts) === JSON.stringify(["Importar", "DirectQuery", "Dual"]) && (await p.locator("#pr-storage").inputValue()) === "directquery", "Propiedades > Avanzadas > Modo de almacenamiento: Importar, DirectQuery, Dual (DirectQuery elegido)");
await card("Productos").locator(".mc-h").click(); await settle(300);
check(await p.locator('#pr-storage option[value="directquery"]').isDisabled(), "una tabla Importar no puede pasar a DirectQuery (irreversible): opción desactivada");
await card("Ventas").locator(".mc-h").click(); await settle(300);

// diálogo de aviso: Importar muestra la irreversibilidad; foco en Cancelar; Cancelar no cambia nada
const puts = [], posts = [];
await p.route("**/api/meta", async (r) => { if (r.request().method() !== "PUT") return r.fallback(); const meta = JSON.parse(r.request().postData()); puts.push(meta); if (inject) { inject.st = meta.storage || {}; inject.qs = inject.qs.map(({ storage, ...q }) => q); } const m = await model(); m.queries = (m.queries || []).map(({ storage, ...q }) => q); m.meta = meta; return r.fulfill({ json: m }); });
await p.route("**/api/queries", async (r) => { if (r.request().method() !== "POST") return r.fallback(); posts.push(JSON.parse(r.request().postData())); return r.fulfill({ json: await model() }); });
await p.locator("#pr-storage").selectOption("import");
await p.waitForSelector("#dq-warn");
check((await p.locator("#dq-warn h2").innerText()) === "Modo de almacenamiento" && /irreversible/.test(await p.locator("#dq-w-irrev").innerText()) && /actualizará/.test(await p.locator("#dq-w-refresh").innerText()), "pasar a Importar: aviso con consecuencias, irreversibilidad y actualización");
check((await p.evaluate(() => document.activeElement && document.activeElement.id)) === "dq-w-cancel" && (await p.locator("#dq-w-ok").innerText()) === "Aceptar" && (await p.locator("#dq-w-cancel").innerText()) === "Cancelar", "el foco inicial está en Cancelar; botones Aceptar/Cancelar");
await p.click("#dq-w-cancel"); await settle(200);
check(puts.length === 0 && (await p.locator("#pr-storage").inputValue()) === "directquery" && (await p.evaluate(() => DQ.modeOf("Ventas"))) === "directquery", "Cancelar: no se envía nada y el modo no cambia");
await p.locator("#pr-storage").selectOption("dual");
await p.waitForSelector("#dq-warn");
check((await p.locator("#dq-w-irrev").count()) === 0 && /Dual/.test(await p.locator("#dq-w-intro").innerText()), "pasar a Dual: aviso sin la línea de irreversibilidad");
await p.keyboard.press("Escape"); await settle(200);
check(puts.length === 0 && (await p.locator("#dq-warn").count()) === 0, "Escape cierra el aviso sin cambiar");
await p.locator("#pr-storage").selectOption("import");
await p.waitForSelector("#dq-warn"); await p.click("#dq-w-ok"); await settle(500);
check(puts.length === 1 && !("Ventas" in (puts[0].storage || {})) && puts[0].storage.Clientes.mode === "dual" && posts.length === 1 && posts[0].name === "Ventas" && posts[0].load === true && !posts[0].storage, "Aceptar: PUT /api/meta sin la tabla en DirectQuery y recarga por M (load:true)");
check((await p.evaluate(() => DQ.modeOf("Ventas"))) === "import", "tras Aceptar la tabla queda en Importar");
await p.unroute("**/api/meta"); await p.unroute("**/api/queries");

// todas DirectQuery -> «DirectQuery (clic para cambiar)»; clic lleva a la vista de modelo
const ALL = await p.evaluate(() => Object.fromEntries(S.model.tables.map((t) => [t.name, { mode: "directQuery", source: "x" }])));
await setStorage(ALL, []); await settle(200);
check((await p.locator("#st-dq").innerText()) === "Modo de almacenamiento: DirectQuery (clic para cambiar)", "todo DirectQuery: «Modo de almacenamiento: DirectQuery (clic para cambiar)»");
await p.locator('#leftnav [data-view="report"]').click(); await settle(300);
await p.click("#st-dq"); await settle(300);
check((await p.evaluate(() => S.view)) === "model", "clic en el indicador de la barra de estado abre la vista de modelo");
await setStorage({}, []); await settle(1000);
check(!(await p.locator("#st-dq").isVisible()), "sin tablas DirectQuery/Dual el indicador se oculta");

/* ================= 3. errores DQxxx legibles, DQ070 y consulta en vivo ================= */
await setStorage(MIX, [{ name: "Ventas", m: SRC, storage: "directQuery" }]);
await p.locator('#leftnav [data-view="report"]').click(); await settle(600);
let mode = "dq020";
await p.route("**/api/query", (r) => { if (r.request().method() !== "POST" || mode === "pass") return r.fallback(); return r.fulfill({ status: 400, json: { code: "DQ020", error: "DQ020 El resultado supera el límite de filas de DirectQuery." } }); });
await p.evaluate(() => renderCanvas()); await settle(900);
const errTxt = (await p.locator(".visual .err").first().innerText()).trim();
check(errTxt === "El resultado supera el límite de filas de DirectQuery. (DQ020)", "error en un visual: mensaje legible y código (" + errTxt + ")");
const ec = await p.evaluate(async () => { try { await api("POST", "/api/query", { measures: [] }); } catch (e) { return { code: e.dqCode, text: e.dqText, msg: e.message }; } });
check(ec && ec.code === "DQ020" && ec.msg === ec.text + " (DQ020)", "el error conserva dqCode/dqText para la interfaz");
await p.unroute("**/api/query");

// DQ070 -> /api/dq/status -> cuadro -> /api/dq/confirm -> reintento
const confirms = []; let confirmed = false, qn = 0;
await p.route("**/api/dq/status", (r) => r.fulfill({ json: { status: confirmed ? undefined : "pending_confirmation", code: confirmed ? undefined : "DQ070", directquery: [{ table: "Ventas", origin: ORIGIN, confirmed }] } }));
await p.route("**/api/dq/confirm", (r) => { confirms.push(JSON.parse(r.request().postData())); confirmed = true; return r.fulfill({ json: { directquery: [{ table: "Ventas", origin: ORIGIN, confirmed: true }] } }); });
await p.route("**/api/query", (r) => {
  if (r.request().method() !== "POST") return r.fallback();
  qn++;
  if (!confirmed) return r.fulfill({ status: 400, json: { code: "DQ070", error: "DQ070 El proyecto necesita confirmación para consultar su origen DirectQuery en vivo." } });
  return r.fulfill({ json: { columns: ["a"], rows: [[1]], dq: { ms: 12, rows: 1, folded: false, sql_count: 1 } } });
});
const pend = p.evaluate(async () => { try { return { ok: true, r: await api("POST", "/api/query", { measures: [] }) }; } catch (e) { return { ok: false, msg: e.message }; } });
await p.waitForSelector("#dq-confirm");
check((await p.locator("#dq-confirm h2").innerText()) === "Consulta en vivo (DirectQuery)" && (await p.locator("#dq-c-list li").innerText()) === ORIGIN, "DQ070: el cuadro muestra el origen como texto literal");
check((await p.locator("#dq-confirm img").count()) === 0 && !(await p.evaluate(() => window.__pwn)), "el origen con <img onerror> no crea elementos ni ejecuta nada (textContent)");
check((await p.evaluate(() => document.activeElement && document.activeElement.id)) === "dq-c-cancel" && (await p.locator("#dq-c-cancel").innerText()) === "Cancelar" && confirms.length === 0, "foco inicial en Cancelar y nada confirmado todavía");
await p.click("#dq-c-ok");
const res1 = await pend;
check(confirms.length === 1 && confirms[0].origins.length === 1 && confirms[0].origins[0] === ORIGIN, "Confirmar envía POST /api/dq/confirm con el origen exacto");
check(res1.ok && res1.r.rows[0][0] === 1 && qn === 2, "tras confirmar la consulta se repite una sola vez y devuelve datos (consultas: " + qn + ")");
check(/DirectQuery: 12 ms, 1 filas, 1 consulta SQL/.test(await p.locator("#st-dqnote").innerText()), "la barra de estado resume dq.{ms,rows,sql_count}");
// cancelar el cuadro: el error DQ070 llega legible y no se confirma
confirmed = false; confirms.length = 0;
const pend2 = p.evaluate(async () => { try { await api("POST", "/api/query", { measures: [] }); return "ok"; } catch (e) { return e.message; } });
await p.waitForSelector("#dq-confirm"); await p.keyboard.press("Escape");
const m2 = await pend2;
check(/\(DQ070\)$/.test(m2) && confirms.length === 0 && (await p.locator("#dq-confirm").count()) === 0, "Escape cancela: el error DQ070 sigue siendo legible y no se confirma (" + m2 + ")");
await p.unroute("**/api/query");

// consulta en vivo con indicador y Cancelar
let cancelled = false, cancelPosts = 0;
await p.route("**/api/dq/cancel", (r) => { cancelPosts++; cancelled = true; return r.fulfill({ json: { ok: true } }); });
await p.route("**/api/query", async (r) => {
  if (r.request().method() !== "POST") return r.fallback();
  for (let i = 0; i < 60 && !cancelled; i++) await new Promise((x) => setTimeout(x, 100));
  return cancelled ? r.fulfill({ status: 400, json: { code: "DQ.Cancelled", error: "DQ.Cancelled Se canceló la consulta DirectQuery." } }) : r.fulfill({ json: { columns: ["a"], rows: [[1]] } });
});
const pend3 = p.evaluate(async () => { try { await api("POST", "/api/query", { measures: [] }); return "ok"; } catch (e) { return e.message; } });
await p.waitForSelector("#dq-live", { state: "visible" });
check(/Consultando el origen DirectQuery en vivo/.test(await p.locator("#dq-live-t").innerText()) && (await p.locator("#dq-cancel").innerText()) === "Cancelar", "mientras se consulta aparece el indicador en vivo con botón Cancelar");
await p.click("#dq-cancel");
const m3 = await pend3;
check(cancelPosts === 1 && m3 === "Se canceló la consulta DirectQuery. (DQ.Cancelled)", "Cancelar envía POST /api/dq/cancel y la consulta termina con el error legible (" + m3 + ")");
await settle(200);
check(!(await p.locator("#dq-live").isVisible()), "el indicador se oculta al terminar");
await p.unroute("**/api/query"); await p.unroute("**/api/dq/cancel");
// una consulta rápida (< 150 ms) o de un proyecto sin DirectQuery no muestra el indicador
await setStorage({}, []);
let fastSeen = false; await p.route("**/api/query", async (r) => { if (r.request().method() !== "POST") return r.fallback(); await new Promise((x) => setTimeout(x, 400)); fastSeen = await p.locator("#dq-live").isVisible().catch(() => false); return r.fulfill({ json: { columns: ["a"], rows: [[1]] } }); });
await p.evaluate(() => api("POST", "/api/query", { measures: [] }));
check(!fastSeen, "sin tablas DirectQuery no hay indicador de consulta en vivo");
await p.unroute("**/api/query"); await p.unroute("**/api/dq/status"); await p.unroute("**/api/dq/confirm");

/* ================= 3b. Opciones > DirectQuery ================= */
await setStorage(MIX, [{ name: "Ventas", m: SRC, storage: "directQuery" }]);
const putS = [];
await p.route("**/api/dq/settings", (r) => {
  if (r.request().method() === "PUT") { const j = JSON.parse(r.request().postData()); putS.push(j); return r.fulfill({ json: { ok: true, dq_cache_ttl_secs: j.dq_cache_ttl_secs, limits: {} } }); }
  return r.fulfill({ json: { ok: true, dq_cache_ttl_secs: 0, limits: { rows: 1000000, cells: 20000000, bytes: 268435456, columns: 1024, timeout_secs: 30 } } });
});
await p.route("**/api/dq/status", (r) => r.fulfill({ json: { status: "pending_confirmation", directquery: [{ table: "Ventas", origin: ORIGIN, confirmed: false }] } }));
await p.evaluate(() => ACT.options("DirectQuery"));
await p.waitForSelector("#dq-ttl"); await p.waitForSelector("#dq-limits li");
check((await p.locator("#dq-ttl").inputValue()) === "0" && (await p.locator("#dq-ttl").getAttribute("min")) === "0" && (await p.locator("#dq-ttl").getAttribute("max")) === "300", "Opciones > DirectQuery: TTL de caché 0–300 s, por defecto 0");
const lim = (await p.locator("#dq-limits li").allInnerTexts()).map((t) => t.replace(/[\s  ]/g, " "));
check(lim.length === 5 && /^Filas: 1.000.000$/.test(lim[0]) && /^Celdas: 20.000.000$/.test(lim[1]) && lim[2] === "Tamaño: 256 MiB" && lim[4] === "Tiempo máximo: 30 s", "límites visibles de solo lectura (" + lim.join(" | ") + ")");
check((await p.locator("#dq-limits input, #dq-limits select").count()) === 0 && (await p.locator('.opbox [data-k="dqSapHana"]').count()) === 0, "los límites no son editables y no hay casilla de SAP HANA");
check((await p.locator("#dq-origins li").first().innerText()).includes(ORIGIN) && (await p.locator("#dq-options img").count()) === 0 && !(await p.evaluate(() => window.__pwn)), "orígenes del proyecto como texto (sin elementos ni ejecución)");
await p.fill("#dq-ttl", "301"); await p.click("#op-ok"); await settle(200);
check(putS.length === 0 && /entre 0 y 300/.test(await p.locator("#dq-opt-msg").innerText()) && (await p.locator(".opbox").count()) === 1, "301 s se rechaza en la interfaz sin enviar nada");
await p.fill("#dq-ttl", "60");
check(putS.length === 0, "escribir el TTL no envía nada antes de Aceptar");
check((await p.locator("#dq-opt-confirm").count()) === 1, "hay un botón para confirmar los orígenes pendientes");
await p.click("#op-ok"); await settle(300);
check(putS.length === 1 && putS[0].dq_cache_ttl_secs === 60, "Aceptar envía PUT /api/dq/settings {dq_cache_ttl_secs:60}");
await p.keyboard.press("Escape"); await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()));
await p.unroute("**/api/dq/settings"); await p.unroute("**/api/dq/status");

/* ================= 1b. Obtener datos > SQL Server ================= */
const qposts = [], runs = [];
await p.route("**/api/m/run", (r) => {
  const body = JSON.parse(r.request().postData() || "{}"); runs.push(body);
  if (!/Sql\.Database/.test(body.m || "")) return r.fallback();
  if (/^Table\.RemoveColumns\(/.test(body.m)) return r.fulfill({ json: { kind: "table", columns: ["Schema", "Item", "Kind"], rows: [["dbo", "Ventas", "Table"]], total: 1, kinds: ["text", "text", "text"], types: ["text", "text", "text"] } });
  return r.fulfill({ json: { kind: "table", columns: ["Id", "Pais", "Importe"], rows: [[1, "ES", 10.5]], total: 1, kinds: ["number", "text", "number"], types: ["Int64.Type", "type text", "type number"] } });
});
await p.route("**/api/queries", async (r) => { if (r.request().method() !== "POST") return r.fallback(); qposts.push(JSON.parse(r.request().postData())); const m = await model(); return r.fulfill({ json: m }); });
await p.evaluate(() => ACT.getdata("Base de datos de SQL Server"));
await p.waitForSelector("#gdf-srv");
check(!(await p.locator("#gdf-srv").isDisabled()) && !(await p.locator("#gdf-db").isDisabled()) && (await p.locator("#gd-note.hid").count()) === 1, "SQL Server: Servidor y Base de datos editables y sin el aviso «No disponible»");
check((await p.locator("#gdf-imp").isChecked()) && !(await p.locator("#gdf-dq").isChecked()) && (await p.locator("#gdf-next").isDisabled()), "radios Importar (marcado) / DirectQuery; Siguiente desactivado sin servidor");
await p.fill("#gdf-srv", "srv-falso.invalid"); await p.fill("#gdf-db", "bd1");
check(!(await p.locator("#gdf-next").isDisabled()), "con servidor escrito se activa Siguiente");
await p.check("#gdf-dq");
await p.click("#gdf-next");
await p.waitForSelector('.gdf-leaf[data-item="Ventas"]');
check((await p.locator("dialog[open]").count()) === 0 && (await p.locator("#dq-warn, #dq-confirm").count()) === 0, "medido en Desktop: al elegir DirectQuery y pulsar Siguiente no sale ningún aviso");
check(runs.some((x) => /Sql\.Database\("srv-falso\.invalid", "bd1"\)/.test(x.m)), "el navegador de tablas pide el catálogo con Sql.Database(servidor, base)");
await p.locator('.gdf-leaf[data-item="Ventas"] input[type=checkbox]').check(); await settle(300);
await p.click("#gdf-load"); await settle(700);
const qp = qposts.find((x) => x.name === "Ventas");
check(qp && qp.storage === "directQuery" && JSON.stringify(qp.columns) === JSON.stringify(["Id", "Pais", "Importe"]) && qp.load === undefined && /Sql\.Database\("srv-falso\.invalid", "bd1"\)/.test(qp.m), "Cargar crea la tabla con storage:\"directQuery\" y las columnas de la sonda, sin load (" + JSON.stringify(qp && { s: qp.storage, c: qp.columns, l: qp.load }) + ")");
check(!(await p.locator("#gdf-srv").count()), "el cuadro de Obtener datos se cierra");
await p.unroute("**/api/m/run"); await p.unroute("**/api/queries");

/* ================= 4. Power Query: las tablas DQ no ejecutan M ================= */
await setStorage(MIX, [{ name: "Ventas", m: SRC, storage: "directQuery" }]);
const runs2 = [], qp2 = [];
await p.route("**/api/m/run", (r) => { runs2.push(JSON.parse(r.request().postData() || "{}")); return r.fulfill({ json: { kind: "table", columns: ["x"], rows: [], total: 0, kinds: ["any"], types: ["any"], steps: [] } }); });
await p.route("**/api/m/steps", (r) => { runs2.push(JSON.parse(r.request().postData() || "{}")); return r.fulfill({ json: { steps: [] } }); });
await p.route("**/api/queries", async (r) => { if (r.request().method() !== "POST") return r.fallback(); qp2.push(JSON.parse(r.request().postData())); return r.fulfill({ json: await model() }); });
await p.route("**/api/queries/refresh", async (r) => r.fulfill({ json: await model() }));
await p.evaluate(() => { loadFromModel(true); PQ.cur = "Ventas"; setView("pq"); });
await p.waitForSelector("#pq-dq-note");
check((await p.locator("#pq-dq-note .val").innerText()) === "DirectQuery: no se importa", "Binam Queries: «DirectQuery: no se importa» en la vista previa de una tabla DirectQuery");
check(!runs2.some((x) => x.m === SRC), "la vista previa de la tabla DirectQuery no ejecuta M (ni /api/m/run ni /api/m/steps)");
await p.evaluate(() => applyAll(false)); await settle(500);
const qa = qp2.find((x) => x.name === "Ventas");
check(qa && qa.storage === "directQuery" && qa.load === false, "Cerrar y aplicar conserva storage:\"directQuery\" en POST /api/queries (sin cargar filas)");
await p.unroute("**/api/m/run"); await p.unroute("**/api/m/steps"); await p.unroute("**/api/queries"); await p.unroute("**/api/queries/refresh");
await p.evaluate(() => setView("report"));

/* ================= 9. servidor REAL: proyecto DirectQuery sin sockets ================= */
inject = null;
const origin = "tds://127.0.0.1:9";
const src = 'let S = Sql.Database("127.0.0.1:9", "sandbox"), T = S{[Schema="dbo",Item="Sales"]}[Data] in T';
const proj = {
  tables: { Sales: { columns: [{ name: "Key", values: [1] }, { name: "Amount", values: [100] }] }, Region: { columns: [{ name: "Id", values: [1] }, { name: "Label", values: ["Sur"] }] } },
  relationships: [{ from: ["Sales", "Key"], to: ["Region", "Id"] }],
  measures: { Total: { home: "Sales", expression: "SUM(Sales[Amount])" } },
  meta: { storage: { Sales: { mode: "directQuery", source: src } } }, queries: [{ name: "Sales", m: src }],
};
const real = await p.evaluate(async (proj) => { try { S.model = await api("POST", "/api/project", proj); renderAll(); return { ok: true, dq: S.model.dq && S.model.dq.status }; } catch (e) { return { ok: false, msg: e.message }; } }, proj);
check(real.ok && real.dq === "pending_confirmation", "servidor real: abrir un proyecto con tabla DirectQuery deja el estado en espera de confirmación (" + JSON.stringify(real) + ")");
await p.waitForSelector("#dq-confirm");
check((await p.locator("#dq-c-list li").innerText()) === origin && (await p.evaluate(() => document.activeElement.id)) === "dq-c-cancel", "al abrir el proyecto se pide confirmar el origen (foco en Cancelar)");
await p.click("#dq-c-cancel"); await settle(200);
const st0 = await p.evaluate(() => api("GET", "/api/dq/status"));
check(st0.status === "pending_confirmation" && st0.directquery[0].confirmed === false, "Cancelar no confirma nada en el servidor");
await p.locator('#leftnav [data-view="model"]').click(); await settle(700);
check((await p.locator('.mcard[data-t="Sales"]').getAttribute("class")).includes("dq-directquery") && (await p.locator("#st-dq").innerText()) === "Modo de almacenamiento: Mixto", "modelo real: la tarjeta Sales es DirectQuery y la barra dice Mixto (Region es Importar)");
const pr = p.evaluate(async () => { try { await api("POST", "/api/query", { measures: [{ name: "Total" }] }); return "ok"; } catch (e) { return { msg: e.message, code: e.dqCode }; } });
await p.waitForSelector("#dq-confirm"); await p.click("#dq-c-ok");
const rr = await pr;
check(rr.code === "DQ050" && /\(DQ050\)$/.test(rr.msg), "servidor real: tras confirmar, la red apagada da un DQ050 legible sin abrir sockets (" + JSON.stringify(rr) + ")");
const st1 = await p.evaluate(() => api("GET", "/api/dq/status"));
check(st1.directquery[0].confirmed === true && st1.status === undefined, "servidor real: el origen queda confirmado");
await p.evaluate(() => ACT.options("DirectQuery"));
await p.waitForSelector("#dq-ttl"); await p.waitForSelector("#dq-limits li");
const lim2 = (await p.locator("#dq-limits li").allInnerTexts()).map((t) => t.replace(/[\s  ]/g, " "));
check(/^Filas: 1.000.000$/.test(lim2[0]) && lim2[4] === "Tiempo máximo: 30 s", "servidor real: límites 1 000 000 filas y 30 s (" + lim2.join(" | ") + ")");
await p.fill("#dq-ttl", "45"); await p.click("#op-ok"); await settle(500);
check((await p.evaluate(() => api("GET", "/api/dq/settings"))).dq_cache_ttl_secs === 45, "servidor real: el TTL de 45 s se guarda");
await p.evaluate(() => ACT.options("DirectQuery")); await p.waitForSelector("#dq-limits li"); await p.fill("#dq-ttl", "0"); await p.click("#op-ok"); await settle(500);
check((await p.evaluate(() => api("GET", "/api/dq/settings"))).dq_cache_ttl_secs === 0, "servidor real: el TTL vuelve a 0 (sin caché)");

check(errors.length === 0, "sin errores de consola ni de página" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
