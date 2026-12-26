// Formatos de salida: Exportar datos (CSV / xlsx, resumidos y subyacentes), PNG de pagina y de visual, PowerPoint (.pptx),
// modelo BIM / TMDL, PDF (hojas de impresion) e ida y vuelta de lo que ofrece Guardar como. Las descargas se capturan con Playwright
// (acceptDownloads). La comprobacion de xlsx/pptx usa Python (openpyxl / python-pptx) si estan instalados; si no, se marca SKIP.
//   node ui_export.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8930";
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_export_"));

process.on("unhandledRejection", (e) => { if (!/TargetClosed/.test(String(e))) { console.log("FAIL " + e); process.exitCode = 1; } }); // playwright: rechazo interno al cerrar una pagina con descargas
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
async function dl(trigger) { // runs trigger(), saves the download, returns { file, name, buf }
  const [d] = await Promise.all([p.waitForEvent("download", { timeout: 60000 }), trigger()]);
  const file = path.join(out, `${++n}_${d.suggestedFilename()}`);
  await d.saveAs(file);
  return { file, name: d.suggestedFilename(), buf: fs.readFileSync(file) };
}
const zipNames = (buf) => { const names = []; let i = 0; while ((i = buf.indexOf(Buffer.from([0x50, 0x4b, 0x03, 0x04]), i)) >= 0) { const l = buf.readUInt16LE(i + 26), sz = buf.readUInt32LE(i + 18); names.push(buf.toString("utf8", i + 30, i + 30 + l)); i += 30 + l + sz; } return names; };

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.evaluate(() => api("POST", "/api/import/sample", ""));
await p.reload(); await p.waitForSelector("#menutabs .mt"); await wait(800);
const original = await p.evaluate(() => api("GET", "/api/project"));
const vis = await p.evaluate(() => { const v = S.report.pages.flatMap((g) => g.visuals).find((x) => x.type !== "textbox" && x.type !== "slicer" && (x.fields?.values || []).length && (x.fields?.groups || []).length); return v ? { id: v.id, page: S.report.pages.findIndex((g) => g.visuals.includes(v)), title: fo(v, "title", "text") || v.type } : null; });
check(!!vis, "hay un visual con grupos y valores en el ejemplo");
await p.evaluate((i) => { S.page = i; renderAll(); }, vis.page); await wait(600);

/* ---- Archivo > Exportar como Desktop 2.160 (notes/41 A): solo «Plantilla de Power BI» y «Exportar a PDF»;
   las extensiones propias de Binam Data (PNG, PPTX, BIM, TMDL, xlsx/subyacentes) van en el submenú «Extensiones de Binam Data» ---- */
await p.click('#menutabs [data-tab="Archivo"]');
for (const a of ["pdf", "exportpbit", "save", "saveas", "pbip"]) check((await p.locator(`#ribbon .rbtn[data-act="${a}"]`).count()) >= 1, `Archivo tiene el boton «${a}»`);
check((await p.locator('#ribbon .rbtn[data-act="png"], #ribbon .rbtn[data-act="pptx"], #ribbon .rbtn[data-act="exportbim"], #ribbon .rbtn[data-act="exporttmdl"]').count()) === 0, "PNG/PPTX/BIM/TMDL ya no son botones directos de Exportar");
await p.locator('#ribbon .rbtn[data-act="obxext"]').click(); await wait(300);
const obxItems = await p.locator(".mdl-menu[data-menu='obxext'] button").allInnerTexts();
check(obxItems.some((t) => /PNG/i.test(t)) && obxItems.some((t) => /PowerPoint/i.test(t)) && obxItems.some((t) => /BIM/i.test(t)) && obxItems.some((t) => /TMDL/i.test(t)), "submenú «Extensiones de Binam Data» ofrece PNG, PowerPoint, BIM y TMDL");
check((await p.locator(".mdl-menu[data-menu='obxext'] .mdl-mh").innerText()) === "Extensiones propias de Binam Data", "el submenú está rotulado como extensiones propias de Binam Data");
await p.mouse.click(5, 5); await wait(200);

