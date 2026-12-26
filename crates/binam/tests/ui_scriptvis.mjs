// Objetos visuales de script (rvis/pyvis): interfaz, habilitar, ejecutar solo a peticion, errores como texto. node ui_scriptvis.mjs <url> <outdir>
// Servidor de scripting FALSO por page.route (/api/scripting/*): nada se ejecuta de verdad. /api/query es el real del servidor de pruebas.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9_]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith("css") ? "text/css" : "text/javascript" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/* servidor falso de scripting */
const fake = { py: false, r: false, home: "C:\\fake\\py", visualCalls: [], settingsCalls: 0, reply: null };
await ctx.route("**/api/scripting/**", async (route) => {
  const u = new URL(route.request().url()).pathname, m = route.request().method();
  if (u === "/api/scripting/settings" && m === "GET") {
    fake.settingsCalls++;
    return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ python: { enabled: fake.py, home: fake.home }, r: { enabled: fake.r, home: null }, timeout_seconds: 30, warning: "x" }) });
  }
  if (u === "/api/scripting/visual" && m === "POST") {
    fake.visualCalls.push(JSON.parse(route.request().postData()));
    const rep = fake.reply || { status: 200, body: { ok: true, image_png_base64: PNG, stdout: "", stderr: "", truncated: false, millis: 5 } };
    return route.fulfill({ status: rep.status, contentType: "application/json", body: JSON.stringify(rep.body) });
  }
  return route.fulfill({ status: 404, contentType: "application/json", body: "{}" });
});
/* conjunto enorme falso solo cuando el visual pide 150001 filas */
let bigQuery = false;
await ctx.route("**/api/query", async (route) => {
  let body = {}; try { body = JSON.parse(route.request().postData() || "{}"); } catch { /* no JSON */ }
  if (bigQuery && body.limit === 150001) return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ columns: ["a"], rows: Array.from({ length: 150001 }, (_, i) => [i]) }) });
  return route.continue();
});

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.evaluate(() => { S.report.bookmarks = []; S.report.filters = []; });
check(fake.visualCalls.length === 0, "abrir el proyecto no ejecuta ningun script");

const newPage = async () => { await p.evaluate(() => { addPage(); S.page = S.report.pages.length - 1; renderAll(); S.sel = null; S.vtab = "build"; renderViz(); }); await settle(300); };
const sv = (t) => p.locator(`.sv[data-sv-type="${t}"]`);
const vid = () => p.evaluate(() => S.sel);
const dlg = () => p.getByRole("dialog", { name: "Habilitar objetos visuales de script" });

/* ---- 1) Python: añadir el visual -> diálogo medido ---- */
await newPage();
await p.locator('#vizpane .vi[data-type="pyvis"]').click(); await settle(600);
check(await dlg().count() === 1, "pyvis: al añadirlo sale «Habilitar objetos visuales de script»");
const dt = await dlg().innerText();
check(dt.includes("Debe habilitar objetos visuales de script para empezar a crear script de Python.") && dt.includes("pueden ejecutar código de script que puede contener riesgos en cuestiones de seguridad o privacidad."), "pyvis: texto medido del diálogo");
check(await dlg().getByRole("button", { name: "Habilitar", exact: true }).count() === 1 && await dlg().getByRole("button", { name: "Cancelar", exact: true }).count() === 1, "diálogo con «Habilitar» y «Cancelar»");
check(fake.visualCalls.length === 0, "el diálogo no ejecuta nada");

