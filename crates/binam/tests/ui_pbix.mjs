// Guardar como .pbix (notes/37): un .pbix real (zip) con DataModel (ABF con datos en bloques XPress9), sin DataModelSchema, con el informe;
// no sobrescribe; el cuadro Guardar como y el registro PBFILE lo ofrecen primero (como Desktop); el servidor rechaza rutas y extensiones no validas.
// Verificacion de contenido sin dependencias: se descodifican los bloques planos de literales (los que escribe Binam Data) y se buscan en el ABF
// los nombres de tabla; la comprobacion con Power BI Desktop real esta en notes/37 (D4/D6: abre con datos y medidas).
// Requiere un servidor con BINAM_CONVERT apuntando a binam-data-convert.   node ui_pbix.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9033";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbix_"));

/* zip: entradas con su metodo y datos (directorio central), sin dependencias */
function zipEntries(file) {
  const b = fs.readFileSync(file);
  let e = b.length - 22;
  while (e >= 0 && b.readUInt32LE(e) !== 0x06054b50) e--;
  if (e < 0) return null;
  const n = b.readUInt16LE(e + 10); let o = b.readUInt32LE(e + 16); const ents = {};
  for (let i = 0; i < n; i++) {
    const method = b.readUInt16LE(o + 10), csize = b.readUInt32LE(o + 20), l = b.readUInt16LE(o + 28), x = b.readUInt16LE(o + 30), c = b.readUInt16LE(o + 32), lh = b.readUInt32LE(o + 42);
    const name = b.toString("utf8", o + 46, o + 46 + l);
    const ll = b.readUInt16LE(lh + 26), lx = b.readUInt16LE(lh + 28), start = lh + 30 + ll + lx;
    ents[name] = { method, get: () => (method === 0 ? b.subarray(start, start + csize) : zlib.inflateRawSync(b.subarray(start, start + csize))) };
    o += 46 + l + x + c;
  }
  return ents;
}