/* ---- Exportar datos como Desktop 2.160 (notes/41 A): sin dialogo, CSV UTF-8 BOM, coma, CRLF, crudo, sin totales, data.csv ---- */
await p.evaluate((id) => { const v = S.report.pages.flatMap((g) => g.visuals).find((x) => x.id === id); v.__t = v.format?.title; if (v.format) delete v.format.title; if (v.objects) delete v.objects.title; }, vis.id);
let hasTitle = await p.evaluate((id) => !!fo(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id), "title", "text"), vis.id);
let r = await dl(() => p.evaluate((id) => OBX.exportDialog(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id));
check(await p.locator(".mdl-modal").count() === 0, "Desktop: Exportar datos no abre dialogo previo");
const auto = await p.evaluate((id) => vname(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id);
if (!hasTitle) check(r.name === auto + ".csv", `Desktop: nombre por defecto, el título que muestra el visual (${r.name})`); // notes/68 R86
else skip("el visual del ejemplo conserva titulo: nombre data.csv sin comprobar");
check(r.buf[0] === 0xef && r.buf[1] === 0xbb && r.buf[2] === 0xbf, "CSV en UTF-8 con BOM");
const csv = r.buf.toString("utf8").slice(1), lines = csv.split("\r\n"); check(lines.pop() === "", "CSV termina con CRLF (como Desktop)");
check(lines.length > 1 && !csv.includes("\n\n") && !/[^\r]\n/.test(csv), `CSV con CRLF y ${lines.length - 1} filas`);
const sumRows = lines.length - 1, sumCols = lines[0].split(",").length;
check(!lines.slice(1).some((l) => /^(Total|Total general)/i.test(l)), "CSV sin fila de totales");
check(!/\d,\d{3}\.\d{2}/.test(csv.replace(/"[^"]*"/g, "")) && !/\d%/.test(csv), "CSV con valores crudos (sin formato del visual)");
// limite de Desktop: 30 000 lineas con la cabecera; aviso «Los datos exceden el límite»
const big = (n) => p.evaluate((n) => { window.__api0 = window.__api0 || window.api; window.api = async (m, u, b) => (u === "/api/query" ? { columns: ["n", "t"], rows: Array.from({ length: n }, (_, i) => [i + 1, "fila " + (i + 1)]) } : window.__api0(m, u, b)); }, n);
const unbig = () => p.evaluate(() => { if (window.__api0) window.api = window.__api0; });
await big(29999);
r = await dl(() => p.evaluate((id) => OBX.exportDialog(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id));
check(r.buf.toString("utf8").split("\r\n").length - 1 === 30000, "29 999 filas caben: 30 000 lineas (con cabecera) sin aviso");
await big(200000);
const pr = p.evaluate((id) => OBX.exportDialog(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id);
await p.waitForSelector("#ex-cont");
check((await p.locator(".mdl-modal .md-h b").innerText()) === "Los datos exceden el límite" && /demasiado grandes/.test(await p.locator(".mdl-modal .md-b").innerText()), "aviso «Los datos exceden el límite» con Continuar / Cancelar");
await p.click("#ex-cancel"); check((await pr) === false, "Cancelar no exporta");
r = await dl(async () => { p.evaluate((id) => OBX.exportDialog(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id); await p.waitForSelector("#ex-cont"); await p.click("#ex-cont"); });
const bl = r.buf.toString("utf8").split("\r\n"); check(bl.length - 1 === 30000, `Continuar: CSV de 30 000 lineas incluida la cabecera (${bl.length - 1})`);
await unbig();
await p.evaluate((id) => { const v = S.report.pages.flatMap((g) => g.visuals).find((x) => x.id === id); if (v.__t && v.format) v.format.title = v.__t; }, vis.id);

/* ---- extensiones propias de Binam Data (sin equivalente en Desktop): dialogo con resumidos/subyacentes y .xlsx ---- */
const openDlg = () => p.evaluate((id) => OBX.exportDialogExt(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id)), vis.id);
await openDlg(); await p.waitForSelector("#ex-ok");
check((await p.locator("#ex-what option").allInnerTexts()).join("|") === "Datos resumidos|Datos subyacentes", "extension Binam Data: ofrece Datos resumidos y Datos subyacentes");
const fmts = await p.locator("#ex-fmt option").allInnerTexts();
check(fmts.some((t) => /\.xlsx/.test(t)) && fmts.some((t) => /\.csv/.test(t)), "extension Binam Data: ofrece .xlsx y .csv");
await p.selectOption("#ex-fmt", "csv");
r = await dl(() => p.click("#ex-ok"));
check(/\.csv$/.test(r.name) && r.name.startsWith(vis.title.replace(/[^\w\- áéíóúñ]/g, "")), `extension: CSV resumido con el titulo del visual (${r.name})`);

await openDlg(); await p.waitForSelector("#ex-ok"); await p.selectOption("#ex-what", "sub"); await p.selectOption("#ex-fmt", "csv");
r = await dl(() => p.click("#ex-ok"));
check(/subyacentes/.test(r.name), `CSV subyacente: nombre con «(datos subyacentes)» (${r.name})`);
const subCols = r.buf.toString("utf8").split("\r\n")[0].split(",").length;
check(subCols >= sumCols, `el CSV subyacente tiene todas las columnas de la tabla (${subCols})`);

await openDlg(); await p.waitForSelector("#ex-ok"); // xlsx por defecto
r = await dl(() => p.click("#ex-ok"));
check(/\.xlsx$/.test(r.name) && r.buf.slice(0, 2).toString() === "PK", "xlsx resumido descargado y es un zip");
check(zipNames(r.buf).includes("xl/worksheets/sheet1.xml") && zipNames(r.buf).includes("[Content_Types].xml"), "el xlsx tiene las partes de OOXML");
if (pyOk) {
  const j = py("import sys,json,openpyxl\nws=openpyxl.load_workbook(sys.argv[1]).active\nprint(json.dumps([[c.value for c in r] for r in ws.iter_rows()]))", r.file);
  let rows = []; try { rows = JSON.parse(j); } catch { /* ERR */ }
  check(rows.length === sumRows + 1 && rows[0].length === sumCols, `openpyxl lee el xlsx: ${rows.length} filas x ${(rows[0] || []).length} columnas (CSV: ${sumRows + 1} x ${sumCols})`);
  check(rows.slice(1).some((x) => x.some((c) => typeof c === "number")), "las medidas se guardan como numeros, no como texto");
} else skip("openpyxl no esta instalado: xlsx sin lector externo");
// ida y vuelta con el propio conector Excel del motor M
const mr = await p.evaluate(async (f) => { try { return await api("POST", "/api/m/run", { m: `Excel.Workbook(File.Contents(${JSON.stringify(f)}))`, limit: 5 }); } catch (e) { return { error: e.message }; } }, r.file);
check(!mr.error && mr.rows?.length >= 1, "el motor M (Excel.Workbook) abre el xlsx exportado" + (mr.error ? " - " + mr.error : ""));
const x = await p.evaluate(() => Array.from(OBX.xlsx(["a&b", "n"], [["<x>\u0001\"q\"", 1.5], [null, true]], "Hoja:1").slice(0, 4)));
check(x.join() === "80,75,3,4", "OBX.xlsx escribe un zip con cabecera PK");

/* ---- PNG ---- */
const isPng = (buf) => buf.slice(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
const pngInfo = async (buf) => p.evaluate(async (b64) => { const i = new Image(); i.src = "data:image/png;base64," + b64; await i.decode(); const c = document.createElement("canvas"); c.width = i.width; c.height = i.height; const g = c.getContext("2d"); g.drawImage(i, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data, seen = new Set(); for (let k = 0; k < d.length; k += 4 * 97) seen.add(d[k] + "," + d[k + 1] + "," + d[k + 2]); return { w: i.width, h: i.height, colors: seen.size }; }, buf.toString("base64"));
r = await dl(() => p.evaluate(() => ACT.png()));
check(isPng(r.buf) && /\.png$/.test(r.name), `PNG de la pagina actual descargado (${r.name})`);
let pi = await pngInfo(r.buf);
check(pi.w === 1280 && pi.h >= 720, `PNG a 1280 de ancho (${pi.w}x${pi.h})`);
check(pi.colors > 5, `el PNG de la pagina tiene contenido, no esta en blanco (${pi.colors} colores)`);
r = await dl(() => p.evaluate((id) => OBX.exportPng({ visual: S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === id) }), vis.id));
pi = await pngInfo(r.buf);
check(isPng(r.buf) && pi.w < 1280 && pi.w > 50, `PNG de un solo visual recortado (${pi.w}x${pi.h})`);
const nPages = await p.evaluate(() => S.report.pages.length);
r = await dl(() => p.evaluate(() => ACT.pngall()));
if (nPages > 1) check(/\.zip$/.test(r.name) && zipNames(r.buf).length === nPages && zipNames(r.buf).every((s) => /\.png$/.test(s)), `PNG de todas las paginas: zip con ${nPages} imagenes`);
else check(isPng(r.buf), "PNG de la unica pagina");
check(await p.evaluate(() => !document.getElementById("printroot") && !document.body.classList.contains("printing")), "tras exportar no queda la hoja de impresion en el DOM");

/* ---- PowerPoint ---- */
r = await dl(() => p.evaluate(() => ACT.pptx()));
check(/\.pptx$/.test(r.name) && zipNames(r.buf).filter((s) => /^ppt\/slides\/slide\d+\.xml$/.test(s)).length === nPages, `pptx con ${nPages} diapositiva(s)`);
check(zipNames(r.buf).filter((s) => /^ppt\/media\/.*\.png$/.test(s)).length === nPages && zipNames(r.buf).some((s) => /notesSlide1\.xml/.test(s)), "una imagen y una pagina de notas por diapositiva");
if (pyOk) {
  const j = py("import sys,json\nfrom pptx import Presentation\nP=Presentation(sys.argv[1])\nprint(json.dumps([[len(s.shapes),s.shapes[0].shape_type==13,s.notes_slide.notes_text_frame.text] for s in P.slides]))", r.file);
  let sl = []; try { sl = JSON.parse(j); } catch { /* ERR */ }
  check(sl.length === nPages && sl.every((s) => s[0] === 1 && s[1]), `python-pptx abre el pptx: ${sl.length} diapositivas con una imagen cada una` + (sl.length ? "" : " - " + j));
  check(sl.length > 0 && sl.every((s) => /^Página: /.test(s[2])), "las notas llevan el nombre de la pagina y sus visuales");
} else skip("python-pptx no esta instalado: pptx sin lector externo");

/* ---- PDF: hojas de impresion ---- */
const pdf = await p.evaluate(async () => { const n = await M5.pdf({ noPrint: true }); const secs = [...document.querySelectorAll("#printroot .pp")].map((s) => [parseFloat(s.firstElementChild.style.width), parseFloat(s.style.height)]); M5.endPdf(); const css = [...document.styleSheets].flatMap((s) => { try { return [...s.cssRules]; } catch { return []; } }).filter((q) => q.type === CSSRule.PAGE_RULE).map((q) => q.cssText); return { n, secs, css, left: !!document.getElementById("printroot") }; });
check(pdf.n === nPages && pdf.secs.length === nPages, `PDF: una hoja por pagina (${pdf.n})`);
check(pdf.secs.every((s) => s[0] === 1280 && s[1] >= 720), "PDF: hojas de 1280 de ancho y 720 de alto minimo (" + JSON.stringify(pdf.secs) + ")");
check(pdf.css.some((c) => /1280px 720px/.test(c) && /margin: 0/.test(c)), "PDF: @page de 1280x720 sin margenes");
check(!pdf.left, "PDF: la hoja de impresion se retira");

/* R72: en la app, la carpeta de TMDL sale del cuadro nativo, sin escribir la ruta */
await p.evaluate(() => { window.__ops = []; window.__BINAM_NATIVE__ = { call: async (op) => { window.__ops.push(op); return null; } }; });
const picked = await p.evaluate(async () => { const ok = await OBX.exportModel("tmdl"); const r = [ok, window.__ops.join(), !!document.querySelector(".mdl-modal input")]; delete window.__BINAM_NATIVE__; return r; });
check(picked[0] === false && picked[1] === "pickfolder" && picked[2] === false, "R72: Modelo TMDL abre el selector de carpetas " + JSON.stringify(picked));

/* R70 y R71: Exportar a PDF guarda el archivo (sin imprimir) y las imágenes no llevan los botones de los visuales */
await p.evaluate(() => { window.printed = 0; window.print = () => window.printed++; });
r = await dl(() => p.evaluate(() => ACT.pdf()));
const doc = r.buf.toString("latin1");
check(/\.pdf$/.test(r.name) && doc.startsWith("%PDF-") && (doc.match(/\/Type\/Page\//g) || []).length === nPages && doc.includes("/MediaBox[0 0 960 540]") && (await p.evaluate(() => window.printed)) === 0, `R70: PDF descargado, apaisado y sin cuadro de impresión (${r.name})`);
check(await p.evaluate(() => Number(document.querySelectorAll("#canvas .vicons").length > 0)) === 1 && (await p.evaluate(async () => { await M5.pdf({ noPrint: true }); const n = document.querySelectorAll("#printroot :is(.vicons,.vtools,.grip,.rh,.vint)").length; M5.endPdf(); return n; })) === 0, "R71: la copia que se exporta no lleva botones de los visuales");

/* ---- modelo BIM / TMDL ---- */
const probe = await p.evaluate(async () => { try { await api("POST", "/api/export_model", { kind: "bim" }); return "ok"; } catch (e) { return e.message; } });
if (probe !== "ok" && /convert/i.test(probe)) skip("binam-data-convert no disponible (BINAM_CONVERT): BIM/TMDL sin comprobar - " + probe);
else {
  check(probe === "ok", "POST /api/export_model bim responde" + (probe === "ok" ? "" : " - " + probe));
  r = await dl(() => p.evaluate(() => ACT.exportbim()));
  check(/\.bim$/.test(r.name), `BIM descargado (${r.name})`);
  let bim = null; try { bim = JSON.parse(r.buf.toString("utf8")); } catch { /* not JSON */ }
  const nt = await p.evaluate(() => S.model.tables.length);
  check(bim && bim.model.tables.length === nt, `el BIM es JSON con las ${nt} tablas del modelo`);
  const imp = await p.evaluate(async (f) => { try { const x = await api("POST", "/api/import_pbip", { path: f }); return { ok: true, tables: Object.keys(x.load || {}).length }; } catch (e) { return { ok: false, e: e.message }; } }, r.file);
  check(imp.ok, "el BIM exportado se vuelve a abrir (ida y vuelta)" + (imp.ok ? "" : " - " + imp.e));
  await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), original); await p.reload(); await p.waitForSelector("#menutabs .mt"); await wait(600);
  r = await dl(() => p.evaluate(() => ACT.exporttmdl()));
  const names = zipNames(r.buf);
  check(/_TMDL\.zip$/.test(r.name) && names.includes("model.tmdl") && names.some((s) => /^tables\/.+\.tmdl$/.test(s)), `TMDL como zip con model.tmdl y tables/*.tmdl (${names.length} archivos)`);
}

/* ---- Guardar como: .binam se vuelve a abrir con el mismo contenido ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-ok");
check((await p.locator(".mdl-modal .md-b p").first().innerText()).includes(".binam"), "Guardar como anuncia el tipo .binam");
r = await dl(() => p.click("#sa-ok"));
check(/\.binam$/.test(r.name), `Guardar como descarga ${r.name}`);
const saved = JSON.parse(r.buf.toString("utf8"));
await p.evaluate(async (t) => { GDX.dirty.on = false; await openFileText("x.openbi", t); }, r.buf.toString("utf8")); await wait(800);
const back = await p.evaluate(() => api("GET", "/api/project"));
const strip = (j) => JSON.stringify({ t: Object.keys(j.tables).sort(), m: Object.keys(j.measures || {}).sort(), pages: j.report.pages.map((g) => [g.name, g.visuals.length]) });
check(strip(saved) === strip(back), "reabrir el .binam devuelve las mismas tablas, medidas, paginas y visuales");
const csvImp = await p.evaluate(async () => { await openFileText("exportado.csv", "a,b\r\n1,x\r\n2,y\r\n"); return S.model.tables.some((t) => t.name === "exportado"); });
check(csvImp, "un .csv exportado se vuelve a abrir como tabla (ida y vuelta de CSV)");

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
await p.evaluate((j) => api("POST", "/api/project", JSON.stringify(j)), original).catch(() => {});
await b.close();
fs.rmSync(out, { recursive: true, force: true });
console.log(`${pass} passed, ${fail} failed`);
