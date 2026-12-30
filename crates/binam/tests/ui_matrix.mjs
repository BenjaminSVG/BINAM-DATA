// MATRIZ de ida y vuelta de las salidas del navegador: CSV, xlsx (resumidos y subyacentes), PNG, PDF, PPTX, BIM, TMDL, .binam,
// y de lo que ofrece el servidor a la interfaz (.pbit, .pbix, .pbip) con reapertura y comparacion de modelo/datos.
// Cada comprobacion lleva el prefijo «[formato:celda]» (importa / exporta / ida y vuelta). Las de .pbix van como «[dependiente]».
// Requiere un servidor con BINAM_CONVERT (binam-data-convert) y local (loopback). Solo escribe en carpetas temporales.
//   node ui_matrix.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8801";
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_matrix_"));

process.on("unhandledRejection", (e) => { if (!/TargetClosed/.test(String(e))) { console.log("FAIL " + e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const skip = (msg) => console.log("SKIP " + msg);
const wait = (ms = 400) => p.waitForTimeout(ms);
const pyOk = spawnSync("python", ["-I", "-c", "import openpyxl, pptx"]).status === 0;
const py = (code, ...args) => { const r = spawnSync("python", ["-I", "-c", code, ...args], { encoding: "utf8" }); return r.status === 0 ? r.stdout.trim() : "ERR " + r.stderr; };
let n = 0;
async function dl(trigger) {
  const [d] = await Promise.all([p.waitForEvent("download", { timeout: 60000 }), trigger()]);
  const file = path.join(out, `${++n}_${d.suggestedFilename()}`);
  await d.saveAs(file);
  return { file, name: d.suggestedFilename(), buf: fs.readFileSync(file) };
}
const zipNames = (buf) => { const names = []; let i = 0; while ((i = buf.indexOf(Buffer.from([0x50, 0x4b, 0x03, 0x04]), i)) >= 0) { const l = buf.readUInt16LE(i + 26), sz = buf.readUInt32LE(i + 18); names.push(buf.toString("utf8", i + 30, i + 30 + l)); i += 30 + l + sz; } return names; };
const parseCsv = (t) => { const rows = []; let f = "", r = [], q = false; for (let i = 0; i < t.length; i++) { const c = t[i]; if (q) { if (c === '"' && t[i + 1] === '"') { f += '"'; i++; } else if (c === '"') q = false; else f += c; } else if (c === '"') q = true; else if (c === ",") { r.push(f); f = ""; } else if (c === "\r") { /* skip */ } else if (c === "\n") { r.push(f); rows.push(r); r = []; f = ""; } else f += c; } if (f !== "" || r.length) { r.push(f); rows.push(r); } return rows; };
const api = (m, u, body) => p.evaluate(async ([m, u, body]) => { try { return { ok: true, v: await api(m, u, body) }; } catch (e) { return { ok: false, e: e.message }; } }, [m, u, body]);
const schema = (proj) => JSON.stringify({ t: Object.keys(proj.tables).sort().map((k) => [k, (Array.isArray(proj.tables[k]) ? proj.tables[k].map((c) => c[0] ?? c.name) : Object.keys(proj.tables[k].columns || proj.tables[k])).length]), m: Object.keys(proj.measures || {}).sort(), r: (proj.relationships || []).length });

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.evaluate(() => api("POST", "/api/import/sample", ""));
await p.reload(); await p.waitForSelector("#menutabs .mt"); await wait(800);
const original = await p.evaluate(() => api("GET", "/api/project"));
const vis = await p.evaluate(() => { const v = S.report.pages.flatMap((g) => g.visuals).find((x) => x.type !== "textbox" && x.type !== "slicer" && (x.fields?.values || []).length && (x.fields?.groups || []).length); return v ? { id: v.id, page: S.report.pages.findIndex((g) => g.visuals.includes(v)), table: v.fields.groups[0].table } : null; });
check(!!vis, "hay un visual con grupos y valores");
await p.evaluate((i) => { S.page = i; renderAll(); }, vis.page); await wait(600);
const openDlg = () => p.evaluate((id) => OBX.exportDialogExt(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id); // exportDialog es el CSV directo de Desktop; el dialogo resumidos/subyacentes/.xlsx es la extension propia
const exportData = async (what, fmt) => { await openDlg(); await p.waitForSelector("#ex-ok"); await p.selectOption("#ex-what", what); await p.selectOption("#ex-fmt", fmt); return dl(() => p.click("#ex-ok")); };

/* ---- CSV resumido: exporta -> importa (API) -> mismas celdas ---- */
let r = await exportData("sum", "csv");
const sumRows = parseCsv(r.buf.toString("utf8").replace(/^﻿/, ""));
check(sumRows.length > 1 && sumRows.every((x) => x.length === sumRows[0].length), `[csv:exporta] CSV resumido rectangular (${sumRows.length - 1} filas x ${sumRows[0].length})`);
const imp = await p.evaluate(async (t) => { try { const m = await fetch("/api/import/csv?name=MxCsv", { method: "POST", body: t }); return { st: m.status, j: await m.json() }; } catch (e) { return { st: 0, e: String(e) }; } }, r.buf.toString("utf8"));
check(imp.st === 200, `[csv:importa] el CSV exportado se importa (${imp.st})`);
const back = await api("GET", "/api/table?name=MxCsv&limit=100000");
const same = back.ok && back.v.rows.length === sumRows.length - 1 && back.v.columns.join("|") === sumRows[0].join("|");
check(same, `[csv:ida y vuelta] cabecera y numero de filas iguales tras reimportar (${back.ok ? back.v.rows.length : back.e} filas)`);
let badCells = 0;
if (back.ok) back.v.rows.forEach((row, i) => row.forEach((v, j) => { const s = sumRows[i + 1][j]; const eq = v === null ? s === "" : (typeof v === "number" ? Math.abs(v - parseFloat(s)) <= 1e-9 * Math.max(1, Math.abs(v)) : String(v) === s); if (!eq) { if (badCells++ < 3) console.log(`  celda [${i},${j}] ${JSON.stringify(v)} vs ${JSON.stringify(s)}`); } }));
check(badCells === 0, `[csv:ida y vuelta] todas las celdas iguales tras reimportar (${badCells} distintas)`);
await api("DELETE", "/api/table?name=MxCsv");

/* ---- CSV subyacente: filas == filas distintas de la tabla del primer campo ---- */
r = await exportData("sub", "csv");
const subRows = parseCsv(r.buf.toString("utf8").replace(/^﻿/, ""));
const tbl = await api("GET", `/api/table?name=${encodeURIComponent(vis.table)}&limit=1000000`);
check(tbl.ok && subRows[0].join("|") === tbl.v.columns.join("|"), `[csv:exporta] cabecera subyacente == columnas de ${vis.table}`);
const key = (a) => JSON.stringify(a.map((v) => (v === null || v === undefined ? "" : typeof v === "number" ? String(+v.toFixed(9)) : String(v))));
const tset = new Set((tbl.v?.rows || []).map(key));
const missing = subRows.slice(1).filter((x) => !tset.has(key(x.map((s) => (/^-?\d+(\.\d+)?$/.test(s) ? +s : s))))).length;
check(subRows.length - 1 === tset.size || subRows.length - 1 === tbl.v?.total, `[csv:exporta] filas subyacentes (${subRows.length - 1}) == filas de la tabla (${tbl.v?.total}; distintas ${tset.size})`);
check(missing === 0, `[csv:ida y vuelta] cada fila del CSV subyacente esta en la tabla (${missing} ausentes)`);

/* ---- xlsx: exporta -> openpyxl y motor M (Excel.Workbook) leen las mismas celdas que el CSV ---- */
r = await exportData("sum", "xlsx");
check(r.buf.slice(0, 2).toString() === "PK" && zipNames(r.buf).includes("xl/worksheets/sheet1.xml"), "[xlsx:exporta] xlsx es un zip OOXML");
let xl = [];
if (pyOk) { try { xl = JSON.parse(py("import sys,json,openpyxl\nws=openpyxl.load_workbook(sys.argv[1]).active\nprint(json.dumps([[c.value for c in r] for r in ws.iter_rows()]))", r.file)); } catch { /* ERR */ } } else skip("[xlsx] sin openpyxl");
if (pyOk) {
  const eq = xl.length === sumRows.length && xl.every((row, i) => row.every((v, j) => { const s = sumRows[i][j]; return v === null ? s === "" : typeof v === "number" ? Math.abs(v - parseFloat(s)) <= 1e-6 * Math.max(1, Math.abs(v)) : String(v) === s; }));
  check(eq, `[xlsx:ida y vuelta] openpyxl lee exactamente las celdas del CSV resumido (${xl.length} filas)`);
}
const mr = await api("POST", "/api/m/run", { m: `Excel.Workbook(File.Contents(${JSON.stringify(r.file)}), true){0}[Data]`, limit: 100000 });
check(mr.ok && !mr.v.error && mr.v.rows.length === sumRows.length - 1 && mr.v.columns.join("|") === sumRows[0].join("|"), `[xlsx:importa] el motor M abre el xlsx exportado con la cabecera y ${sumRows.length - 1} filas` + (mr.ok ? (mr.v.error ? " - " + mr.v.error : "") : " - " + mr.e));
if (mr.ok && !mr.v.error) {
  let bad = 0;
  mr.v.rows.forEach((row, i) => row.forEach((v, j) => { const s = sumRows[i + 1][j]; const eq = v === null ? s === "" : typeof v === "number" ? Math.abs(v - parseFloat(s)) <= 1e-6 * Math.max(1, Math.abs(v)) : String(v) === s; if (!eq && bad++ < 3) console.log(`  M celda [${i},${j}] ${JSON.stringify(v)} vs ${JSON.stringify(s)}`); }));
  check(bad === 0, `[xlsx:ida y vuelta] Excel.Workbook devuelve las mismas celdas (${bad} distintas)`);
}
// xlsx -> consulta cargada en el modelo
const q = await api("POST", "/api/queries", { load: true, name: "MxXlsx", m: `Excel.Workbook(File.Contents(${JSON.stringify(r.file)}), true){0}[Data]` });
check(q.ok, "[xlsx:importa] el xlsx exportado se carga como tabla del modelo" + (q.ok ? "" : " - " + q.e));
await api("DELETE", "/api/queries?name=MxXlsx"); await api("DELETE", "/api/table?name=MxXlsx");

/* ---- PNG ---- */
const isPng = (buf) => buf.slice(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
r = await dl(() => p.evaluate(() => ACT.png()));
const pi = await p.evaluate(async (b64) => { const i = new Image(); i.src = "data:image/png;base64," + b64; await i.decode(); const c = document.createElement("canvas"); c.width = i.width; c.height = i.height; const g = c.getContext("2d"); g.drawImage(i, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data, seen = new Set(); for (let k = 0; k < d.length; k += 4 * 97) seen.add(d[k] + "," + d[k + 1] + "," + d[k + 2]); return { w: i.width, h: i.height, colors: seen.size }; }, r.buf.toString("base64"));
check(isPng(r.buf) && pi.w === 1280 && pi.colors > 5, `[png:exporta] PNG valido de 1280 de ancho con contenido (${pi.w}x${pi.h}, ${pi.colors} colores)`);
if (pyOk) {
  const ihdr = r.buf.readUInt32BE(16) === pi.w && r.buf.readUInt32BE(20) === pi.h;
  check(ihdr, "[png:ida y vuelta] la cabecera IHDR coincide con lo que descodifica el navegador");
}
skip("[png:importa] Binam Data no importa imagenes de pagina; el boton Imagen inserta archivos de imagen en el informe (medido en ui_elements)");

/* ---- PPTX ---- */
const nPages = await p.evaluate(() => S.report.pages.length);
r = await dl(() => p.evaluate(() => ACT.pptx()).then(() => p.click("#pp-ok")));
check(zipNames(r.buf).filter((s) => /^ppt\/slides\/slide\d+\.xml$/.test(s)).length === nPages, `[pptx:exporta] ${nPages} diapositiva(s)`);
if (pyOk) {
  const j = py("import sys,json\nfrom pptx import Presentation\nP=Presentation(sys.argv[1])\nprint(json.dumps([[s.shapes[0].shape_type==13,s.notes_slide.notes_text_frame.text] for s in P.slides]))", r.file);
  let sl = []; try { sl = JSON.parse(j); } catch { /* ERR */ }
  const pages = await p.evaluate(() => S.report.pages.map((g) => g.name));
  check(sl.length === nPages && sl.every((s, i) => s[0] && s[1].includes(pages[i])), `[pptx:ida y vuelta] python-pptx abre cada diapositiva y su nota nombra la pagina original` + (sl.length ? "" : " - " + j));
}
skip("[pptx:importa] no hay importador de PowerPoint (fuera de alcance de Desktop tambien)");

/* ---- PDF (hojas de impresion) ---- */
const pdf = await p.evaluate(async () => { const n = await M5.pdf({ noPrint: true }); const k = document.querySelectorAll("#printroot .pp").length; M5.endPdf(); return { n, k }; });
check(pdf.n === nPages && pdf.k === nPages, `[pdf:exporta] una hoja de impresion por pagina (${pdf.k}); el PDF lo genera el dialogo de impresion del navegador`);

/* ---- BIM y TMDL: exporta -> servidor reabre -> mismo esquema ---- */
const cur = await p.evaluate(() => api("GET", "/api/project"));
r = await dl(() => p.evaluate(() => ACT.exportbim()));
let bim = null; try { bim = JSON.parse(r.buf.toString("utf8")); } catch { /* no JSON */ }
check(bim && bim.model.tables.length === Object.keys(cur.tables).length, `[bim:exporta] BIM con las ${Object.keys(cur.tables).length} tablas`);
let ri = await api("POST", "/api/import_pbip", { path: r.file });
check(ri.ok, "[bim:importa] el BIM exportado se vuelve a abrir" + (ri.ok ? "" : " - " + ri.e));
let after = await p.evaluate(() => api("GET", "/api/project"));
check(ri.ok && schema(after) === schema(cur), "[bim:ida y vuelta] mismas tablas/columnas, medidas y relaciones" + (ri.ok && schema(after) !== schema(cur) ? `\n  antes ${schema(cur)}\n  despues ${schema(after)}` : ""));
await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), cur);
const tm = await api("POST", "/api/export_model", { kind: "tmdl", dir: out });
check(tm.ok && tm.v.dir && fs.existsSync(path.join(tm.v.dir, "model.tmdl")), "[tmdl:exporta] carpeta TMDL con model.tmdl" + (tm.ok ? "" : " - " + tm.e));
if (tm.ok) {
  ri = await api("POST", "/api/import_pbip", { path: tm.v.dir });
  check(ri.ok, "[tmdl:importa] la carpeta TMDL se vuelve a abrir" + (ri.ok ? "" : " - " + ri.e));
  after = await p.evaluate(() => api("GET", "/api/project"));
  check(ri.ok && schema(after) === schema(cur), "[tmdl:ida y vuelta] mismas tablas/columnas, medidas y relaciones");
  await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), cur);
}

/* ---- .pbit (servidor): exporta -> abre ---- */
const pbit = path.join(out, "Mx.pbit");
let ex = await api("POST", "/api/export_pbit", { path: pbit, description: "matriz" });
check(ex.ok && fs.existsSync(pbit) && zipNames(fs.readFileSync(pbit)).includes("DataModelSchema"), "[pbit:exporta] .pbit con DataModelSchema" + (ex.ok ? "" : " - " + ex.e));
ri = await api("POST", "/api/import_pbip", { path: pbit });
check(ri.ok, "[pbit:importa] la plantilla se vuelve a abrir" + (ri.ok ? "" : " - " + ri.e));
after = await p.evaluate(() => api("GET", "/api/project"));
check(ri.ok && schema(after) === schema(cur), "[pbit:ida y vuelta] mismo esquema (la plantilla no lleva datos)");
{ const pg = (x) => x.report.pages.map((g) => [g.name, g.visuals.length]).join(";"); check(ri.ok && pg(after) === pg(cur), "[pbit:ida y vuelta] mismas paginas y numero de visuales" + (ri.ok && pg(after) !== pg(cur) ? `
  antes ${pg(cur)}
  despues ${pg(after)}` : "")); }
await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), cur);

/* ---- .pbip: exporta -> abre ---- */
const pdir = path.join(out, "pbipdir"); fs.mkdirSync(pdir);
ex = await api("POST", "/api/export_pbip", { dir: pdir, name: "Mx" });
const findPbip = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? findPbip(path.join(d, e.name)) : /\.pbip$/.test(e.name) ? [path.join(d, e.name)] : []));
const pbips = ex.ok ? findPbip(pdir) : [];
check(ex.ok && pbips.length === 1, "[pbip:exporta] un .pbip con su modelo y su informe" + (ex.ok ? "" : " - " + ex.e));
if (pbips.length) {
  ri = await api("POST", "/api/import_pbip", { path: pbips[0] });
  check(ri.ok, "[pbip:importa] el .pbip exportado se vuelve a abrir" + (ri.ok ? "" : " - " + ri.e));
  after = await p.evaluate(() => api("GET", "/api/project"));
  check(ri.ok && schema(after) === schema(cur), "[pbip:ida y vuelta] mismo esquema" + (ri.ok && schema(after) !== schema(cur) ? `\n  antes ${schema(cur)}\n  despues ${schema(after)}` : ""));
  const pages = (x) => x.report.pages.map((g) => [g.name, g.visuals.length]).join(";");
  check(ri.ok && pages(after) === pages(cur), "[pbip:ida y vuelta] mismas paginas y numero de visuales" + (ri.ok && pages(after) !== pages(cur) ? `
  antes ${pages(cur)}
  despues ${pages(after)}` : ""));
  await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), cur);
}

