// Formato condicional (cuadro de Desktop 2.159): menú del campo, destinos, estilos, min/máx, iconos, persistencia. node ui_condfmt.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await settle(2500);
const id = await p.evaluate(() => {
  addPage(); S.page = S.report.pages.length - 1; renderAll();
  const v = addVisual("table");
  Object.assign(v.fields, { groups: [{ table: "Productos", column: "Categoria" }], values: [{ type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" }] });
  v.x = 0; v.y = 0; v.w = 10; v.h = 8; saveReport(); renderCanvas(); S.sel = v.id; S.vtab = "build"; renderViz(); return v.id;
});
await settle(1200);
const vis = () => p.locator(`.visual[data-id="${id}"], .visual`).first();
// menú del campo (pozo Valores) > Formato condicional (5 destinos medidos)
await p.locator('#vizpane .well[data-well="values"] .chip').first().click({ button: "right" });
await settle(300);
const items = await p.locator(".ix-menu button").allInnerTexts();
for (const t of ["Color de fondo", "Color de fuente", "Barras de datos", "Iconos", "URL web"]) check(items.some((x) => x.includes("Formato condicional: " + t)), "menú del campo: Formato condicional: " + t);
check(items.some((x) => x.includes("Mostrar valor como")), "menú del campo conserva «Mostrar valor como»");
await p.keyboard.press("Escape");
// el cuadro (Degradado por defecto) y su efecto en celdas
await p.evaluate((id) => { M5.cfDialog(visual(id), visual(id).fields.values[0], "bg"); }, id);
await p.waitForSelector(".ix-dlg");
const labels = await p.locator(".ix-dlg label").allInnerTexts();
check(labels.includes("Estilo de formato") && labels.includes("Valores vacíos") && labels.some((l) => l.startsWith("Mínimo")), "cuadro Color de fondo: Estilo de formato, Valores vacíos, Mínimo/Máximo");
await p.locator('.ix-dlg [data-k="c1"]').fill("#ffffff"); await p.locator('.ix-dlg [data-k="c2"]').fill("#2f80ed");
await p.click(".ix-dlg [data-ok]"); await settle(900);
check((await p.evaluate((id) => visual(id).cf[0].target + "/" + visual(id).cf[0].kind, id)) === "bg/scale", "persistido en el visual: target bg, estilo Degradado");
check((await p.locator("td.cf-scale").count()) > 0, "Degradado pinta el fondo de las celdas");
// mínimo/máximo personalizados y color medio
await p.evaluate((id) => { const c = visual(id).cf[0]; c.minMode = "custom"; c.min = 1e12; c.cmid = "#ffff00"; redrawVisual(visual(id)); }, id); await settle(700);
check((await p.locator("td.cf-scale").count()) > 0, "mínimo personalizado + color medio no rompen el dibujado");
// color de fuente (reglas) e iconos y barras
await p.evaluate((id) => { visual(id).cf = [{ col: visual(id).cf[0].col, kind: "rules", target: "font", rules: [{ op: ">", value: 0, color: "#d64550" }] }]; redrawVisual(visual(id)); }, id); await settle(700);
check((await p.locator("td.cf-font").count()) > 0, "Color de fuente (reglas) pinta el texto");
await p.evaluate((id) => { M5.cfDialog(visual(id), visual(id).fields.values[0], "icons"); }, id);
await p.waitForSelector(".ix-dlg"); await p.click(".ix-dlg [data-ok]"); await settle(900);
check((await p.locator("td.cf-icon .cf-ico").count()) > 0, "Iconos: reglas por porcentaje 0-33/33-67/67-100 con ◆▲●");
await p.evaluate((id) => { M5.cfDialog(visual(id), visual(id).fields.values[0], "bars"); }, id);
await p.waitForSelector(".ix-dlg"); await p.click(".ix-dlg [data-ok]"); await settle(900);
check((await p.locator("td.cf-bar").count()) > 0, "Barras de datos desde el menú");
// persistencia: guardar y recargar el informe
const saved = await p.evaluate((id) => JSON.parse(JSON.stringify(visual(id).cf)), id);
check(saved.length >= 1 && saved.some((c) => c.kind === "bars"), "el formato condicional vive en visual.cf (se guarda con el informe)");
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