/* ---- 2) Cancelar -> error medido; panel y sus 4 iconos ---- */
await dlg().getByRole("button", { name: "Cancelar", exact: true }).click(); await settle(300);
check(await dlg().count() === 0, "Cancelar cierra el diálogo");
check((await sv("pyvis").locator("[data-sv-err=off]").innerText()).trim() === "Los objetos visuales de script de Python no están habilitados.", "Cancelar: el visual queda con el error medido");
check((await sv("pyvis").locator(".sv-bar b").innerText()) === "Editor de scripts de Python", "panel: título «Editor de scripts de Python»");
check((await sv("pyvis").locator(".sv-empty").innerText()).trim() === "Arrastre campos al área Valores del panel de visualización para iniciar el scripting.", "panel: texto vacío medido");
const tips = await sv("pyvis").locator(".sv-bar button").evaluateAll((bs) => bs.map((x) => [x.getAttribute("aria-label"), x.title, x.disabled]));
check(tips.map((t) => t[0]).join("|") === "Minimizar el panel de scripts|Editar script en IDE externo|Opciones de script|Ejecutar script", "panel: cuatro iconos con los tooltips medidos: " + tips.map((t) => t[0]).join("|"));
check(tips[1][2] === true && /no disponible en Binam Data/.test(tips[1][1]), "«Editar script en IDE externo» deshabilitado con tooltip honesto");
check(tips.every((t) => t[1]), "todos los iconos tienen tooltip (title)");
check(await p.evaluate(() => visual(S.sel)?.type === "pyvis") && await sv("pyvis").count() === 1, "el visual sigue en el lienzo tras Cancelar");
check(await p.locator('#vizpane .well[data-well="values"] h4').first().innerText() === "Valores", "pozo «Valores»");

/* ---- 3) campos de varios tipos en «Valores» ---- */
const id = await vid();
await p.evaluate((id) => { const v = visual(id); v.fields.values = [{ table: "Clientes", column: "Pais" }, { type: "measure", name: "Ventas" }]; v.x = 0; v.y = 0; v.w = 14; v.h = 12; saveReport(); renderCanvas(); renderViz(); }, id);
await settle(600);
check(await sv("pyvis").locator("textarea").isVisible(), "con campos aparece el área de texto del script");
check((await sv("pyvis").locator("textarea").evaluate((t) => getComputedStyle(t).fontFamily)).toLowerCase().includes("mono") || /consolas|courier/i.test(await sv("pyvis").locator("textarea").evaluate((t) => getComputedStyle(t).fontFamily)), "el script se edita en tipografía monoespaciada");
check(await p.locator('#vizpane .well[data-well="values"] .chip').count() === 2, "el pozo «Valores» lista columna y medida");
// añadir una columna y una medida desde la lista de campos usa el pozo «Valores»
await p.evaluate((id) => { S.sel = id; addField({ kind: "measure", name: "Costo" }, visual(id)); addField({ kind: "column", table: "Productos", column: "Categoria", type: "text" }, visual(id)); }, id);
check(await p.evaluate((id) => visual(id).fields.values.map((f) => f.type === "measure" ? f.name : f.column).join(), id) === "Pais,Ventas,Costo,Categoria", "addField coloca columnas y medidas (sin agregar) en «Valores»");
await p.evaluate((id) => { const v = visual(id); v.fields.values = v.fields.values.slice(0, 2); saveReport(); renderCanvas(); renderViz(); }, id);
await settle(400);
await sv("pyvis").locator("textarea").fill("import matplotlib.pyplot as plt\nplt.bar(dataset['Pais'], dataset['Ventas'])\nplt.show()");
await settle(500);
await p.waitForFunction(async () => JSON.stringify(await (await fetch("/api/report")).json()).includes("plt.bar"), null, { timeout: 5000 });
check(true, "el script se guarda con el visual en el informe (GET /api/report)");
check(await p.evaluate(() => !JSON.stringify(S.report, REPORT_REPLACER).includes("data:image")), "la imagen no se guarda en el informe");

/* ---- 4) Habilitar con política apagada: aviso y nada se ejecuta ---- */
fake.py = false;
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(500);
check(await dlg().count() === 1, "«Ejecutar script» sin habilitar vuelve a pedir «Habilitar»");
await dlg().getByRole("button", { name: "Habilitar", exact: true }).click(); await settle(600);
const warn = await sv("pyvis").locator("[data-sv-warn]").innerText();
check(warn.includes("La ejecución de scripts de Python está desactivada: actívala en Opciones"), "Habilitar con la política apagada: aviso «actívala en Opciones»");
check(fake.visualCalls.length === 0, "habilitar con la política apagada NO envía nada");
check(await sv("pyvis").locator("[data-sv-err=off]").count() === 0, "tras Habilitar desaparece el error de «no habilitados»");
check((await fake.settingsCalls) > 0 && !(await p.evaluate(() => JSON.stringify(window.__puts || []))).includes("enabled"), "el visual solo LEE la política (no hay PUT de ajustes)");

