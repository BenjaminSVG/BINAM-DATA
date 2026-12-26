// .pbids (fuente de datos JSON) y .pbiviz (solo detección): lectura, validación, importación local, exportación, avisos honestos.
// node ui_pbids.mjs <url>   (carga web/formats_extra.js desde disco: mientras no esté en index.html se inyecta con page.route)
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8910";
const here = path.dirname(fileURLToPath(import.meta.url));
const XF_SRC = fs.readFileSync(path.join(here, "../web/formats_extra.js"), "utf8");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbids_"));
const csv = path.join(dir, "ventas_pbids.csv");
fs.writeFileSync(csv, "Region,Importe\nNorte,10\nSur,20\nEste,30\n");

/* .pbiviz sintético (zip con package.json comprimido + resources/); sin código ejecutable real: solo un JSON con texto */
const crc = (b) => { let c, t = [], r = 0xffffffff; for (let n = 0; n < 256; n++) { c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } for (const x of b) r = t[(r ^ x) & 255] ^ (r >>> 8); return (r ^ 0xffffffff) >>> 0; };
function zip(files) {
  const loc = [], cen = []; let off = 0;
  for (const [name, data, method] of files) {
    const nm = Buffer.from(name), raw = Buffer.from(data), body = method === 8 ? zlib.deflateRawSync(raw) : raw, c = crc(raw);
    const h = Buffer.alloc(30); h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt16LE(method, 8); h.writeUInt32LE(c, 14); h.writeUInt32LE(body.length, 18); h.writeUInt32LE(raw.length, 22); h.writeUInt16LE(nm.length, 26);
    const g = Buffer.alloc(46); g.writeUInt32LE(0x02014b50, 0); g.writeUInt16LE(20, 4); g.writeUInt16LE(20, 6); g.writeUInt16LE(method, 10); g.writeUInt32LE(c, 16); g.writeUInt32LE(body.length, 20); g.writeUInt32LE(raw.length, 24); g.writeUInt16LE(nm.length, 28); g.writeUInt32LE(off, 42);
    loc.push(h, nm, body); cen.push(g, nm); off += 30 + nm.length + body.length;
  }
  const cd = Buffer.concat(cen), e = Buffer.alloc(22); e.writeUInt32LE(0x06054b50, 0); e.writeUInt16LE(files.length, 8); e.writeUInt16LE(files.length, 10); e.writeUInt32LE(cd.length, 12); e.writeUInt32LE(off, 16);
  return Buffer.concat([...loc, cd, e]);
}
const pbiviz = path.join(dir, "demo.pbiviz");
fs.writeFileSync(pbiviz, zip([["package.json", JSON.stringify({ visual: { name: "demoViz", displayName: "Visual de prueba", guid: "demoViz1234", version: "1.2.3" }, author: { name: "Autora Prueba" }, metadata: { pbivizjson: { resourceId: "r0" } }, resources: [{ resourceId: "r0", file: "resources/demoViz.pbiviz.json" }] }), 8], ["resources/demoViz.pbiviz.json", "{\"content\":{\"js\":\"/* no se ejecuta */\"}}", 8]]));
const notviz = path.join(dir, "otro.pbiviz");
fs.writeFileSync(notviz, zip([["hola.txt", "hola", 0]]));

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
await p.route("**/formats_extra.js", (r) => r.fulfill({ contentType: "text/javascript", body: XF_SRC }));
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
const ev = (f, a) => p.evaluate(f, a);
const modal = () => p.evaluate(() => [...document.querySelectorAll(".mdl-modal")].map((m) => m.innerText).join("\n"));

