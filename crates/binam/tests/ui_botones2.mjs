// Segunda tanda de botones: Ver registros, tabla, función, XML, herramientas externas, optimización, texto, formato y sinónimos. node ui_botones2.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); if (!ok) process.exitCode = 1; };
const settle = (ms = 600) => p.waitForTimeout(ms);
const tab = (t) => p.click(`#menutabs [data-tab="${t}"]`);
const ribbon = (act) => p.click(`#ribbon [data-act="${act}"]`);
const view = async (v) => { await p.click(`#leftnav [data-view="${v}"]`); await settle(); };
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await tab("Archivo"); await ribbon("sample");
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle();

/* ---- Ver registros ---- */
const chart = await p.evaluate(() => { const v = page().visuals.find((x) => CARTESIAN.has(x.type)); IX.select([v.id], v.id); renderViz(); return v.id; });
await p.evaluate(() => ACT.seerecords()); await settle(200);
const cat = await p.evaluate(async (id) => { const v = visual(id), r = await api("POST", "/api/query", queryFor(v)); toggleCross(v, r.rows[0][0]); return String(r.rows[0][0]); }, chart);
await p.waitForSelector(".rec-t tbody tr");
const rec = await p.evaluate(() => ({ head: document.querySelector(".rec-n").textContent, rows: document.querySelectorAll(".rec-t tbody tr").length, cross: !!S.cross }));
check(rec.head.includes(cat) && rec.rows > 1 && !rec.cross, "Ver registros muestra las filas del punto " + JSON.stringify(rec));
await p.keyboard.press("Escape");

/* ---- segundo clic en la misma barra vuelve al total ---- */
await p.evaluate(() => { document.querySelectorAll(".mdl-modal, .ix-dlg").forEach((e) => e.remove()); });
const cards = () => p.evaluate(() => [...document.querySelectorAll(".card-val")].map((e) => e.textContent).join("|"));
const total = await cards();
const bar = p.locator(`.visual[data-id="${chart}"] .mk`).first();
await bar.click(); await settle(900);
const filtrado = await cards();
await bar.click(); await settle(900);
check(total !== filtrado && (await cards()) === total && (await p.evaluate(() => S.cross === null)), "el segundo clic en la misma barra vuelve al total " + JSON.stringify({ total, filtrado }));

/* ---- Crear función ---- */
await view("pq"); await settle(1200);
await p.evaluate(async () => { await newQuery("Factor", '3 meta [IsParameterQuery=true, Type="Number", IsParameterQueryRequired=true]', null, true); await newQuery("Base", "let\n    Origen = Factor * 10\nin\n    Origen", null, true); });
await settle(1200);
p.evaluate(() => createFunction(PQ.list.find((x) => x.name === "Base")));
await p.waitForSelector("text=Nombre de la función"); await p.keyboard.press("Enter"); await settle(800);
const fn = await p.evaluate(() => PQ.list.find((x) => x.name === "fn Base"));
check(!!fn && fn.m.startsWith("(Factor as number) =>") && fn.noload, "Crear función convierte los parámetros en argumentos " + JSON.stringify(fn));
await p.evaluate(async () => { await newQuery("Uso", "let\n    Origen = #table({\"r\"}, {{#\"fn Base\"(5)}})\nin\n    Origen", null, true); });
await settle(1500);
const uso = await p.evaluate(() => ({ rows: PQ.run?.rows, err: PQ.err || "" }));
check(JSON.stringify(uso.rows) === "[[50]]" && !uso.err, "la función creada se puede invocar " + JSON.stringify(uso));

/* ---- Analizar XML ---- */
await p.evaluate(async () => { await newQuery("Xml", 'let\n    Origen = #table({"x"}, {{"<r><f><a>1</a></f><f><a>2</a></f></r>"}})\nin\n    Origen', null, true); });
await settle(1500);
await p.evaluate(async () => { PQ.selCols = [colNames()[0]]; await applyOp("transform", OPS.parse[1]); }); await settle(1500);
const xml = await p.evaluate(() => ({ last: PQ.steps[PQ.steps.length - 1]?.expr, err: PQ.err || "", cell: JSON.stringify(PQ.run?.rows?.[0]) }));
check(/Xml\.Tables/.test(xml.last) && !xml.err, "Analizar XML " + JSON.stringify(xml));