/* ---- .pbix (dependiente) ---- */
const pbix = path.join(out, "Mx.pbix");
ex = await api("POST", "/api/export_pbix", { path: pbix, description: "" });
check(ex.ok && fs.existsSync(pbix) && zipNames(fs.readFileSync(pbix)).includes("DataModel"), "[dependiente][pbix:exporta] .pbix con DataModel" + (ex.ok ? "" : " - " + ex.e));
ri = await api("POST", "/api/import_pbip", { path: pbix });
check(ri.ok, "[dependiente][pbix:importa] Abrir un .pbix" + (ri.ok ? "" : " - NO SOPORTADO: " + ri.e));
if (ri.ok) { after = await p.evaluate(() => api("GET", "/api/project")); check(schema(after) === schema(cur), "[dependiente][pbix:ida y vuelta] mismo esquema"); }
await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), cur);

/* ---- .binam ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-ok");
r = await dl(() => p.click("#sa-ok"));
const saved = JSON.parse(r.buf.toString("utf8"));
await p.evaluate(async (t) => { GDX.dirty.on = false; await openFileText("x.binam", t); }, r.buf.toString("utf8")); await wait(800);
after = await p.evaluate(() => api("GET", "/api/project"));
check(JSON.stringify(after.tables) === JSON.stringify(saved.tables), "[binam.json:ida y vuelta] tablas con datos identicas tras reabrir");

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), original).catch(() => {});
await b.close();
fs.rmSync(out, { recursive: true, force: true });
console.log(`${pass} passed, ${fail} failed`);