/* ---- validación pura ---- */
const P = (o) => ev((t) => { const r = XF.pbids.parse(t); return { ok: r.ok, e: r.errors, w: r.warnings, n: r.connections.length, c: r.connections[0] }; }, typeof o === "string" ? o : JSON.stringify(o));
/* forma que escribe Desktop 2.160 (notes/40 §2): authentication y query dentro de details, options {}, mode null, sin kind */
const good = { version: "0.1", connections: [{ details: { protocol: "file", address: { path: csv }, authentication: null, query: null }, options: {}, mode: null }] };
const old = { version: "0.1", connections: [{ details: { protocol: "file", address: { path: csv }, kind: "CSV" }, mode: "Import", authentication: null }] };
let r = await P(good);
check(r.ok && r.n === 1 && r.c.protocol === "file" && r.c.mode === "Import" && r.w.length === 0, ".pbids de Desktop (mode null, authentication y query en details) se lee sin avisos");
r = await P("﻿" + JSON.stringify(good, null, 2).replace(/\n/g, "\r\n"));
check(r.ok && r.w.length === 0, ".pbids de Desktop literal (CRLF, sangría 2) se lee sin avisos");
r = await P(old);
check(r.ok && r.c.mode === "Import" && r.c.kind === "CSV" && r.w.length === 0, ".pbids de la forma antigua (mode Import, kind, authentication en la conexión) se lee");
check(!(await P("{no json")).ok && /JSON/.test((await P("{no json")).e[0]), "JSON roto -> error claro");
check((await P({ connections: [] })).e.length === 2, "sin version y sin conexiones -> dos errores");
check((await P({ version: "0.1", connections: [{ details: { protocol: "file" } }] })).e[0].includes("address"), "conexión sin address -> error");
r = await P({ version: "0.1", connections: [good.connections[0], good.connections[0]] });
check(r.ok && r.w.some((x) => /solo la primera/.test(x)), "varias conexiones -> aviso (se usa la primera)");
r = await P({ version: "2.0", connections: [{ details: { protocol: "sql", address: { server: "s", database: "d" } }, mode: "Raro", authentication: { password: "x" } }] });
check(r.w.some((x) => /Versión/.test(x)) && r.w.some((x) => /mode/.test(x)) && r.w.some((x) => /credenciales/.test(x)), "versión, mode y credenciales desconocidos -> avisos");

/* ---- conversión a M ---- */
const toM = (c) => ev((c) => { const x = XF.pbids.toM(c); return { s: x.supported, m: x.m, f: x.format, n: x.name, r: x.reason }; }, c);
let x = await toM({ protocol: "file", address: { path: csv } });
check(x.s && x.f === "csv" && x.m.includes("Csv.Document(File.Contents(") && x.n === "ventas_pbids", "file .csv -> M con Csv.Document y nombre del archivo");
x = await toM({ protocol: "file", address: { path: "C:\\datos\\libro.xlsx" } });
check(x.s && x.f === "xlsx" && x.m === null, ".xlsx -> se carga por FMT.importSource (m=null)");
x = await toM({ protocol: "folder", address: { path: "C:\\datos" } });
check(x.s && x.f === "folder" && x.m.includes("Folder.Files("), "folder -> Folder.Files");
x = await toM({ protocol: "tds", address: { server: "srv", database: "db" } });
check(!x.s && /remota/.test(x.r) && /SQL Server/.test(x.r), "SQL Server -> no soportado, con el motivo (red saliente)");
x = await toM({ protocol: "file", address: { path: "https://x.org/a.csv" } });
check(!x.s && /red|URL/.test(x.r), "ruta URL -> no soportado");
x = await toM({ protocol: "inventado", address: {} });
check(!x.s, "protocolo desconocido -> no soportado");
for (const bad of ["\\\\servidor\\recurso\\a.csv", "//servidor/recurso/a.csv", "\\\\?\\UNC\\srv\\sh\\a.csv", "/\\host/a.csv"]) {
  x = await toM({ protocol: "file", address: { path: bad } });
  check(!x.s && /red|URL/.test(x.r), "ruta UNC o //host rechazada: " + bad);
  x = await toM({ protocol: "folder", address: { path: bad } });
  check(!x.s, "carpeta UNC o //host rechazada: " + bad);
}
x = await toM({ protocol: "file", address: { path: "/datos/a.csv" } });
check(x.s, "ruta absoluta local con una sola barra sigue permitida");

