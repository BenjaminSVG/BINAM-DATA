// «Examinar…» en la app de escritorio guarda la RUTA (File.Contents), así Actualizar vuelve a leer el archivo.
// En el navegador no hay ruta: el archivo se incrusta, se dice y Actualizar no afirma haberlo releído.  node ui_examinar.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const work = path.resolve(out, "examinar_work"); fs.mkdirSync(work, { recursive: true });
const file = (n, t) => { const p = path.join(work, n); fs.writeFileSync(p, t); return p; };
const csv = file("ventasx.csv", "a;b\n1;x\n");
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
const queries = () => p.evaluate(() => S.model.queries.map((q) => [q.name, q.m]));
const mOf = async (n) => ((await queries()).find((q) => q[0].toLowerCase() === n) || [n, ""])[1];
const rows = (n) => p.evaluate(async (n) => (await api("POST", "/api/m/run", { m: S.model.queries.find((q) => q.name.toLowerCase() === n).m, limit: 50 })).rows.length, n);
const native = (ret) => p.evaluate((ret) => { window.__calls = []; window.__BINAM_NATIVE__ = { call: async (op, a) => { window.__calls.push([op, a && a.kind]); return { path: ret }; } }; }, ret);
const ficha = async (src) => { await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove())); await p.click('#menutabs [data-tab="Inicio"]'); await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: src }).first().click(); };

/* escritorio: ficha Texto o CSV > Examinar */
await native(csv);
await ficha("Texto o CSV");
let chooser = false; p.on("filechooser", () => { chooser = true; });
await p.click("#gdf-browse"); await p.waitForTimeout(500);
check(!chooser && (await p.inputValue("#gdf-path")) === csv, "Examinar usa el cuadro nativo y deja la ruta completa");
if (!chooser && (await p.inputValue("#gdf-path")) === csv) {
  await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th");
  check((await p.inputValue("#gdf-del")) === ";", "con ruta también se detecta el delimitador");
  await p.click("#gdf-load"); await p.waitForFunction(() => S.model.queries.some((q) => q.name === "ventasx"));
  check((await mOf("ventasx")).includes("File.Contents(") && !(await mOf("ventasx")).includes("Text.ToBinary"), "la consulta lee el archivo por su ruta");
  fs.appendFileSync(csv, "2;y\n");
  check((await rows("ventasx")) === 2, "al cambiar el archivo, la consulta ve las filas nuevas");
}
/* escritorio: conectores antiguos (selector genérico) */
const j = file("cosas.json", '[{"a":1}]');
await native(j);
await p.evaluate(() => { document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()); FMT.pickAny("JSON", (f) => FMT.importSource("JSON", { file: f })); });
// JSON pregunta antes el origen de archivo (codificación)
await p.click("[data-ok]");
await p.waitForTimeout(1500);
check(await p.evaluate(() => PQ.list.some((q) => q.name === "cosas" && q.m.includes("File.Contents("))), "el selector genérico también guarda la ruta");

/* navegador: se incrusta y se avisa */
await p.evaluate(() => { delete window.__BINAM_NATIVE__; });
await ficha("Texto o CSV");
await p.locator("#gdf-file").setInputFiles(file("copia.csv", "a,b\n1,x\n"));
await p.waitForTimeout(300);
check(/copiar[aá]/i.test(await p.locator(".mdl-modal").innerText()), "el navegador avisa de que incrusta una copia");
await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th"); await p.click("#gdf-load");
await p.waitForFunction(() => S.model.queries.some((q) => q.name === "copia"));
await p.evaluate(() => ACT.refresh()); await p.waitForTimeout(1500);
const t = await p.evaluate(() => document.body.innerText);
check(t.includes("no vuelve a leer el archivo") && !t.includes("Consultas actualizadas"), "Actualizar no afirma haber leído el archivo original");
console.log(`${pass} PASS, ${fail} FAIL`);
await b.close();
