// Visual de Python contra el servidor REAL con el venv de D: (pandas + matplotlib). node ui_scriptvis_real.mjs <url> <outdir>
// Ejecutado por verify_native.ps1 con APPDATA aislado (el servidor guarda los ajustes de scripting alli). Activa la politica por la API real con
// confirm_script_exec y la APAGA al final. Sin venv (BINAM_TEST_PYTHON_HOME o D:\obi-build\script\venv) se salta con aviso.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const home = process.env.BINAM_TEST_PYTHON_HOME || (fs.existsSync("D:\\obi-build\\script\\venv") ? "D:\\obi-build\\script\\venv" : null);
if (!home) { console.log("SKIP: sin venv de Python con pandas y matplotlib (BINAM_TEST_PYTHON_HOME)"); console.log("0 passed, 0 failed"); process.exit(0); }
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
const settle = (ms = 500) => p.waitForTimeout(ms);
try {
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  const rq = ctx.request;
  const get = async () => (await rq.get(url + "/api/scripting/settings")).json();
  check((await get()).python.enabled === false, "la politica de Python empieza apagada (APPDATA aislado)");
  const sin = await rq.put(url + "/api/scripting/settings", { data: { python: { enabled: true, home } } });
  check(sin.status() === 400 || sin.status() === 403, "activar sin confirm_script_exec lo rechaza el servidor (" + sin.status() + ")");
  const on = await rq.put(url + "/api/scripting/settings", { data: { python: { enabled: true, home }, timeout_seconds: 30, confirm_script_exec: true } });
  check(on.status() === 200 && (await get()).python.enabled === true, "la politica se activa por la API real con confirm_script_exec");

  await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 });
  await p.evaluate(() => { addPage(); S.page = S.report.pages.length - 1; renderAll(); S.sel = null; S.vtab = "build"; renderViz(); });
  await settle(300);
  await p.locator('#vizpane .vi[data-type="pyvis"]').click(); await settle(500);
  await p.getByRole("dialog", { name: "Habilitar objetos visuales de script" }).getByRole("button", { name: "Habilitar", exact: true }).click(); await settle(600);
  check(await p.locator("[data-sv-warn]").count() === 0, "Habilitar con la politica activa: sin aviso");
  const id = await p.evaluate(() => S.sel);
  await p.evaluate((id) => { const v = visual(id); v.fields.values = [{ table: "Clientes", column: "Pais" }, { type: "measure", name: "Ventas" }]; v.x = 0; v.y = 0; v.w = 14; v.h = 12; saveReport(); renderCanvas(); }, id);
  await settle(600);
  const sv = p.locator('.sv[data-sv-type="pyvis"]');
  await sv.locator("textarea").fill("import matplotlib.pyplot as plt\nprint('filas', len(dataset))\nplt.bar(dataset['Pais'], dataset['Ventas'])\nplt.show()");
  await sv.getByRole("button", { name: "Ejecutar script" }).click();
  await p.waitForSelector('.sv img[src^="data:image/png;base64,"]', { timeout: 60000 });
  const src = await sv.locator("img").getAttribute("src");
  const png = Buffer.from(src.split(",")[1], "base64");
  check(png.length > 200 && png.subarray(1, 4).toString() === "PNG", `el servidor real devuelve un PNG de matplotlib (${png.length} bytes)`);
  const wh = [png.readUInt32BE(16), png.readUInt32BE(20)];
  check(wh[0] > 10 && wh[1] > 10, `PNG ${wh.join("x")} acorde con el tamaño del visual`);
  check((await sv.locator("pre[data-sv-out=stdout]").textContent()).startsWith("filas "), "stdout real visible (plegado) como texto");
  await p.screenshot({ path: out + "/scriptvis_real.png" });

  await sv.locator("textarea").fill("raise ValueError('<img src=x onerror=window.__pwn=1>')");
  await sv.getByRole("button", { name: "Ejecutar script" }).click();
  await p.waitForSelector(".sv [data-sv-err=run]", { timeout: 60000 });
  const e = await sv.locator("[data-sv-err=run]").innerText() + (await sv.locator("pre[data-sv-out=stderr]").count() ? await sv.locator("pre[data-sv-out=stderr]").textContent() : "");
  check(/ValueError|<img src=x/.test(e) && await sv.locator("[data-sv-err=run] img, pre img").count() === 0 && (await p.evaluate(() => window.__pwn)) === undefined, "error real del script como texto, sin interpretar HTML");
} finally {
  const off = await ctx.request.put(url + "/api/scripting/settings", { data: { python: { enabled: false } } });
  const st = await (await ctx.request.get(url + "/api/scripting/settings")).json();
  check(off.status() === 200 && st.python.enabled === false, "la politica se apaga al final");
  check(errors.length === 0, "sin errores de pagina: " + errors.slice(0, 2).join(" | "));
  console.log(`${pass} passed, ${fail} failed`);
  await b.close();
}
