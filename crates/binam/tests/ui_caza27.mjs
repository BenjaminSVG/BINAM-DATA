// Fallos de la caza del 27-12 (importar datos, medidas, tablas y filtros).  node ui_caza27.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const work = path.resolve(out, "caza27_work"); fs.mkdirSync(work, { recursive: true });
const put = (name, data) => { const f = path.join(work, name); fs.writeFileSync(f, data); return f; };
const files = {
  tres: put("tres.csv", "Id;Precio;Cliente\n1;10,5;Ana\n2;2,5;Luis\n3;100;José\n"),
  grupo: put("grupo.csv", "Id;Monto\n1;1.234,50\n2;0,50\n"),
  miles: put("miles.csv", "Id;Ventas\n1;1.234\n2;5\n3;6\n"),
  punto: put("punto.csv", "Id;V\n1;12.5\n2;0.500\n"),
  may: put("may.csv", "Total,total\n10,1\n20,2\n"),
  tarde: put("tarde.csv", "v\n" + Array.from({ length: 1200 }, (_, i) => (i === 1100 ? "texto" : "1")).join("\n") + "\n"),
  vacio: put("vacio.csv", ""),
  ansi: put("ansi.csv", Buffer.from("Ciudad,Año,Monto\nPeñaflor,2026,1\nÑuñoa,2026,2\n", "latin1")),
  json: put("tipos.json", '[{"a":1},{"a":2,"b":"solo en 2"},{"a":3,"c":true}]'),
  roto: put("roto.json", '[{"a":1},{"a":'),
};

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const step = async (name, fn) => {
  try { await fn(); } catch (e) { check(false, name + ": " + String(e.message).split("\n")[0]); }
  await p.evaluate(() => { document.querySelectorAll(".mdl-modal,.mdl-menu,.pq-back").forEach((x) => x.remove()); setView("report"); }).catch(() => {});
};
const settle = (ms = 500) => p.waitForTimeout(ms);
const preview = async (kind, file) => {
  await p.click('#menutabs [data-tab="Inicio"]'); await p.click('.rbtn[data-act="getdata"]');
  await p.locator(".mdl-menu button", { hasText: kind }).first().click(); await settle(300);
  if (await p.locator("#gdf-path").count() === 0) { // origen fuera del menú corto: ventana completa
    await p.locator(".mdl-modal").getByText(kind, { exact: true }).first().click();
    const c = p.locator(".mdl-modal button", { hasText: /^Conectar$/ }); if (await c.count()) await c.click();
  }
  await p.fill("#gdf-path", file); await p.click("#gdf-next");
  await settle(1200);
};
const load = async () => { await p.click("#gdf-load"); await p.waitForFunction(() => !document.querySelector(".mdl-modal"), null, { timeout: 30000 }); await settle(2000); };
const csv = async (file) => { await preview("Texto o CSV", file); await load(); };
const api = (method, u, body) => p.evaluate(async ([m, u, body]) => (await window.api(m, u, body)), [method, u, body]);
const model = () => api("GET", "/api/model");
const dax = async (home, expression) => (await api("POST", "/api/measures/validate", { home, expression }));
const num = async (home, expression) => { const r = await dax(home, expression); return r.ok ? r.value : String(r.error); };
const reload = async () => { await p.evaluate(async () => { S.model = await window.api("GET", "/api/model"); renderAll(); }); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");

await step("coma decimal", async () => {
  await csv(files.tres);
  check((await num("tres", "SUM(tres[Precio])")) === 113, "CSV es-ES: «10,5» se carga como decimal (suma 113)");
  await csv(files.grupo);
  check((await num("grupo", "SUM(grupo[Monto])")) === 1235, "CSV es-ES: «1.234,50» usa el punto de miles");
  await csv(files.miles);
  check((await num("miles", "SUM(miles[Ventas])")) === 1245, "CSV es-ES: «1.234» son mil doscientos treinta y cuatro");
  await csv(files.punto);
  check((await num("punto", "SUM(punto[V])")) === 13, "CSV con decimales de punto se sigue leyendo como decimal");
});

await step("mayúsculas", async () => {
  await csv(files.may);
  check((await num("may", "SUM(may[Total])")) === 30 && (await num("may", "SUM(may[total_1])")) === 3, "encabezados que solo difieren en mayúsculas: la segunda pasa a «total_1»");
});

await step("JSON", async () => {
  await preview("Web", files.json).catch(() => {});
  await p.evaluate(() => document.querySelectorAll(".mdl-modal,.mdl-menu").forEach((x) => x.remove()));
  await p.evaluate(async (f) => { await HOME.commit([{ name: "tipos", m: FMT.M.json(`File.Contents(${mStr(f)})`) }], false); }, files.json);
  await settle(1500);
  const t = (await model()).tables.find((t) => t.name === "tipos");
  check(!!t && t.columns.map((c) => c.name).join() === "a,b,c", "JSON: aparecen las claves de todos los registros (" + (t && t.columns.map((c) => c.name).join()) + ")");
});

await step("valor no convertible", async () => {
  await csv(files.tarde);
  const note = await p.locator("#toast").innerText();
  check((await num("tarde", "SUM(tarde[v])")) === 1199, "un valor no convertible queda en blanco y la suma funciona");
  check(/1 error/.test(note), "la carga avisa de «1 error» (" + note + ")");
});

await step("CSV vacío", async () => {
  await preview("Texto o CSV", files.vacio);
  const disabled = (await p.locator("#gdf-load").count()) === 0 || (await p.locator("#gdf-load").isDisabled());
  check(disabled && (await p.locator("#gdf-err").innerText()).length > 0, "CSV vacío: error claro y sin «Cargar»");
  await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()));
  // una consulta sin columnas ya guardada no puede bloquear las demás cargas
  await api("POST", "/api/queries", { name: "hueco", m: '#table({}, {})', load: false });
  await reload();
  await p.evaluate(() => loadFromModel(true));
  await csv(put("despues.csv", "x\n1\n2\n"));
  check((await num("despues", "SUM(despues[x])")) === 3, "tras una consulta sin columnas se siguen cargando otras tablas");
  await api("DELETE", "/api/queries?name=hueco"); await reload(); await p.evaluate(() => loadFromModel(true));
});

