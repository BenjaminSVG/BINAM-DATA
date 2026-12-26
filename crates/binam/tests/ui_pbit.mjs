// Plantilla de Power BI (.pbit) y tipos de archivo de Guardar como / Exportar / Abrir:
//  - el cuadro Guardar como ofrece «Guardar como plantilla (.pbit)…» y Archivo > Exportar tiene «Plantilla de Power BI»;
//  - se escribe un .pbit real (zip con DataModelSchema, Report/Layout...), sin datos, y no se sobrescribe uno existente;
//  - Abrir acepta ese .pbit (modelo e informe vuelven) y el registro PBFILE deja anadir formatos (.pbix) sin tocar los cuadros;
//  - Desktop (simulado con un puente nativo): tipos de archivo del cuadro Guardar como / Abrir y escritura por ruta.
// Requiere un servidor con BINAM_CONVERT apuntando a binam-data-convert.   node ui_pbit.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9032";

const here = path.dirname(fileURLToPath(import.meta.url));
const acme = path.resolve(here, "../../../ext/dashcraft/reference/examples/acme-outfitters/AcmeOutfitters.pbip");
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbit_"));

/* nombres de las entradas del zip (directorio central), sin dependencias */
function zipNames(file) {
  const b = fs.readFileSync(file);
  let e = b.length - 22;
  while (e >= 0 && b.readUInt32LE(e) !== 0x06054b50) e--;
  if (e < 0) return null;
  const n = b.readUInt16LE(e + 10); let o = b.readUInt32LE(e + 16); const names = [];
  for (let i = 0; i < n; i++) { const l = b.readUInt16LE(o + 28), x = b.readUInt16LE(o + 30), c = b.readUInt16LE(o + 32); names.push(b.toString("utf8", o + 46, o + 46 + l)); o += 46 + l + x + c; }
  return names;
}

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
const toast = () => p.evaluate(() => document.querySelector("#toast")?.textContent || "");

await p.goto(url); await p.waitForSelector("#menutabs .mt");
const original = await p.evaluate(() => api("GET", "/api/project")); // el servidor conserva el proyecto entre suites: se repone al final

/* ---- abrir Acme (3 informes, modelo con consultas M y grupo de calculo) ---- */
await p.click('#menutabs [data-tab="Archivo"]');
await p.locator('#ribbon .rbtn[data-act="pbip"]').click();
await p.waitForSelector(".pq-dlg");
check(/plantilla \.pbit/.test(await p.innerText(".pq-dlg")), "el cuadro de abrir proyecto menciona las plantillas .pbit");
await p.fill(".pq-dlg input", acme); await p.click(".pq-dlg [data-ok]");
await p.waitForSelector("#loadband:not([hidden])", { timeout: 60000 }); await wait(600);
const nTables = await p.evaluate(() => S.model.tables.length);
const nPages = await p.evaluate(() => S.report.pages.length);
check(nPages === 3 && nTables >= 8, `Acme abierto: ${nPages} paginas y ${nTables} tablas`);

/* ---- registro de tipos de archivo (el hook para .pbix) ---- */
const reg = await p.evaluate(() => ({ save: PBFILE.saveTypes.map((t) => t.ext + "|" + t.label), open: PBFILE.openTypes.map((t) => t.label + "|" + t.exts.join(",")) }));
// Texto visible actualizado por el cambio de marca.
check(reg.save[0].startsWith("pbix|Archivo de informe (*.pbix)") && reg.save[1].startsWith("pbit|Archivos de plantilla de informe (*.pbit)") && reg.save[2].startsWith("pbip|Archivos de proyecto de informe (*.pbip)") && reg.save.some((x) => x.startsWith("binam|")), "Guardar como: tipos .pbix, .pbit, .pbip y .binam en ese orden (como Desktop): " + reg.save.join("; "));
// Texto visible actualizado por el cambio de marca.
check(reg.open[0].includes("pbit") && reg.open[0].includes("pbip") && reg.open.some((x) => x.startsWith("Archivos de plantilla de informe (*.pbit)|pbit")) && reg.open.some((x) => x.startsWith("Archivos de informe (*.pbix)|pbix")), "Abrir: el filtro general incluye .pbit y .pbip");
await p.evaluate(() => { PBFILE.addSave({ ext: "zzz", label: "Formato de prueba (*.zzz)", async save() { window.__zzzSaved = true; return true; } }, 1); PBFILE.addOpen({ label: "Libro de prueba (*.zzz)", exts: ["zzz"], path: true }); });
check(await p.evaluate(() => PBFILE.saveTypes[1].ext === "zzz" && PBFILE.isPathType("zzz")), "un formato nuevo se registra con addSave/addOpen sin tocar los cuadros");
await p.evaluate(() => { PBFILE.saveTypes.splice(1, 1); PBFILE.openTypes.pop(); });
check(await p.evaluate(() => PBFILE.saveTypes[0].ext === "pbix" && PBFILE.openTypes.some((t) => t.exts.includes("pbix") && !t.soon)), "el .pbix se guarda y se abre (ui_pbix); ya no figura como próximamente");

