// "Guardar como PBIP": el cuadro Guardar como, la carpeta de destino, el aviso, lo que queda en disco (modelo TMDL, tres informes PBIR,
// filtro de pagina y formato editados) y la negativa a sobrescribir. Requiere un servidor con BINAM_CONVERT apuntando a binam-data-convert.
//   node ui_pbipsave.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8850";

const here = path.dirname(fileURLToPath(import.meta.url));
const acme = path.resolve(here, "../../../ext/dashcraft/reference/examples/acme-outfitters/AcmeOutfitters.pbip");
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbipsave_"));
const dest = path.join(out, "salida");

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
const readJson = (f) => JSON.parse(fs.readFileSync(f, "utf8"));
const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));

await p.goto(url); await p.waitForSelector("#menutabs .mt");
const original = await p.evaluate(() => api("GET", "/api/project")); // the server keeps the project between suites: put it back at the end

/* ---- abrir el proyecto Acme (3 informes, filtros, formato) desde la accion de Archivo ---- */
await p.click('#menutabs [data-tab="Archivo"]');
await p.locator('#ribbon .rbtn[data-act="pbip"]').click();
await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", acme); await p.click(".pq-dlg [data-ok]");
await p.waitForSelector("#loadband:not([hidden])", { timeout: 60000 }); await wait(600);
check(await p.evaluate(() => S.report.pages.length === 3), "Acme abierto: 3 paginas en el informe editable");
check(await p.evaluate(() => (S.report.filters || []).length === 1), "el filtro de informe (Status distinto de Cancelled) esta en el informe");

/* ---- cambios en la pagina: un filtro nuevo y el color del titulo de un visual ---- */
const edited = await p.evaluate(() => {
  const pg = S.report.pages[0];
  pg.filters = (pg.filters || []).concat([{ table: "Customers", column: "Segment", kind: "basic", values: ["Corporate", "Consumer"] }]);
  const v = pg.visuals.find((x) => x.type !== "textbox");
  v.format.title = { ...(v.format.title || {}), color: "#112233" };
  saveReport();
  return { page: pg.id, visual: v.id };
});
await wait(500);

/* ---- el cuadro Guardar como ofrece la opcion PBIP ---- */
await p.click('#menutabs [data-tab="Archivo"]');
await p.locator('#ribbon .rbtn[data-act="saveas"]').click();
await p.waitForSelector("#sa-pbip");
check(/Guardar como PBIP/.test(await p.innerText("#sa-pbip")), "el cuadro Guardar como tiene el boton «Guardar como PBIP…»");
check((await p.getAttribute("#sa-pbip", "title")) === "Modelo TMDL e informe PBIR en una carpeta nueva", "el boton explica que crea TMDL y PBIR");

/* ---- cancelar el cuadro de carpeta no escribe nada ---- */
await p.click("#sa-pbip"); await p.waitForSelector(".pq-dlg");
check(/no se sobrescribe nada/.test(await p.innerText(".pq-dlg")), "el cuadro avisa de que no se sobrescribe y de que los datos no se exportan");
await p.click(".pq-dlg .pq-df button:not([data-ok])");
await wait(400);
check(!fs.existsSync(dest), "cancelar no crea la carpeta");

/* ---- guardar ---- */
if (!(await p.locator("#sa-pbip").count())) { await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbip"); }
await p.click("#sa-pbip"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]");
await p.waitForFunction(() => /PBIP guardado/.test(document.querySelector("#toast")?.textContent || ""), null, { timeout: 30000 });
const t1 = await toast();
check(/PBIP guardado/.test(t1) && t1.includes(".pbip"), "aviso de PBIP guardado con la ruta: " + t1.slice(0, 120));
check(await p.evaluate(() => !document.querySelector("#sa-pbip")), "el cuadro Guardar como se cierra");

/* ---- lo que hay en disco ---- */
const files = fs.existsSync(dest) ? walk(dest).map((f) => path.relative(dest, f).replace(/\\/g, "/")) : [];
const pbip = files.find((f) => f.endsWith(".pbip"));
check(!!pbip, "existe el archivo .pbip: " + pbip);
const proj = pbip && readJson(path.join(dest, pbip));
check(proj && proj.artifacts.length === 3, "el .pbip enumera los 3 informes");
check(files.some((f) => /\.SemanticModel\/definition\/model\.tmdl$/.test(f)) && files.some((f) => /\.SemanticModel\/definition\/tables\/Orders\.tmdl$/.test(f)), "modelo TMDL con model.tmdl y la tabla Orders");
const reports = [...new Set(files.filter((f) => /\.Report\//.test(f)).map((f) => f.split("/")[0]))];
check(reports.length === 3, "tres carpetas .Report: " + reports.join(", "));
check(!files.some((f) => /\.(csv|pbix|abf|idf)$/i.test(f)), "no se exportan datos ni .pbix");
const page = readJson(path.join(dest, files.find((f) => f.endsWith(`pages/${edited.page}/page.json`) && f.startsWith(proj.artifacts[0].report.path))));
const flt = page.filterConfig?.filters || [];
check(flt.some((f) => f.field?.Column?.Property === "Segment" && JSON.stringify(f.filter).includes("'Corporate'") && JSON.stringify(f.filter).includes("'Consumer'")), "el filtro de pagina editado esta en page.json (Segment = Corporate, Consumer)");
const vis = readJson(path.join(dest, files.find((f) => f.endsWith(`visuals/${edited.visual}/visual.json`) && f.startsWith(proj.artifacts[0].report.path))));
check(JSON.stringify(vis.visual.visualContainerObjects.title).includes("'#112233'"), "el color del titulo editado esta en visualContainerObjects");
const rep = readJson(path.join(dest, files.find((f) => f === `${proj.artifacts[0].report.path}/definition/report.json`)));
check((rep.filterConfig?.filters || []).length === 1 && JSON.stringify(rep.filterConfig).includes("'Cancelled'"), "el filtro de informe sigue en report.json");
check(files.some((f) => f.endsWith("page.json") && readJson(path.join(dest, f)).pageBinding), "las paginas de tooltip y de obtencion de detalles conservan su vinculo (pageBinding)");

/* ---- no sobrescribe ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await p.locator('#ribbon .rbtn[data-act="saveas"]').click(); await p.waitForSelector("#sa-pbip");
const before = files.length;
await p.click("#sa-pbip"); await p.waitForSelector(".pq-dlg");
await p.fill(".pq-dlg input", dest); await p.click(".pq-dlg [data-ok]"); await wait(1500);
const t2 = await toast();
check(/already exists|ya existe|refusing|sobrescrib/i.test(t2), "segundo guardado en la misma carpeta: rechazado con motivo (" + t2.slice(0, 140) + ")");
check(walk(dest).length === before, "la carpeta no cambia tras el rechazo");

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 160) : ""));
await p.evaluate((j) => api("POST", "/api/project", j), original);
console.log(`\n${pass} passed, ${fail} failed`);
fs.rmSync(out, { recursive: true, force: true });
await b.close();