/* ---- 5) política activa: Ejecutar envía dataset y confirm_run; pinta la imagen ---- */
fake.py = true;
check(fake.visualCalls.length === 0, "antes de pulsar no se ha ejecutado nada");
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(1200);
check(fake.visualCalls.length === 1, "«Ejecutar script» envía exactamente una petición");
const c0 = fake.visualCalls[0] || {};
check(c0.language === "python" && c0.confirm_run === true && c0.script.includes("plt.bar"), "cuerpo: language, script y confirm_run:true");
check(Array.isArray(c0.dataset?.columns) && c0.dataset.columns.length === 2 && c0.dataset.rows.length > 1, `cuerpo: dataset con 2 columnas y filas (${c0.dataset?.rows?.length})`);
check(new Set((c0.dataset?.rows || []).map((r) => JSON.stringify(r))).size === (c0.dataset?.rows || []).length, "dataset sin filas duplicadas");
check(Number.isInteger(c0.width) && Number.isInteger(c0.height) && c0.width >= 1 && c0.height >= 1 && c0.width <= 4096, `cuerpo: width/height enteros del tamaño del visual (${c0.width}x${c0.height})`);
check(await sv("pyvis").locator('img[src^="data:image/png;base64,"]').count() === 1, "la imagen del servidor se pinta con <img data:image/png;base64>");
check(await sv("pyvis").locator("[data-sv-warn]").count() === 0, "con la política activa desaparece el aviso");
await p.screenshot({ path: out + "/scriptvis_ok.png" });

/* ---- 6) filtro -> marca de desactualizado, sin volver a ejecutar ---- */
check(await sv("pyvis").locator("[data-sv-stale]").count() === 0, "recién ejecutado: sin marca de desactualizado");
await p.evaluate((id) => { const v = visual(id); v.filters.push({ table: "Clientes", column: "Pais", kind: "basic", values: ["España"] }); saveReport(); renderCanvas(); }, id);
await settle(700);
check((await sv("pyvis").locator("[data-sv-stale]").innerText()).trim() === "desactualizado: ejecuta de nuevo", "cambiar un filtro marca «desactualizado: ejecuta de nuevo»");
check(await sv("pyvis").locator("img").count() === 1 && fake.visualCalls.length === 1, "la imagen anterior se conserva y NO se ejecuta de nuevo solo");
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(1000);
check(fake.visualCalls.length === 2 && await sv("pyvis").locator("[data-sv-stale]").count() === 0, "volver a ejecutar limpia la marca");
check(fake.visualCalls[1].dataset.rows.length < c0.dataset.rows.length, "el dataset respeta el filtro actual");

/* ---- 7) errores del servidor como texto ---- */
fake.reply = { status: 400, body: { ok: false, error: "NameError: name 'x' is not defined", stdout: "salida <b>uno</b>", stderr: "<img src=x onerror=\"window.__pwn=1\"><script>window.__pwn=2</script>" } };
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(900);
check((await sv("pyvis").locator("[data-sv-err=run]").innerText()).includes("NameError: name 'x' is not defined"), "error del script visible como texto");
const det = sv("pyvis").locator("details.sv-det");
check(await det.count() === 1 && (await det.locator("pre[data-sv-out=stderr]").textContent()).includes('<img src=x onerror="window.__pwn=1">'), "stderr con <img onerror> se ve como texto");
check(await det.locator("pre img, pre script, pre b").count() === 0 && await sv("pyvis").locator("img").count() === 0, "ningún HTML del servidor se interpreta");
check((await p.evaluate(() => window.__pwn)) === undefined, "el onerror del stderr no se ejecutó");
check((await det.evaluate((d) => d.open)) === false, "stdout/stderr van plegados");
fake.reply = { status: 403, body: { ok: false, error: "La ejecución de scripts de Python está desactivada en Opciones.", stdout: "", stderr: "" } };
fake.py = false;
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(900);
check((await sv("pyvis").locator("[data-sv-err=run]").innerText()).includes("desactivada en Opciones") && await sv("pyvis").locator("[data-sv-warn]").count() === 1, "403 por política apagada: mensaje del servidor y aviso");
fake.reply = { status: 200, body: { ok: true, image_png_base64: "", stdout: "", stderr: "" } };
fake.py = true;
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(700);
check((await sv("pyvis").locator("[data-sv-err=run]").innerText()).includes("no generó ninguna imagen"), "respuesta sin imagen: mensaje claro");
fake.reply = null;