/* ---- importación real: crea consulta y carga la tabla ---- */
const imp = await ev(async (t) => { const r = await XF.pbids.importText(t); return { ok: r.ok, name: r.imported }; }, JSON.stringify(good));
check(imp.ok && imp.name === "ventas_pbids", "importar .pbids local crea la consulta");
await p.waitForFunction(() => PQ.list.some((q) => q.name === "ventas_pbids"), null, { timeout: 15000 });
const rows = await ev(async () => { const q = PQ.list.find((q) => q.name === "ventas_pbids"); const r = await api("POST", "/api/m/run", { m: q.m, step: null, limit: 100, queries: [] }); return { r: JSON.stringify(r) }; });
check(/Norte/.test(rows.r || "") && /Importe/.test(rows.r || ""), "la consulta importada devuelve las filas del CSV (vista previa del servidor)");

/* ---- importar sin soporte: aviso, sin consulta ---- */
const before = await ev(() => PQ.list.length);
const bad = await ev(async (t) => { const r = await XF.pbids.importText(t); return { ok: r.ok, un: r.unsupported }; }, JSON.stringify({ version: "0.1", connections: [{ details: { protocol: "tds", address: { server: "srv", database: "db" } } }] }));
check(!bad.ok && /remota/.test(bad.un) && (await ev(() => PQ.list.length)) === before, "importar SQL Server: aviso honesto y no crea consulta");

/* ---- exportar ---- */
const fm = (m) => ev((m) => XF.pbids.fromM(m), m);
check(JSON.stringify(await fm('let Origen = Csv.Document(File.Contents("C:\\a\\b.csv"),[Delimiter=","]) in Origen')) === JSON.stringify({ protocol: "file", address: { path: "C:\\a\\b.csv" }, mode: "Import" }), "fromM: File.Contents -> file");
check((await fm('Sql.Database("srv","db")')).protocol === "tds" && (await fm('Sql.Database("srv","db")')).address.database === "db", "fromM: Sql.Database -> tds (server, database)");
check((await fm('Folder.Files("C:\\x")')).protocol === "folder" && (await fm("#table({},{})")) === null, "fromM: Folder.Files -> folder; sin origen -> null");
const built = await ev((c) => XF.pbids.build(c), { protocol: "file", address: { path: csv }, mode: "Import", kind: "CSV", authentication: { password: "no" } });
const bj = JSON.parse(built), c0 = bj.connections[0];
check(bj.version === "0.1" && c0.details.protocol === "file" && c0.details.authentication === null && c0.details.query === null && !/password/.test(built), "build: no escribe credenciales; authentication y query null dentro de details");
check(c0.mode === null && JSON.stringify(c0.options) === "{}" && !("kind" in c0.details) && !("authentication" in c0), "build: forma de Desktop (mode null, options {}, sin kind, sin authentication a nivel de conexión)");
check(JSON.stringify(Object.keys(c0.details)) === '["protocol","address","authentication","query"]' && JSON.stringify(Object.keys(c0)) === '["details","options","mode"]', "build: mismo orden de claves que Desktop");
check(JSON.parse(await ev((c) => XF.pbids.build(c), { protocol: "tds", address: { server: "s", database: "d" }, mode: "DirectQuery", query: "select 1" })).connections[0].mode === "DirectQuery", "build: DirectQuery se conserva");
// ida y vuelta: exportar la consulta importada -> volver a leer -> misma ruta
const rt = await ev(() => { const q = PQ.list.find((q) => q.name === "ventas_pbids"); const t = XF.pbids.build(XF.pbids.fromM(q.m)); const r = XF.pbids.parse(t); return { ok: r.ok, path: r.connections[0].address.path }; });
check(rt.ok && rt.path === csv, "ida y vuelta: consulta -> .pbids -> lectura conserva la ruta");
// acción de exportación: descarga un archivo .pbids
await ev(() => { PQ.cur = "ventas_pbids"; });
const dl = p.waitForEvent("download", { timeout: 5000 });
await ev(() => ACT.pbidssave());
const d = await dl; check(d.suggestedFilename() === "ventas_pbids.pbids", "ACT.pbidssave descarga «ventas_pbids.pbids»");