/* DataModel: firma UTF-16LE de 102 bytes + { u32 tamano, u32 comprimido, bloque }; bloque plano = cabecera de 32 bytes, 27 bits de tabla a cero y 9 bits por byte */
function unpackFlat(dm) {
  const parts = []; let pos = 102;
  while (pos < dm.length) {
    const u = dm.readUInt32LE(pos), c = dm.readUInt32LE(pos + 4), blk = dm.subarray(pos + 8, pos + 8 + c); pos += 8 + c;
    if (blk.readUInt32LE(0) !== 0x4e86d72a) throw new Error("magia de bloque incorrecta");
    const s = blk.subarray(32), res = Buffer.alloc(u); let bp = 27;
    const bit = (i) => (s[i >> 3] >> (i & 7)) & 1;
    for (let k = 0; k < u; k++) { let code = 0; for (let j = 0; j < 9; j++) code = (code << 1) | bit(bp++); if (code > 255) throw new Error("simbolo de coincidencia"); res[k] = code; }
    parts.push(res);
  }
  return Buffer.concat(parts);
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
const original = await p.evaluate(() => api("GET", "/api/project"));

/* ---- modelo de ejemplo (sin red): tablas con datos, relaciones y medidas ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]'); await wait(800);
/* tipos de visual de Binam Data sin equivalente PBIR: el exportador de plantillas no los escribe (OBC301, notes/36) y el .pbix avisa con OBP503 */
const NOEXP = []; // stackarea/combostack/ribbon ya tienen equivalente PBIR (binam-data-convert report.rs, SPECS)
const snap = () => p.evaluate(async (NOEXP) => {
  const m = await api("GET", "/api/model");
  const data = {};
  for (const t of m.tables) { const d = await api("GET", "/api/table?name=" + encodeURIComponent(t.name) + "&limit=1000000"); data[t.name] = JSON.stringify(d.rows); }
  return {
    tables: m.tables.map((t) => ({ name: t.name, rows: t.rows, cols: t.columns.map((c) => c.name + ":" + c.dtype).join("|") })),
    measures: m.measures.map((x) => x.name + "=" + x.expression).sort(), rels: m.relationships.map((r) => r.from.join(".") + ">" + r.to.join(".") + (r.active ? "" : "!") + (r.both ? "*" : "")).sort(),
    pages: S.report.pages.map((pg) => pg.name + ":" + pg.visuals.filter((v) => !NOEXP.includes(v.type)).length), data,
  };
}, NOEXP);
const model = await snap();
const nonEmpty = model.tables.filter((t) => t.rows > 0);
check(nonEmpty.length >= 3 && model.measures.length >= 1 && model.rels.length >= 1, `ejemplo cargado: ${model.tables.length} tablas, ${nonEmpty.length} con filas, ${model.measures.length} medida(s), ${model.rels.length} relacion(es)`);

/* ---- registro y cuadro Guardar como ---- */
// Texto visible actualizado por el cambio de marca.
check(await p.evaluate(() => PBFILE.saveTypes[0].ext === "pbix" && /Archivo de informe \(\*\.pbix\)/.test(PBFILE.saveTypes[0].label)), "Guardar como: el primer tipo es .pbix (como Desktop)");
await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbix");
check(/Guardar como \.pbix/.test(await p.innerText("#sa-pbix")), "el cuadro Guardar como tiene «Guardar como .pbix…»");
const dest = path.join(out, "Acme.pbix");
await p.click("#sa-pbix"); await p.waitForSelector(".pq-dlg");
check(/no se sobrescribe/.test(await p.innerText(".pq-dlg")) && /datos cargados/.test(await p.innerText(".pq-dlg")), "el cuadro de ruta avisa: datos cargados y sin sobrescribir");
await p.click(".pq-dlg .pq-df button:not([data-ok])"); await wait(400);
check(!fs.existsSync(dest), "cancelar no escribe nada");
if (!(await p.locator("#sa-pbix").count())) { await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbix"); }
await p.click("#sa-pbix"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]");
await p.locator("#toast").filter({ hasText: "Archivo guardado" }).waitFor({ timeout: 120000 });
check((await toast()).includes("Acme.pbix") && /tabla/.test(await toast()), "aviso de archivo guardado con la ruta y el resumen: " + (await toast()).slice(0, 140));

/* ---- lo que hay en disco ---- */
const ents = fs.existsSync(dest) ? zipEntries(dest) : null;
check(!!ents, "el .pbix es un zip");
const names = ents ? Object.keys(ents) : [];
for (const part of ["Version", "[Content_Types].xml", "DataModel", "Settings", "Report/Layout"]) check(names.includes(part), "parte " + part);
check(!names.includes("DataModelSchema") && !names.includes("UnappliedChanges"), "sin DataModelSchema (es de las plantillas .pbit)");
check(ents && ents.DataModel.method === 0, "DataModel sin deflate, como Desktop");
const dm = ents ? ents.DataModel.get() : Buffer.alloc(0);
check(dm.length > 20000 && dm.subarray(0, 102).toString("utf16le").includes("XPress9"), "DataModel con firma XPress9: " + dm.length + " bytes");
let abf = null;
try { abf = unpackFlat(dm); } catch (e) { check(false, "descodificar bloques: " + e.message); }
check(!!abf && abf.subarray(0, 72).toString("utf16le").includes("STREAM_STORAGE_SIGNATURE"), "los bloques descodifican a un ABF (firma STREAM_STORAGE_SIGNATURE)");
const text = abf ? abf.toString("latin1").replace(/\0/g, "") : "";
const missing = nonEmpty.filter((t) => !text.includes(t.name + " (")).map((t) => t.name);
check(abf && missing.length === 0, "todas las tablas con datos estan en el modelo" + (missing.length ? " (faltan: " + missing.join(", ") + ")" : ""));
const relIndexes = new Set(Array.from(text.matchAll(/R\$Ventas \(\d+\)\$(rel\d+)_/g), (m) => m[1]));
check(abf && relIndexes.size === model.rels.length, "cada relación del ejemplo tiene almacenamiento R$ en DataModel");
check(abf && abf.length % 4096 === 0, "el ABF mide un multiplo de pagina (Desktop lo exige: medido)");
check(abf && abf.subarray(4096, 4096 + 8).length === 8 && abf.indexOf(Buffer.from("SQLite format 3\0", "latin1")) > 0, "metadata.sqlitedb dentro del ABF");

/* ---- no sobrescribe / validaciones del servidor ---- */
const before = fs.statSync(dest).mtimeMs;
const r409 = await p.evaluate((d) => fetch("/api/export_pbix", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d }) }).then(async (r) => ({ s: r.status, t: await r.text() })), dest);
check(r409.s === 409 && /ya existe/.test(r409.t), "segundo guardado en la misma ruta: 409 con motivo");
check(fs.statSync(dest).mtimeMs === before, "el archivo no cambia tras el rechazo");
const rExt = await p.evaluate((d) => fetch("/api/export_pbix", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d + ".txt" }) }).then(async (r) => ({ s: r.status, t: await r.text() })), dest);
check(rExt.s === 400, "una extension que no es .pbix se rechaza (400)");
const rOpt = await p.evaluate(() => fetch("/api/export_pbix", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: "--malo.pbix" }) }).then((r) => r.status));
check(rOpt === 400, "una ruta que empieza por guion se rechaza (400)");
const repl = await p.evaluate((d) => fetch("/api/export_pbix", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d, replace: true }) }).then(async (r) => ({ s: r.status, j: await r.json() })), dest);
check(repl.s === 200 && fs.statSync(dest).size > 20000, "con replace (cuadro nativo que ya pregunto) se reemplaza");
check(repl.j.summary?.relationships === model.rels.length, "todas las relaciones del ejemplo se guardan en DataModel");
check(!(repl.j.diagnostics || []).some((d) => d.code === "OBP504"), "sin relaciones omitidas en el ejemplo");
check(!(repl.j.diagnostics || []).some((d) => d.code === "OBP503"), "ningun visual del ejemplo queda sin equivalente en Power BI (sin OBP503): " + (repl.j.diagnostics || []).map((d) => d.code).join(","));
check(!fs.readdirSync(out).some((f) => /binam-tmp/.test(f)), "no quedan temporales junto al destino");