/* ---- 8) más de 150 000 filas ---- */
bigQuery = true;
const before = fake.visualCalls.length;
await sv("pyvis").getByRole("button", { name: "Ejecutar script" }).click(); await settle(2500);
check((await sv("pyvis").locator("[data-sv-err=run]").innerText()).includes("sobrepasa el límite de 150 000 filas"), "dataset > 150 000 filas: mensaje claro");
check(fake.visualCalls.length === before, "con el límite superado no se envía nada al servidor");
bigQuery = false;

/* ---- 9) panel: minimizar y Opciones de script ---- */
await sv("pyvis").getByRole("button", { name: "Minimizar el panel de scripts" }).click(); await settle(200);
check(!(await sv("pyvis").locator("textarea").isVisible()) && await sv("pyvis").getByRole("button", { name: "Expandir o contraer el botón de alternancia" }).count() === 1, "Minimizar pliega el panel (el botón pasa al texto medido)");
await sv("pyvis").getByRole("button", { name: "Expandir o contraer el botón de alternancia" }).click(); await settle(200);
check(await sv("pyvis").locator("textarea").isVisible(), "se vuelve a expandir");
await sv("pyvis").getByRole("button", { name: "Opciones de script" }).click(); await settle(500);
const od = p.getByRole("dialog", { name: "Opciones de script" });
check(await od.count() === 1 && (await od.locator("[data-sv-home]").innerText()) === "C:\\fake\\py", "«Opciones de script» muestra el directorio actual");
check(await od.locator("[data-sv-open-opts]").count() === 1, "…con el enlace a las Opciones de Python");
await od.getByRole("button", { name: "Cerrar", exact: true }).last().click(); await settle(200);

/* ---- 10) R: diálogo y título propios; la habilitación vale para la sesión ---- */
await newPage();
await p.locator('#vizpane .vi[data-type="rvis"]').click(); await settle(500);
check(await dlg().count() === 0, "ya habilitado en la sesión: no vuelve a salir el diálogo");
check((await sv("rvis").locator(".sv-bar b").innerText()) === "Editor de script R", "rvis: título «Editor de script R»");
check(await sv("rvis").locator("[data-sv-err=off]").count() === 0, "rvis: sin error de «no habilitados» tras habilitar");
await p.reload(); await p.waitForSelector("#menutabs .mt"); await settle(400);
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]'); await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await newPage();
await p.locator('#vizpane .vi[data-type="rvis"]').click(); await settle(500);
check(await dlg().count() === 1 && (await dlg().innerText()).includes("para empezar a crear script R."), "tras recargar la página la habilitación se pierde: vuelve el diálogo (texto de R)");
await dlg().getByRole("button", { name: "Cancelar", exact: true }).click(); await settle(300);
check((await sv("rvis").locator("[data-sv-err=off]").innerText()).trim() === "Los objetos visuales de script R no están habilitados.", "rvis: error medido tras Cancelar");

/* ---- 11) un proyecto con script nunca ejecuta al abrirse ---- */
const total = fake.visualCalls.length;
await p.evaluate(async () => {
  const rep = { ...S.report, pages: [{ id: "px", name: "Con script", visuals: [{ id: "vz1", type: "pyvis", x: 0, y: 0, w: 10, h: 9, fields: { groups: [{ table: "Clientes", column: "Pais" }], values: [] }, format: {}, filters: [], interactions: {}, script: "print(1)" }] }] };
  await api("PUT", "/api/report", JSON.stringify(rep)); S.report = await api("GET", "/api/report"); S.page = 0; renderAll();
});
await settle(900);
check(fake.visualCalls.length === total, "cargar un informe con un visual de script no ejecuta nada");
check(await p.evaluate(() => visual("vz1").fields.values.length === 1 && visual("vz1").fields.groups.length === 0), "los campos de proyectos antiguos (pozo anterior) pasan a «Valores»");
check(errors.filter((e) => !/favicon|Failed to load resource|ERR_/.test(e)).length === 0, "sin errores de consola: " + errors.slice(0, 3).join(" | "));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