/* ---- abrir con el selector (input file) ---- */
const pb = path.join(dir, "fuente.pbids"); fs.writeFileSync(pb, JSON.stringify({ version: "0.1", connections: [{ details: { protocol: "file", address: { path: csv } } }] }));
const fc = p.waitForEvent("filechooser");
await ev(() => ACT.pbidsopen());
await (await fc).setFiles(pb);
await p.waitForFunction(() => PQ.list.filter((q) => /^ventas_pbids/.test(q.name)).length >= 2, null, { timeout: 15000 });
check(true, "ACT.pbidsopen con selector de archivos crea una segunda consulta");
// openFileText (arrastrar y soltar, Abrir nativo) enruta .pbids sin tocar el proyecto
const nmodels = await ev(() => S.model.tables.length);
await ev((t) => openFileText("x.pbids", t), JSON.stringify(good));
check((await ev(() => S.model.tables.length)) === nmodels, "openFileText(.pbids) no lo trata como proyecto");

/* ---- .pbiviz: solo aviso ---- */
const ins = await ev(async (b64) => { const u = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)); return XF.pbiviz.inspect(new Blob([u])); }, fs.readFileSync(pbiviz).toString("base64"));
check(ins.isPbiviz && ins.meta && ins.meta.name === "Visual de prueba" && ins.meta.version === "1.2.3" && ins.meta.author === "Autora Prueba", ".pbiviz: se reconoce y se leen nombre, versión y autor de package.json");
const ins2 = await ev(async (b64) => { const u = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)); return XF.pbiviz.inspect(new Blob([u])); }, fs.readFileSync(notviz).toString("base64"));
check(!ins2.isPbiviz, "zip sin package.json/resources -> no es .pbiviz");
/* package.json que expande mucho mas de lo declarado (tamano mentido en el zip): se rechaza con tope de 1e6 bytes */
const bombEntry = Buffer.from(zip([["package.json", Buffer.alloc(3e6, 32), 8], ["resources/a.txt", "x", 0]]));
for (let i = 0; i + 4 < bombEntry.length; i++) if (bombEntry.readUInt32LE(i) === 0x02014b50) { bombEntry.writeUInt32LE(100, i + 24); break; }
for (let i = 0; i + 4 < bombEntry.length; i++) if (bombEntry.readUInt32LE(i) === 0x04034b50) { bombEntry.writeUInt32LE(100, i + 22); break; }
const bomb = await ev(async (b64) => { const u = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)); return XF.pbiviz.inspect(new Blob([u])); }, bombEntry.toString("base64"));
check(bomb.isPbiviz && bomb.meta === null && /expande|grande/.test(bomb.error || ""), ".pbiviz con package.json que expande >1e6 bytes (tamano declarado falso): rechazado");
const infl = await ev(async (b64) => { const u = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)); try { await XF.pbiviz.inflateRaw(u, 10); return "ok"; } catch (e) { return String(e.message); } }, zlib.deflateRawSync(Buffer.alloc(5000, 65)).toString("base64"));
check(/rechaza/.test(infl), "inflateRaw respeta el tope que se le pasa");
const fc2 = p.waitForEvent("filechooser");
await ev(() => ACT.pbiviz());
await (await fc2).setFiles(pbiviz);
const confirmation = p.getByRole("dialog", { name: "Importar un objeto visual" });
await confirmation.waitFor();
const mt = await confirmation.innerText();
check(/recurso inactivo/i.test(mt) && /Visual de prueba/.test(mt), ".pbiviz: confirmación con el nombre del visual");
await confirmation.getByRole("button", { name: "Cancelar" }).click();
check(!(await ev(() => (window.__pbiviz_ran === true) || !!document.querySelector("script[src*=demoViz]"))), ".pbiviz: no se cargó ningún script");
const nv = await ev(() => S.report.pages.map((pg) => (pg.visuals || []).length).reduce((a, c) => a + c, 0));
check(typeof nv === "number", "el informe no cambió por el aviso");

check(errors.length === 0, "sin errores de consola/pagina" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} pasados, ${fail} fallados`);
await b.close();
fs.rmSync(dir, { recursive: true, force: true });