/* ---- ida y vuelta: guardar -> abrir -> mismo modelo, informe y datos ---- */
await p.evaluate(() => api("POST", "/api/project", { name: "Vacio", tables: {}, relationships: [], measures: {} })); await p.evaluate(() => loadAll()); await wait(300);
check((await snap()).tables.length === 0, "antes de abrir el proyecto esta vacio (no queda nada del ejemplo)");
const opened = await p.evaluate((d) => api("POST", "/api/import_pbip", { path: d }).then((r) => ({ ok: r.ok, warnings: r.warnings, load: r.load })).catch((e) => ({ err: e.message })), dest);
check(opened.ok === true, "abrir el .pbix por /api/import_pbip: " + (opened.err || JSON.stringify(opened.warnings || []).slice(0, 160)));
await p.evaluate(() => loadAll()); await wait(300);
const back = await snap();
// el .pbix guarda como Int64 los enteros sin tipo declarado (3391006): solo estas columnas cambian de decimal a int64
const AS_INT = ["VentaID", "ProductoID", "ClienteID", "Cantidad", "Año", "MesNumero"];
const wantTables = model.tables.map((t) => ({ ...t, cols: t.cols.split("|").map((c) => (AS_INT.includes(c.split(":")[0]) ? c.replace(/:decimal$/, ":int64") : c)).join("|") }));
check(JSON.stringify(back.tables) === JSON.stringify(wantTables), "ida y vuelta: mismas tablas, filas y tipos de columna " + JSON.stringify(back.tables));
const diffT = model.tables.filter((t) => back.data[t.name] !== model.data[t.name]).map((t) => t.name);
check(diffT.length === 0, "ida y vuelta: mismas celdas en todas las tablas" + (diffT.length ? " (difieren: " + diffT.join(", ") + ")" : ""));
check(JSON.stringify(back.measures) === JSON.stringify(model.measures), "ida y vuelta: mismas medidas con su expresion DAX");
check(JSON.stringify(back.rels) === JSON.stringify(model.rels), "ida y vuelta: mismas relaciones tras reabrir el PBIX");
check(JSON.stringify(back.pages) === JSON.stringify(model.pages), "ida y vuelta: mismas paginas y numero de visuales: " + back.pages.join(",") + " vs " + model.pages.join(","));
const dax = await p.evaluate(() => api("POST", "/api/dax", { query: 'EVALUATE ROW("n", COUNTROWS(' + S.model.tables[0].name + "))" }).then((r) => JSON.stringify(r)).catch((e) => e.message));
check(/\d/.test(dax) && !/error/i.test(dax), "el modelo abierto responde a DAX: " + dax.slice(0, 80));
check(Object.values(opened.load || {}).every((x) => x.status !== "error"), "ninguna tabla queda con error de carga");

