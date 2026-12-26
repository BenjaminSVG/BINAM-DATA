// F5: aviso de confianza al abrir un PBIP cuyas consultas leen fuera de su carpeta (decision 3) y token de sesion de la API.
// Requiere un servidor con BINAM_CONVERT.  node ui_trust.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8805";

// proyecto en `proj`, CSV en `ext` (fuera de la carpeta del proyecto)
const tpl = path.join(path.dirname(fileURLToPath(import.meta.url)), "data", "pbip_mini");
const base = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_trust_"));
const proj = path.join(base, "proj"), ext = path.join(base, "externo");
fs.mkdirSync(ext, { recursive: true });
const copy = (from, to) => {
  fs.mkdirSync(to, { recursive: true });
  for (const e of fs.readdirSync(from, { withFileTypes: true })) {
    const f = path.join(from, e.name);
    if (e.isDirectory()) copy(f, path.join(to, e.name));
    else if (e.name.endsWith(".csv")) fs.writeFileSync(path.join(ext, e.name), fs.readFileSync(f));
    else fs.writeFileSync(path.join(to, e.name), fs.readFileSync(f, "utf8").split("__DATA__").join(ext.replaceAll(String.fromCharCode(92), "/")));
  }
};
copy(tpl, proj);
// la consulta Broken pasa a tener la ruta calculada en ejecucion (Text.Combine): el aviso debe mostrar
// «(ruta calculada)» y avisar de que puede leer cualquier archivo
{
  const bt = path.join(proj, "Mini.SemanticModel", "definition", "tables", "Broken.tmdl");
  const extSlash = ext.replaceAll(String.fromCharCode(92), "/");
  const txt = fs.readFileSync(bt, "utf8");
  const before = `File.Contents("${extSlash}/missing/other-machine.csv")`;
  if (!txt.includes(before)) throw new Error("no se encontro la ruta de Broken.tmdl para hacerla dinamica");
  fs.writeFileSync(bt, txt.replace(before, `File.Contents(Text.Combine({"${extSlash}/missing/other-machine.csv"}))`));
}
const pbip = path.join(proj, "Mini.pbip");

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
await p.goto(url); await p.waitForSelector("#menutabs .mt");
const tables = () => p.evaluate(() => S.model.tables.map((t) => t.name).sort());
const before = await tables();

/* ---- token de sesion: la ventana lo tiene (cookie HttpOnly), un cliente sin cookie no ---- */
check(await p.evaluate(() => !/binam_session/.test(document.cookie)), "la cookie de sesion es HttpOnly: el script de la pagina no la lee");
const anon = await b.newContext();
const r401 = await anon.request.get(url + "/api/model");
check(r401.status() === 401, "sin token la API responde 401 (" + r401.status() + ")");
check(!/Ventas|tables/.test(await r401.text()), "la respuesta 401 no trae datos");
check((await anon.request.get(url + "/")).status() === 200, "la pagina se sirve sin token (no lleva datos)");
await anon.close();

/* ---- abrir un PBIP con rutas externas: aviso, sin datos hasta confirmar ---- */
const open = async () => { await p.click('#menutabs [data-tab="Archivo"]'); await p.click('#ribbon .rbtn[data-act="pbip"]'); await p.waitForSelector(".pq-dlg"); await p.fill(".pq-dlg input", pbip); await p.click(".pq-dlg [data-ok]"); };
await open();
await p.waitForSelector("#trust-list", { timeout: 30000 });
const listed = (await p.locator("#trust-list li").allInnerTexts()).join(" ").replaceAll(String.fromCharCode(92), "/").toLowerCase();
check(listed.includes(ext.replaceAll(String.fromCharCode(92), "/").toLowerCase()), "el cuadro lista la ruta externa: " + listed.replace(/\s+/g, " ").slice(0, 120));
check(/\(ruta calculada\)/.test(listed), "el cuadro lista la ruta calculada en ejecucion");
check(/puede leer cualquier archivo/.test(listed), "las rutas dinamicas avisan de que pueden leer cualquier archivo");
check((await p.locator("#trust-ok").innerText()).startsWith("Confirmar") && (await p.locator("#trust-cancel").innerText()) === "Cancelar", "botones Confirmar y Cancelar");
check(await p.evaluate(() => document.activeElement && document.activeElement.id === "trust-cancel"), "el foco inicial es Cancelar (Intro no confirma)");
check(JSON.stringify(await tables()) === JSON.stringify(before), "con el cuadro abierto no se ha abierto ni cargado nada");

/* Cancelar: nada se abre */
await p.click("#trust-cancel"); await wait(600);
check(JSON.stringify(await tables()) === JSON.stringify(before), "Cancelar: el proyecto sigue siendo el de antes");
check(await p.evaluate(() => /cancelada/.test(document.querySelector("#toast").textContent)), "Cancelar: aviso de apertura cancelada");

/* Escape = cancelar */
await open(); await p.waitForSelector("#trust-list"); await p.keyboard.press("Escape"); await wait(600);
check(JSON.stringify(await tables()) === JSON.stringify(before), "Escape: tampoco se abre");