/* ---- Herramientas externas ---- */
await view("report"); await tab("Ayuda"); await ribbon("exttools");
const cmd = await p.locator(".ext-row input").first().inputValue();
check(/^claude mcp add .*binam-data-mcp\.exe"$/.test(cmd) && (await p.locator(".ext-row").count()) === 3, "Herramientas externas muestra las órdenes MCP " + cmd);
await p.keyboard.press("Escape");

/* ---- Ajustes de optimización ---- */
await tab("Optimizar"); await ribbon("optpreset"); await p.locator(".mdl-menu button", { hasText: "Reducir consultas" }).click();
const sl = await p.evaluate(() => { const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")), g = t.columns.find((c) => c.type === "text").name; const v = { id: "slx", type: "slicer", x: 0, y: 0, w: 220, h: 300, fields: { groups: [{ table: t.name, column: g }] }, format: {} }; page().visuals.push(v); renderCanvas(); return g; });
await p.waitForSelector('.visual[data-id="slx"] .sl-apply');
await p.locator('.visual[data-id="slx"] .sl-items input').first().check(); await settle();
const before = await p.evaluate(() => ({ sel: visual("slx").selected.length, f: slicerFilters(visual("slx")).length, dis: document.querySelector('[data-id="slx"] .sl-apply').disabled }));
await p.click('.visual[data-id="slx"] .sl-apply'); await settle();
const after = await p.evaluate(() => ({ f: slicerFilters(visual("slx")).length, mode: crossMode(page().visuals[0]) }));
check(before.sel === 1 && before.f === 0 && !before.dis && after.f === 1 && after.mode === "none", "Reducir consultas: botón Aplicar y sin resaltado cruzado " + JSON.stringify([before, after]));
await p.evaluate(() => { page().visuals = page().visuals.filter((x) => x.id !== "slx"); renderCanvas(); });
await ribbon("optpreset"); await p.locator(".mdl-menu button", { hasText: "Interactividad" }).click();
check(await p.evaluate(() => !S.report.queryReduction && crossMode(page().visuals[0]) === "highlight"), "Interactividad restaura el resaltado");

/* ---- Texto > Valor ---- */
await view("report");
const tid = await p.evaluate(() => { page().visuals.push({ id: "tbv", type: "textbox", x: 0, y: 0, w: 300, h: 80, fields: {}, format: {}, html: "Total: " }); renderCanvas(); return "tbv"; });
await p.click('.visual[data-id="tbv"] .tbx'); await p.click('.tbx-bar button[aria-label="Valor"]');
await p.click(".ix-dlg [data-ok]"); await p.waitForFunction(() => /data-measure=/.test(visual("tbv").html), null, { timeout: 60000 }); await settle();
const tv = await p.evaluate(() => ({ html: visual("tbv").html, text: document.querySelector('[data-id="tbv"] .tbx').innerText }));
check(/data-measure=/.test(tv.html) && /Total:\s*\S*\d/.test(tv.text), "Texto > Valor inserta una medida viva " + JSON.stringify(tv));
await p.evaluate(() => { page().visuals = page().visuals.filter((x) => x.id !== "tbv"); renderCanvas(); });

/* ---- Formato: eje secundario, sombrear área, etiquetas de serie, presentación ---- */
const fm = await p.evaluate(async () => {
  const d = page().visuals.find((x) => CARTESIAN.has(x.type)), m = S.model.measures.map((x) => ({ type: "measure", name: x.name }));
  const t = S.model.tables.find((x) => x.columns.some((c) => c.type === "text")), col = t.columns.find((c) => c.type === "text").name, g = [{ table: t.name, column: col }];
  const line = { id: "fmt-l", type: "line", x: 0, y: 0, w: 8, h: 6, fields: { groups: g, values: m.slice(0, 1), y2: m.slice(1, 2) }, format: { shade: { show: true }, serieslabels: { show: true } } };
  const tab = { id: "fmt-t", type: "table", x: 8, y: 0, w: 8, h: 6, fields: { groups: g, values: m.slice(0, 1) }, format: { layout: { pad: 9 } } };
  page().visuals = [line, tab]; renderCanvas(); IX.select(["fmt-l"], "fmt-l"); renderViz();
  return { secs: ["y2Axis", "shade", "serieslabels"].filter((id) => visualSections("line").some((s) => s.id === id)) };
});
await settle(1500);
const drawn = await p.evaluate(() => { const l = document.querySelector('[data-id="fmt-l"]'), td = document.querySelector('[data-id="fmt-t"] td'); return { area: l.querySelectorAll("path.mk").length, lbl: l.querySelectorAll(".serieslabel").length, pad: td?.style.paddingTop }; });
check(fm.secs.length === 3 && drawn.area >= 1 && drawn.lbl >= 1 && drawn.pad === "9px", "Formato: eje secundario, sombreado, etiquetas de serie y presentación " + JSON.stringify([fm, drawn]));
await p.click('#vizpane [data-fsub], #vizpane button[title*="ormato"], #vizpane [aria-label*="ormato"]').catch(() => {});
await settle(400);
await p.screenshot({ path: (process.argv[3] || ".") + "/formato.png" });

/* ---- Sinónimos y descripciones ---- */
await tab("Inicio"); await ribbon("prepia");
const mea = await p.evaluate(() => S.model.measures[0].name), home = await p.evaluate(() => S.model.measures[0].home);
await p.selectOption("#prep-table", home);
const row = p.locator(`.md-box tr[data-key="${mea}"]`);
await row.locator(".prep-desc").fill("Descripción de prueba"); await row.locator(".prep-syn").fill("facturación, ingresos"); await p.click("#prep-ok"); await settle(900);
const sy = await p.evaluate((n) => ({ m: (S.model.meta.measures || {})[n], q: MET.syns(n) }), mea);
check(sy.m?.desc === "Descripción de prueba" && sy.q.includes("ingresos"), "Preparación de datos para IA guarda descripción y sinónimos " + JSON.stringify(sy));
await tab("Modelado"); await ribbon("qnaconfig");
check((await p.locator("#prep-table").count()) === 1, "Configuración de Preguntas y respuestas abre los sinónimos");
await p.keyboard.press("Escape");

/* ---- Cambiar nombre de tabla ---- */
await p.reload(); await p.waitForSelector("#menutabs .mt"); await tab("Archivo"); await ribbon("sample");
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle();
const card = () => p.evaluate(() => [...document.querySelectorAll(".card-val")].map((e) => e.textContent).join("|"));
const antes = await card();
await p.locator("#fieldtree .thead", { hasText: /^Ventas$/ }).click({ button: "right" });
await p.locator(".ix-menu button", { hasText: /^Cambiar nombre$/ }).click();
await p.fill(".ix-dlg input", "Ventas netas"); await p.click(".ix-dlg [data-ok]"); await settle(2000);
const rn = await p.evaluate(() => ({ tables: S.model.tables.map((t) => t.name), rels: JSON.stringify(S.model.relationships || []), exprs: S.model.measures.map((m) => m.expression).join(" "), old: /"table":"Ventas"/.test(JSON.stringify(S.report)), errs: document.querySelectorAll(".visual .err, .visual .error").length }));
const despues = await card();
check(rn.tables.includes("Ventas netas") && !rn.tables.includes("Ventas") && !rn.old && !/(^|[^\w'])Ventas\[/.test(rn.exprs) && antes === despues && !rn.errs,
  "Cambiar nombre de tabla conserva medidas e informe " + JSON.stringify({ antes, despues, t: rn.tables, old: rn.old, errs: rn.errs }));

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
await b.close();