await step("ANSI", async () => {
  await preview("Texto o CSV", files.ansi);
  const grid = await p.locator(".gdf-grid").innerText();
  check((await p.locator("#gdf-enc").inputValue()) === "1252" && grid.includes("Peñaflor") && grid.includes("Año"), "CSV ANSI: se detecta 1252 (acentos y ñ)");
  await load();
  check((await model()).tables.find((t) => t.name === "ansi").columns.some((c) => c.name === "Año"), "CSV ANSI: la columna «Año» se carga bien");
});

await step("fecha y fecha-hora", async () => {
  await p.evaluate(async () => { await HOME.commit([{ name: "horas", m: '#table({"h"}, {{#datetime(2026,1,1,13,30,0)}, {#date(2026,6,15)}})' }], false); });
  await settle(1500);
  const t = (await model()).tables.find((t) => t.name === "horas");
  check(t.columns[0].type === "date", "columna de fecha-hora con alguna medianoche: sigue siendo Fecha/Hora (" + t.columns[0].type + ")");
});

await step("errores en español", async () => {
  await preview("Web", files.roto).catch(() => {});
  await p.evaluate(() => document.querySelectorAll(".mdl-modal,.mdl-menu").forEach((x) => x.remove()));
  const msg = await p.evaluate(async (f) => { try { await window.api("POST", "/api/m/run", { m: `Json.Document(File.Contents(${mStr(f)}))` }); return ""; } catch (e) { return e.message; } }, files.roto);
  check(/JSON/.test(msg) && !/We found|while parsing/.test(msg), "JSON cortado: mensaje en español (" + msg + ")");
  const cellText = await p.evaluate(() => (window.gdfCell ? gdfCell({ error: "Invalid cell value '#DIV/0!'." }, "col") : "sin función"));
  check(cellText === "Error", "vista previa: una celda con error se ve como «Error» (" + cellText + ")");
});

await step("renombrar medida", async () => {
  await api("POST", "/api/measures", { name: "Total", home: "tres", expression: "SUM(tres[Precio])" });
  await reload();
  await p.evaluate(() => { S.sel = null; addField({ kind: "measure", name: "Total" }); });
  await settle(1000);
  const id = await p.evaluate(() => S.sel);
  await p.evaluate(() => editMeasure("Total"));
  await p.fill("#fb-name", "Total nuevo"); await p.press("#fb-name", "Enter");
  await settle(2000);
  const st = await p.evaluate((id) => { const v = page().visuals.find((v) => v.id === id); return { names: v.fields.values.map((f) => f.name), text: document.querySelector("#canvas").innerText }; }, id);
  check(st.names.join() === "Total nuevo" && !/no existe/.test(st.text), "renombrar una medida actualiza los visuales (" + st.names.join() + ")");
  await settle(800);
  const rep = await api("GET", "/api/report");
  check(JSON.stringify(rep).includes("Total nuevo") && !JSON.stringify(rep).includes('"name":"Total"'), "el informe guardado usa el nombre nuevo");
});

await step("eliminar medida", async () => {
  await api("POST", "/api/measures", { name: "Sobra", home: "tres", expression: "1" });
  await reload();
  await p.locator("#fieldtree .field.measure", { hasText: "Sobra" }).click({ button: "right" });
  await p.locator(".mdl-menu button, .ix-menu button, [role=menuitem]", { hasText: "Eliminar del modelo" }).first().click({ timeout: 3000 });
  await p.locator(".pq-back [data-ok], .mdl-modal button.primary, dialog button.primary").first().click({ timeout: 3000 }).catch(() => {});
  await settle(1500);
  check(!(await model()).measures.some((m) => m.name === "Sobra"), "«Eliminar del modelo» borra la medida");
});