/* ---- el DataModel que guarda Desktop (XPress9 con tablas Huffman) se abre con el descompresor propio (porte MIT, xpress9_dec) ---- */
const samples = path.resolve(here, "../../../../powerbi-to-powerpoint/samples/pbix");
const desk = fs.existsSync(samples) ? fs.readdirSync(samples).filter((f) => f.endsWith(".pbix")).map((f) => path.join(samples, f))[0] : null;
if (desk) {
  const rDesk = await p.evaluate((d) => fetch("/api/import_pbip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d }) }).then(async (r) => ({ s: r.status, t: await r.text() })), desk);
  check(rDesk.s === 200, "un .pbix guardado por Desktop se abre (XPress9 propio): " + rDesk.s + " " + rDesk.t.slice(0, 120));
} else console.log("SKIP .pbix de Desktop (no hay muestras junto al repositorio)");
const rBad = await p.evaluate((d) => fetch("/api/import_pbip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d }) }).then(async (r) => ({ s: r.status })), path.join(out, "noexiste.pbix"));
check(rBad.s === 404, "abrir un .pbix que no existe: 404");
const trunc = path.join(out, "Truncado.pbix"); fs.writeFileSync(trunc, fs.readFileSync(dest).subarray(0, 5000));
const rTr = await p.evaluate((d) => fetch("/api/import_pbip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ path: d }) }).then(async (r) => ({ s: r.status, t: await r.text() })), trunc);
check(rTr.s === 422, "abrir un .pbix truncado: 422 con motivo, sin caer: " + rTr.t.slice(0, 100));

/* Abrir: el registro ya no lo marca «próximamente» */
check(await p.evaluate(() => !PBFILE.openTypes.find((t) => t.exts.includes("pbix")).soon), "Abrir: .pbix ya no figura como «próximamente»");
const calls = await p.evaluate(async (d) => { const t = []; const o = window.importPbip; window.importPbip = async (x) => { t.push(x); }; await PBFILE.openPicked({ name: "Acme.pbix", path: d }); window.importPbip = o; return t; }, dest);
check(calls.length === 1 && calls[0] === dest, "Abrir con un .pbix elegido llama al lector del servidor con la ruta");

/* ---- Desktop simulado: el cuadro nativo ofrece .pbix primero y escribe por ruta ---- */
await p.evaluate(() => {
  window.__calls = [];
  window.__BINAM_NATIVE__ = { call: async (op, msg) => { window.__calls.push({ op, msg }); return window.__next ? window.__next(op, msg) : null; }, _r() {} };
});
const nat = path.join(out, "Nativo.pbix");
await p.evaluate((f) => { window.__next = () => ({ path: f, written: false }); }, nat);
await p.evaluate(() => ACT.saveas());
await p.locator("#toast").filter({ hasText: "Archivo guardado" }).waitFor({ timeout: 120000 });
const call = await p.evaluate(() => window.__calls.find((c) => c.op === "save"));
check(call && call.msg.types[0].exts[0] === "pbix" && /\.pbix$/.test(call.msg.name), "Desktop: el cuadro Guardar como propone .pbix el primero y el nombre lleva .pbix");
check(fs.existsSync(nat) && !!zipEntries(nat) && !!zipEntries(nat).DataModel, "Desktop: el .pbix se escribe en la ruta devuelta por el cuadro");
/* R89: Guardar como cambia el archivo activo y Guardar escribe en él sin cuadro */
await p.evaluate(() => { window.__next = (op, m) => (op === "save" ? { path: m.name, written: false } : null); });
await p.evaluate((path) => { window.__calls.length = 0; window.__next = (op) => (op === "save" || op === "saveCurrent" ? { path, written: false } : null); }, path.join(out, "r89.pbix"));
const r89 = await p.evaluate(async () => { const ok = await PBFILE.saveAsNative(); return [ok, S.report.title, $("#projname").value, GDX.dirty.on, $("#savedat").textContent]; });
check(r89[0] && r89[1] === "r89" && r89[2] === "r89" && r89[3] === false && /Guardado/.test(r89[4]), "R89: Guardar como .pbix cambia título, hora y marca de cambios " + JSON.stringify(r89));
const guardado = await p.evaluate(() => window.__calls.find((c) => c.op === "recordarPbix")?.msg.path);
check(guardado === path.join(out, "r89.pbix"), "M1: Guardar como registra la huella del .pbix activo");
const first = fs.statSync(path.join(out, "r89.pbix")).mtimeMs;
await p.waitForTimeout(50);
const again = await p.evaluate(async () => { window.__calls.length = 0; GDX.dirty.on = true; const ok = await ACT.save(); return [ok, window.__calls.map((c) => c.op).join(), GDX.dirty.on]; });
check(again[0] && again[1] === "saveCurrent,recordarPbix" && again[2] === false && fs.statSync(path.join(out, "r89.pbix")).mtimeMs > first, "R89: Guardar reescribe el .pbix activo sin cuadro " + JSON.stringify(again));
const failed = await p.evaluate(async () => { window.__next = (op) => (op === "saveCurrent" ? { failed: true } : null); GDX.dirty.on = true; const ok = await ACT.save(); return [ok, GDX.dirty.on, S.report.title]; });
check(failed[0] === false && failed[1] === true && failed[2] === "r89", "R89: si falla, siguen los cambios " + JSON.stringify(failed));
const fresh = await p.evaluate(async () => { window.__calls.length = 0; window.__next = () => null; await api("POST", "/api/import/sample", ""); const ok = await ACT.save(); return [ok, window.__calls.map((c) => c.op).join()]; });
check(fresh[0] === false && fresh[1] === "save", "R89: un informe nuevo abre Guardar como " + JSON.stringify(fresh));
await p.route("**/api/import_pbip", (route) => route.fulfill({ json: { ok: true } }));
const abierto = await p.evaluate(async (ruta) => {
  window.__calls.length = 0;
  GDX.dirty.on = false;
  const ok = await window.importPbip(ruta);
  return [ok, S.file, S.confirmOverwrite, window.__calls[0]];
}, nat);
check(abierto[0] && abierto[1] === nat && abierto[2] === nat &&
  abierto[3]?.op === "recordarPbix" && abierto[3]?.msg.path === nat,
  "M1: la apertura efectiva registra la huella y activa Guardar");
await p.unroute("**/api/import_pbip");
await p.evaluate(() => { delete window.__BINAM_NATIVE__; });

/* ---- dimensiones y posiciones PBIR en el lienzo ---- */
for (const [name, pageCount, visualCount] of [
  ["BINAM_SAMPLE_B_PBIX", 1, 12],
  ["BINAM_SAMPLE_E_PBIX", 5, 50],
]) {
  const source = process.env[name];
  if (!source || !fs.existsSync(source)) {
    console.log("SKIP copia PBIR " + name);
    continue;
  }
  const entries = zipEntries(source);
  const imported = await p.evaluate(async (file) => {
    let reply = await api("POST", "/api/import_pbip", { path: file });
    if (reply.status === "pending_confirmation" && !reply.executes_code) {
      reply = await api("POST", "/api/import_pbip", { path: file, confirm_paths: reply.external_paths });
    }
    if (!reply.ok) return false;
    S.page = 0;
    await loadAll();
    return true;
  }, source);
  check(imported, "se abre " + name);
  if (!imported) continue;
  const pages = await p.evaluate(() => {
    // Placement is synchronous. Avoid starting queries for every hidden page on this pass.
    const draw = drawVisual;
    drawVisual = () => {};
    try {
      return S.report.pages.map((pg, index) => {
        S.page = index;
        renderCanvas();
        const canvas = document.querySelector("#canvas");
        const visuals = [...canvas.querySelectorAll(":scope > .visual")].map((el) => {
          const visual = pg.visuals.find((item) => item.id === el.dataset.id);
          const pixels = ["left", "top", "width", "height"].map((key) => parseFloat(el.style[key]));
          return { name: visual.pbi.name, pixels };
        });
        return { name: pg.pbi.name, width: parseFloat(canvas.style.width), height: parseFloat(canvas.style.height), visuals };
      });
    } finally {
      drawVisual = draw;
    }
  });
  check(pages.length === pageCount && pages.reduce((count, pg) => count + pg.visuals.length, 0) === visualCount, name + " conserva todas las páginas y visuales");
  for (const pg of pages) {
    const folder = "Report/definition/pages/" + pg.name;
    const expected = JSON.parse(entries[folder + "/page.json"].get().toString("utf8"));
    check(pg.width === expected.width && pg.height === expected.height, name + " / " + expected.displayName + ": lienzo " + pg.width + "×" + pg.height);
    check(pg.visuals.every((visual) => {
      const { position } = JSON.parse(entries[folder + "/visuals/" + visual.name + "/visual.json"].get().toString("utf8"));
      return ["x", "y", "width", "height"].every((key, i) => Math.abs(visual.pixels[i] - position[key]) < 0.01);
    }), name + " / " + expected.displayName + ": coordenadas PBIR de cada visual");
  }
}

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 160) : ""));
await p.evaluate((j) => api("POST", "/api/project", j), original);
console.log(`\n${pass} passed, ${fail} failed`);
fs.rmSync(out, { recursive: true, force: true });
await b.close();