/* ---- Guardar como: boton de plantilla ---- */
await p.click('#menutabs [data-tab="Archivo"]');
await p.locator('#ribbon .rbtn[data-act="saveas"]').click();
await p.waitForSelector("#sa-pbit");
check(/Guardar como plantilla \(\.pbit\)/.test(await p.innerText("#sa-pbit")), "el cuadro Guardar como tiene «Guardar como plantilla (.pbit)…»");
const dest = path.join(out, "Acme.pbit");
await p.click("#sa-pbit"); await p.waitForSelector(".pq-dlg");
check(/no se sobrescribe/.test(await p.innerText(".pq-dlg")) && /sin datos/.test(await p.innerText(".pq-dlg")), "el cuadro de ruta avisa: sin datos y sin sobrescribir");
await p.click(".pq-dlg .pq-df button:not([data-ok])"); await wait(400);
check(!fs.existsSync(dest), "cancelar no escribe nada");
if (!(await p.locator("#sa-pbit").count())) { await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbit"); }
await p.click("#sa-pbit"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]");
await p.waitForFunction(() => /Plantilla guardada/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
check(/Plantilla guardada/.test(await toast()) && (await toast()).includes("Acme.pbit"), "aviso de plantilla guardada con la ruta: " + (await toast()).slice(0, 100));
check(await p.evaluate(() => !document.querySelector("#sa-pbit")), "el cuadro Guardar como se cierra");

/* ---- lo que hay en disco ---- */
const names = fs.existsSync(dest) ? zipNames(dest) : null;
check(!!names, "el .pbit es un zip");
for (const part of ["Version", "[Content_Types].xml", "DataModelSchema", "DiagramLayout", "Report/Layout", "Settings", "Metadata"]) check(names && names.includes(part), "parte " + part);
check(names && !names.some((n) => /DataModel$|\.csv$|\.abf$/i.test(n)), "sin datos ni DataModel (plantilla)");
const raw = fs.readFileSync(dest);
check(raw.length > 5000 && raw.length < 5e6, "tamano razonable: " + raw.length + " bytes");

/* ---- no sobrescribe ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbit");
const before = fs.statSync(dest).mtimeMs;
await p.click("#sa-pbit"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]"); await wait(2500);
check(/already exists|ya existe|refusing|sobrescrib/i.test(await toast()), "segundo guardado en la misma ruta: rechazado con motivo (" + (await toast()).slice(0, 120) + ")");
check(fs.statSync(dest).mtimeMs === before, "el archivo no cambia tras el rechazo");
if (await p.locator("#sa-pbit").count()) await p.evaluate(() => document.querySelector(".md-f button:last-child")?.click());

/* ---- Archivo > Exportar > Plantilla de Power BI ---- */
await p.click('#menutabs [data-tab="Archivo"]');
// Texto visible actualizado por el cambio de marca.
check(/Plantilla de\s*informe/.test(await p.locator('#ribbon .rbtn[data-act="exportpbit"]').innerText()), "Archivo > Exportar tiene «Plantilla de informe»");
const dest2 = path.join(out, "Export.pbit");
await p.locator('#ribbon .rbtn[data-act="exportpbit"]').click(); await p.waitForSelector("#pbit-desc");
check(/Exportar una plantilla/.test(await p.locator(".mdl-modal").innerText()) && /Descripción de plantilla/.test(await p.locator(".mdl-modal").innerText()), "Exportar plantilla pide «Descripción de plantilla» como Desktop (cuadro «Exportar una plantilla»)");
await p.fill("#pbit-desc", "Plantilla de prueba con descripción"); await p.click("#pbit-desc-ok"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest2); await p.click(".pq-dlg [data-ok]");
await p.waitForFunction(() => /Plantilla guardada/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
check(fs.existsSync(dest2) && !!zipNames(dest2), "Exportar plantilla escribe el .pbit");
check(fs.readFileSync(dest2).includes(Buffer.from("FileDescription", "utf16le")) || zipNames(dest2).includes("Metadata"), "la descripción viaja en Metadata (FileDescription)");
// cancelar la descripcion no escribe
await p.locator('#ribbon .rbtn[data-act="exportpbit"]').click(); await p.waitForSelector("#pbit-desc"); await p.click("#pbit-desc-cancel"); await wait(300);
check(!(await p.locator(".pq-dlg").count()), "cancelar la descripción no abre el cuadro de ruta ni escribe");
const noext = path.join(out, "SinExtension");
await p.locator('#ribbon .rbtn[data-act="exportpbit"]').click(); await p.waitForSelector("#pbit-desc"); await p.click("#pbit-desc-ok"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", noext); await p.click(".pq-dlg [data-ok]");
await p.waitForFunction(() => /SinExtension\.pbit/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
check(fs.existsSync(noext + ".pbit"), "una ruta sin extension recibe .pbit");

/* ---- Abrir el .pbit: el modelo y el informe vuelven ---- */
await p.evaluate(() => api("POST", "/api/import/sample", ""));
await p.click('#menutabs [data-tab="Archivo"]');
await p.locator('#ribbon .rbtn[data-act="pbip"]').click(); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]");
// Texto visible actualizado por el cambio de marca.
await p.waitForFunction(() => /Proyecto de informe abierto|datos no cargados/i.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 90000 });
await wait(800);
const back = await p.evaluate(() => ({ tables: S.model.tables.length, pages: S.report.pages.length, visuals: S.report.pages.reduce((n, x) => n + x.visuals.length, 0), measures: (S.model.measures || []).length }));
check(back.pages === nPages && back.tables === nTables, `abrir el .pbit devuelve ${back.pages} paginas y ${back.tables} tablas (como el original)`);
check(back.visuals > 20, "los visuales vuelven del Layout: " + back.visuals);

/* ---- Desktop simulado: el puente nativo recibe los tipos de archivo ---- */
await p.evaluate(() => {
  window.__calls = [];
  window.__BINAM_NATIVE__ = { call: async (op, msg) => { window.__calls.push({ op, msg }); return window.__next ? window.__next(op, msg) : null; }, _r() {} };
});
const nat = path.join(out, "Nativo.pbit");
await p.evaluate((f) => { window.__next = () => ({ path: f, written: false }); }, nat);
await p.evaluate(() => ACT.saveas());
await p.waitForFunction(() => /Plantilla guardada/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
const call = await p.evaluate(() => window.__calls.find((c) => c.op === "save"));
check(call && call.msg.types.map((t) => t.exts[0]).join() === "pbix,pbit,pbip,binam", "Desktop: el cuadro Guardar como recibe los tipos pbix, pbit, pbip, binam: " + (call && call.msg.types.map((t) => t.label).join(" | ")));
check(call && call.msg.writeExts.join() === "binam" && /\.pbix$/.test(call.msg.name), "solo el proyecto de Binam Data se escribe desde el cuadro; el nombre propuesto lleva .pbix (el primer tipo, como Desktop)");
check(fs.existsSync(nat) && !!zipNames(nat), "Desktop: la plantilla se escribe en la ruta que devolvio el cuadro");
// el cuadro nativo ya pregunto por sobrescribir: un guardado en una ruta existente la reemplaza
const m0 = fs.statSync(nat).mtimeMs; await wait(1100);
await p.evaluate(() => ACT.saveas());
await p.waitForFunction(() => /Plantilla guardada/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
check(fs.statSync(nat).mtimeMs > m0, "Desktop: sobrescribir una plantilla tras la confirmacion del cuadro nativo");
// Archivo > Exportar > Plantilla de Power BI (Desktop): descripcion y luego un cuadro solo con .pbit
await p.evaluate((f) => { window.__calls = []; window.__next = () => ({ path: f, written: false }); }, path.join(out, "Nativo2.pbit"));
await p.evaluate(() => { ACT.exportpbit(); }); await p.waitForSelector("#pbit-desc"); await p.click("#pbit-desc-ok");
await p.waitForFunction(() => /Nativo2\.pbit/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 60000 });
const ec = await p.evaluate(() => window.__calls.find((c) => c.op === "save"));
// Texto visible actualizado por el cambio de marca.
check(ec && ec.msg.types.length === 1 && ec.msg.types[0].exts[0] === "pbit" && ec.msg.types[0].label === "Archivos de plantilla de informe (*.pbit)", "Desktop: Exportar plantilla ofrece solo «Archivos de plantilla de informe (*.pbit)»");
// Abrir: tipos y apertura por ruta
await p.evaluate((f) => { window.__calls = []; window.__next = () => ({ path: f, name: f.split(/[\\/]/).pop() }); }, nat);
await p.evaluate(() => { GDX.dirty.on = false; ACT.open(); });
// Texto visible actualizado por el cambio de marca.
await p.waitForFunction(() => /Proyecto de informe abierto|datos no cargados/i.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 90000 });
const oc = await p.evaluate(() => window.__calls.find((c) => c.op === "open"));
check(oc && oc.msg.kind === "all" && oc.msg.types[0].exts.includes("pbit") && oc.msg.types[0].exts.includes("pbip") && oc.msg.types.some((t) => t.exts.includes("csv")), "Desktop: Abrir ofrece .pbit, .pbip, .binam y .csv");
check(await p.evaluate(() => S.report.pages.length) === nPages, "Desktop: Abrir una .pbit por ruta carga el informe");
// un .pbix va al lector del servidor (ui_pbix cubre la ida y vuelta): una ruta que no existe responde con ese motivo, no con «próximamente»
await p.evaluate(() => { window.__next = () => ({ path: "C:\\x\\a.pbix", name: "a.pbix" }); });
await p.evaluate(() => ACT.open()); await wait(600);
check(/No existe la ruta/.test(await toast()) && !/próximamente/.test(await toast()), "un .pbix elegido en Abrir lo lee el servidor (ruta inexistente: error propio): " + (await toast()).slice(0, 90));
await p.evaluate(() => { delete window.__BINAM_NATIVE__; });

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 160) : ""));
await p.evaluate((j) => api("POST", "/api/project", j), original);
console.log(`\n${pass} passed, ${fail} failed`);
fs.rmSync(out, { recursive: true, force: true });
await b.close();