/* Confirmar: se abre y se cargan los datos */
await open(); await p.waitForSelector("#trust-list"); await p.click("#trust-ok");
await p.waitForFunction(() => S.model.tables.some((t) => t.name === "Sales"), null, { timeout: 30000 }); await wait(500);
const rows = await p.evaluate(() => Object.fromEntries(S.model.tables.map((t) => [t.name, t.rows])));
check(rows.Sales === 3, "Confirmar: Sales cargada con 3 filas desde el CSV externo (" + JSON.stringify(rows) + ")");
check((await p.locator("#trust-list").count()) === 0, "el cuadro se cierra");

// apertura real de la copia con un visual desconocido: los avisos salen del conversor
{
  const write = (rel, j) => { const f = path.join(proj, "Mini.Report", rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, JSON.stringify(j)); };
  write("definition.pbir", { version: "4.0", datasetReference: { byPath: { path: "../Mini.SemanticModel" } } });
  write("definition/version.json", { version: "2.0.0" });
  write("definition/report.json", { themeCollection: {} });
  write("definition/pages/pages.json", { pageOrder: ["p1"], activePageName: "p1" });
  write("definition/pages/p1/page.json", { name: "p1", displayName: "P", displayOption: "FitToPage", height: 720, width: 1280 });
  write("definition/pages/p1/visuals/raro/visual.json", { name: "raro", position: { x: 0, y: 0, z: 0, width: 100, height: 100 }, visual: { visualType: "tipoInventado", objects: {} } });
  fs.writeFileSync(path.join(proj, "Mini.pbip"), JSON.stringify({ version: "1.0", artifacts: [{ report: { path: "Mini.Report" } }], settings: {} }));
}
await p.evaluate(() => { GDX.dirty.on = false; document.querySelector("#import-warnings")?.remove(); });
await open(); await p.waitForSelector("#trust-list"); await p.click("#trust-ok"); await p.waitForSelector("#import-warnings", { timeout: 30000 }).catch(() => {});
const avisos = await p.evaluate(() => document.querySelector("#import-warnings")?.textContent || "");
check(/OBC\d+/.test(avisos) && avisos.includes("tipoInventado"), "abrir un proyecto con un visual desconocido muestra el aviso del conversor: " + avisos.slice(0, 200));
check(await p.evaluate(() => {
  showImportResult({ ok:true, modifiedMs:Date.now(), diagnostics: [{ code: "OBC201", severity: "warning", message: "visual" }, { code: "OBC210", severity: "info", message: "filter" }] });
  const panel = document.querySelector("#import-warnings");
  const ok = panel.textContent.includes("OBC201") && panel.textContent.includes("OBC210");
  showImportResult({});
  return ok && !panel.isConnected && !document.querySelector("#pane-filters").classList.contains("collapsed")
    && document.querySelector("#savedat").textContent.includes("Guardado por última vez");
}), "El panel de avisos muestra visuales y filtros y se retira en la siguiente apertura");
/* R64: un .pbix con datos y una consulta externa se abre sin diálogo; el permiso se pide al actualizar */
{
  const csv = path.join(ext, "r64.csv"), pbix = path.join(base, "proj", "r64.pbix");
  fs.writeFileSync(csv, "a\n2\n");
  const made = await p.evaluate(async ({ csv, pbix }) => {
    const doc = { openbi: 1, tables: { V: { columns: [{ name: "a", values: [1] }] } }, relationships: [], measures: {},
      queries: [{ name: "V", m: `Table.PromoteHeaders(Csv.Document(File.Contents("${csv.replaceAll("\\", "\\")}")))` }] };
    let j = await api("POST", "/api/project", JSON.stringify(doc));
    if (j.status === "pending_confirmation") j = await api("POST", "/api/project", JSON.stringify({ ...doc, confirm_paths: j.external_paths }));
    await api("POST", "/api/export_pbix", { path: pbix });
    GDX.dirty.on = false;
    return !!j;
  }, { csv, pbix });
  check(made, "se prepara un .pbix con una consulta externa");
  await p.evaluate((f) => importPbip(f), pbix);
  await p.waitForSelector("#trust-franja", { timeout: 30000 });
  check(await p.locator("#trust-list").count() === 0, "el .pbix se abre sin diálogo, solo con la franja");
  const value = () => p.evaluate(async () => (await api("GET", "/api/project")).tables.V.columns[0].values[0]);
  check(await value() === 1, "se ven los datos guardados");
  const refresh = () => p.evaluate(() => { window.__r = api("POST", "/api/refresh").then(() => "ok", (e) => e.message); });
  await refresh(); await p.waitForSelector("#trust-list"); await p.click("#trust-cancel");
  check(/No se leyó ningún archivo/.test(await p.evaluate(() => window.__r)) && await value() === 1, "Actualizar pide permiso; Cancelar no lee nada");
  await refresh(); await p.waitForSelector("#trust-list"); await p.click("#trust-ok");
  check(await p.evaluate(() => window.__r) === "ok" && Number(await value()) === 2, "con permiso se actualiza");
  check(await p.locator("#trust-franja").count() === 0, "la franja se retira");
}
check(errors.length === 0, "sin errores de script: " + errors.join(" | ").slice(0, 200));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
fs.rmSync(base, { recursive: true, force: true });