await step("eliminar tabla", async () => {
  await p.evaluate(() => { S.dataTable = "tres"; setView("data"); });
  await settle(800);
  await p.click(".dv-del");
  await settle(1500);
  await p.evaluate(async () => { S.model = await window.api("POST", "/api/refresh"); renderAll(); });
  const m = await model();
  check(!m.tables.some((t) => t.name === "tres") && !m.queries.some((q) => q.name === "tres") && !m.measures.some((x) => x.home === "tres"), "la tabla eliminada no vuelve con «Actualizar» ni deja medidas");
});

await step("pestaña Modelo", async () => {
  await p.evaluate(() => setView("model"));
  await p.click('#dtabs button[data-dtab="model"]');
  await p.evaluate(() => setView("data"));
  await settle(500);
  check((await p.locator("#fieldtree .mnode").count()) === 0 && (await p.locator("#fieldtree .field").count()) > 0, "Vista de tabla muestra tablas y campos, no el árbol del modelo");
});

await step("filtros", async () => {
  await p.evaluate(() => setView("report"));
  await api("POST", "/api/queries", { name: "dias", m: 'Table.TransformColumnTypes(#table({"Fecha", "n"}, {{"2025-12-31", 1}, {"2026-01-15", 2}, {"2026-02-01", 3}}), {{"Fecha", type date}, {"n", Int64.Type}})', load: true });
  await reload();
  await p.evaluate(() => { S.sel = null; page().filters = [{ table: "dias", column: "Fecha", kind: "basic", values: ["2025-12-31"] }]; saveReport(); renderViz(); M5.pane(); });
  await p.evaluate(() => { const pane = document.querySelector("#pane-filters"); pane.hidden = false; pane.classList.remove("collapsed", "closed"); M5.pane(); });
  const card = p.locator('.fcard[data-field="dias.Fecha"]');
  await card.locator(".fc-h").click();
  await card.locator(".fc-type").selectOption("adv");
  const sum = await card.locator(".fc-s").innerText();
  check(!/todos/.test(sum) && /2025/.test(sum), "cambiar el tipo sin aplicar no dice «es (todos)» (" + sum + ")");
  await card.locator(".fc-op1").selectOption("gt");
  await card.locator(".fc-val1").fill("2026-01-15");
  await card.locator(".fc-apply").click();
  await settle(800);
  const after = await card.locator(".fc-s").innerText();
  check(after.includes("15/01/2026") || after.includes("15/1/2026"), "el resumen de un filtro de fecha usa el formato regional (" + after + ")");
});

await step("matriz por fecha", async () => {
  await p.evaluate(() => { page().filters = []; S.sel = null; const v = addVisual("matrix"); addField({ kind: "column", table: "dias", column: "Fecha", type: "date" }, v); addField({ kind: "column", table: "dias", column: "n", type: "number" }, v); });
  await settle(1500);
  const text = await p.locator("#canvas table.matrix").innerText();
  check(!/\d{4}-\d\d-\d\d/.test(text) && /2026/.test(text), "matriz por fecha: encabezados en formato regional");
});

await step("errores DAX en español", async () => {
  const msg = await p.evaluate(async () => { try { await window.api("POST", "/api/dax", { query: 'EVALUATE SUMMARIZECOLUMNS("a" 1)' }); return ""; } catch (e) { return e.message; } });
  check(/se esperaba «,» o «\)»/.test(msg) && !/expected|in call to/.test(msg), "error de sintaxis DAX en español (" + msg + ")");
  const other = await p.evaluate(() => ["VAR name expected", "= expected in MEASURE", ") expected", "RETURN expected", 'unexpected Some(Op(\"+\"))'].map(engineMessage));
  check(other.every((m) => !/expected|unexpected/.test(m)), "resto de errores del analizador traducidos (" + other.join(" | ") + ")");
});

await step("registro de errores", async () => {
  const sent = [];
  p.on("request", (r) => r.url().endsWith("/api/errores/js") && sent.push(r.postData()));
  await p.evaluate(() => window.dispatchEvent(new ErrorEvent("error", { message: "ResizeObserver loop completed with undelivered notifications." })));
  await settle(500);
  check(!sent.length, "el aviso de ResizeObserver no se anota como error");
  await p.evaluate(() => window.dispatchEvent(new ErrorEvent("error", { message: "boom" })));
  await settle(500);
  check(sent.length === 1, "un error de verdad se sigue anotando");
});

await step("unidades en inglés", async () => {
  check((await p.evaluate(() => fmt(2730000))).endsWith(" mill."), "en español las unidades no cambian");
  const en = await ctx.newPage();
  await en.addInitScript(() => localStorage.setItem("binam.lang", "en"));
  await en.goto(url);
  await en.waitForSelector("#menutabs .mt");
  const out = await en.evaluate(() => [fmt(2730000), PBIFMT.format(200000, "#,0", "en-US", "auto")].concat(UNIT.k[1], UNIT.m[1], UNIT.b[1]));
  check(/^2[.,]73M$/.test(out[0]) && out.slice(2).join() === "K,M,bn", "en inglés salen K, M, bn (" + out.join(" ") + ")");
  await en.close();
});

check(!errors.length, "sin errores de página " + errors.join(" | ").slice(0, 300));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
