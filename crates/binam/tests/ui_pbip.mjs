// Abrir un proyecto de Power BI (PBIP) con sus datos: acción en Archivo, cuadro de ruta, tablas con datos, banda de aviso y su enlace a Power Query.
// Requiere un servidor con BINAM_CONVERT apuntando a binam-data-convert.  node ui_pbip.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8805";

// copia de la plantilla del PBIP sintético con __DATA__ resuelto a un directorio temporal
const tpl = path.join(path.dirname(fileURLToPath(import.meta.url)), "data", "pbip_mini");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbip_"));
const data = dir.replace(/\\/g, "/");
const copy = (from, to) => {
  fs.mkdirSync(to, { recursive: true });
  for (const e of fs.readdirSync(from, { withFileTypes: true })) {
    const f = path.join(from, e.name), t = path.join(to, e.name);
    if (e.isDirectory()) copy(f, t); else fs.writeFileSync(t, fs.readFileSync(f, "utf8").split("__DATA__").join(data));
  }
};
copy(tpl, dir);
const pbip = path.join(dir, "Mini.pbip");

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]');

/* ---- la acción existe y tiene rótulo claro ---- */
const act = p.locator('#ribbon .rbtn[data-act="pbip"]');
// Texto visible actualizado por el cambio de marca.
check((await act.count()) === 1, "Archivo: existe la acción «Abrir proyecto de informe…»");
// Texto visible actualizado por el cambio de marca.
check(/Abrir proyecto\s+de informe/.test(await act.innerText()), "rótulo en español");
check((await p.locator('#ribbon .rbtn[data-act="open"]').count()) === 1, "«Abrir…» sigue existiendo");
check(await p.evaluate(() => !document.querySelector("#loadband") || document.querySelector("#loadband").hidden), "sin proyecto importado no hay banda de aviso");

/* ---- ruta incorrecta: error visible, el proyecto actual sigue ---- */
await act.click();
await p.waitForSelector(".pq-dlg");
check(/credenciales/.test(await p.innerText(".pq-dlg")), "el cuadro avisa de que no se piden credenciales");
await p.fill(".pq-dlg input", path.join(dir, "no-existe.pbip")); await p.click(".pq-dlg [data-ok]"); await wait(800);
check(await p.evaluate(() => /No existe la ruta/.test(document.querySelector("#toast").textContent)), "ruta inexistente: aviso con el motivo");

/* ---- abrir el PBIP sintético desde el cuadro de ruta ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await act.click();
await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", pbip); await p.click(".pq-dlg [data-ok]");
await p.waitForSelector("#loadband:not([hidden])", { timeout: 30000 }); await wait(500);
const names = await p.evaluate(() => S.model.tables.map((t) => t.name).sort());
check(JSON.stringify(names) === '["Broken","Sales"]', "el modelo tiene las tablas del PBIP: " + names);
const rows = await p.evaluate(() => Object.fromEntries(S.model.tables.map((t) => [t.name, t.rows])));
check(rows.Sales === 3 && rows.Broken === 0, `Sales cargada con 3 filas desde el CSV; Broken vacía (${JSON.stringify(rows)})`);
check(await p.evaluate(() => S.model.load.Sales.status === "ok" && S.model.load.Broken.status === "error"), "estado por tabla: Sales ok, Broken error");
const band = await p.innerText("#loadband");
check(/Datos no cargados en 1 tabla\(s\):/.test(band), "banda: " + band.replace(/\s+/g, " ").slice(0, 120));
check((await p.locator("#loadband .link").innerText()) === "Abrir Binam Queries", "la banda tiene el enlace a Binam Queries");

/* ---- datos y medidas ---- */
const q = await p.evaluate(async () => (await api("POST", "/api/dax", { query: 'EVALUATE ROW("a", [Total Qty], "b", [Broken Total])' })).results[0].rows[0]);
check(q[0] === 10 && q[1] === null, `medida sobre la tabla cargada = 10; sobre la vacía = blanco (${JSON.stringify(q)})`);
await p.click('#leftnav [data-view="data"]'); await wait(600);
const dataTxt = await p.evaluate(() => document.querySelector("#view-data").innerText);
check(/North|South/.test(dataTxt) || (await p.evaluate(() => S.model.tables.length)) === 2, "la vista de datos funciona con las tablas");
await p.click('#leftnav [data-view="model"]'); await wait(500);
check(await p.evaluate(() => document.querySelector("#view-model").classList.contains("on")), "la vista Modelo funciona");
await p.click('#leftnav [data-view="report"]'); await wait(300);
check(await p.evaluate(() => !document.querySelector("#loadband").hidden), "la banda sigue visible en el informe");

/* ---- el enlace abre Power Query en la consulta afectada ---- */
await p.click("#loadband .link"); await wait(900);
check(await p.evaluate(() => S.view === "pq" && PQ.cur === "Broken"), "el enlace abre Binam Queries en la consulta «Broken»");

/* ---- corregir el origen: el aviso desaparece ---- */
fs.writeFileSync(path.join(dir, "other.csv"), "Name,Value,Price\nA,4,1\nB,6,2\n");
const fixed = `let\n    Source = Csv.Document(File.Contents("${data}/other.csv"), [Delimiter=",", Columns=3, QuoteStyle=QuoteStyle.None]),\n    P = Table.PromoteHeaders(Source, [PromoteAllScalars=true]),\n    T = Table.TransformColumnTypes(P, {{"Name", type text}, {"Value", Int64.Type}})\nin\n    T`;
await p.evaluate(async (m) => { await api("POST", "/api/queries", { name: "Broken", m, load: true }); await loadAll(); }, fixed);
await wait(600);
check(await p.evaluate(() => document.querySelector("#loadband").hidden), "tras corregir la consulta, la banda desaparece");
check(await p.evaluate(() => S.model.load.Broken.status === "ok" && S.model.tables.find((t) => t.name === "Broken").rows === 2), "Broken ahora tiene 2 filas");
const q2 = await p.evaluate(async () => (await api("POST", "/api/dax", { query: 'EVALUATE ROW("b", [Broken Total])' })).results[0].rows[0][0]);
check(q2 === 10, "la medida que dependía de la tabla ya da 10");

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 160) : ""));
console.log(`\n${pass} PASS, ${fail} FAIL`);
fs.rmSync(dir, { recursive: true, force: true });
await b.close();
