// Chrome test: contextual tabs, dialogs, options persistence, themes, TMDL view, no silent no-op buttons: node ui_chrome.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|Target page, context or browser has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } }); // Playwright rechaza una promesa interna al cerrar (inocuo, tras el resumen)
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const tabs = () => p.locator("#menutabs .mt").allInnerTexts();
const modal = () => p.locator(".mdl-modal");

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
// Esperar al informe que carga el botón, incluso si el servidor abrió ya el ejemplo.
const previousReport = await p.waitForFunction(() => S.report);
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForFunction((report) => S.report !== report, previousReport);
await previousReport.dispose();
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.click('#menutabs [data-tab="Inicio"]');

/* ---- contextual tabs ---- */
check(!(await tabs()).includes("Formato"), "sin selección no hay pestaña Formato");
await p.locator(".visual").first().click({ position: { x: 30, y: 30 } });
await p.waitForSelector('#menutabs [data-tab="Formato"]', { timeout: 3000 });
let t = await tabs();
check(t.includes("Formato") && t.includes("Datos y detalles"), "visual seleccionado: aparecen Formato y Datos y detalles");
check(t.indexOf("Formato") > t.indexOf("Ayuda"), "las pestañas contextuales van después de Ayuda");
check(await p.locator('#menutabs [data-tab="Formato"].ctx').count() === 1, "Formato lleva el color de pestaña contextual");
await p.click('#menutabs [data-tab="Formato"]');
check((await p.locator("#ribbon .rg-name").allInnerTexts()).join("|").includes("Organizar"), "Formato: grupo Organizar");
const z0 = await p.evaluate(() => page().visuals.findIndex((v) => v.id === S.sel));
await p.click('#ribbon [data-act="front"]'); await settle(300);
const z1 = await p.evaluate(() => page().visuals.findIndex((v) => v.id === S.sel));
check(z1 === (await p.evaluate(() => page().visuals.length)) - 1 && z1 >= z0, "Traer al frente mueve el visual al final del orden Z");
await p.click('#ribbon [data-act="align"]'); check(await p.locator(".mdl-menu button").count() === 6, "Alinear abre menú con 6 opciones"); await p.evaluate(() => document.querySelectorAll(".mdl-menu").forEach((x) => x.remove()));
await p.click('#menutabs [data-tab="Datos y detalles"]'); await p.click('#ribbon [data-act="astable"]'); await settle(400);
check(await p.evaluate(() => !!visual(S.sel)._asTable), "Datos y detalles: Mostrar como tabla");
await p.click('#ribbon [data-act="astable"]'); await settle(300);
await p.mouse.click(1400, 150); await p.evaluate(() => deselect()); await settle(500);
t = await tabs();
check(!t.includes("Formato") && (await p.locator('#menutabs .mt.on').innerText()) === "Inicio", "al deseleccionar desaparecen las pestañas y vuelve Inicio");

/* ---- Herramientas de columna / medida ---- */
await p.click('#leftnav [data-view="data"]'); await settle(600);
await p.locator("#datapreview th").first().click(); await p.waitForSelector('#menutabs [data-tab="Herramientas de columna"]', { timeout: 3000 });
check(true, "vista de tabla: columna seleccionada muestra Herramientas de columna");
await p.click('#leftnav [data-view="model"]'); await settle(600);
await p.locator("#fieldtree .field.measure").first().click(); await p.waitForSelector('#menutabs [data-tab="Herramientas de medida"]', { timeout: 3000 });
check(true, "vista de modelo: medida seleccionada muestra Herramientas de medida");
await p.click('#leftnav [data-view="report"]'); await settle(400);

/* ---- no silent no-ops: every ribbon button either acts or explains ---- */
const bad = [];
for (const tab of ["Inicio", "Insertar", "Modelado", "Diseño", "Ver", "Optimizar", "Ayuda", "Archivo"]) {
  await p.click(`#menutabs [data-tab="${tab}"]`);
  const n = await p.locator("#ribbon .rbtn").count();
  for (let i = 0; i < n; i++) {
    const btn = p.locator("#ribbon .rbtn").nth(i), act = await btn.getAttribute("data-act"), lb = await btn.getAttribute("aria-label");
    if (!act) bad.push(tab + ":" + lb);
    if (act && act.startsWith("na:")) { await btn.click(); await settle(80); if ((await modal().count()) === 0 && (await p.locator(".mdl-menu").count()) === 0) bad.push("sin diálogo " + tab + ":" + lb); await p.keyboard.press("Escape"); await modal().evaluateAll((m) => m.forEach((x) => x.remove())); await p.locator(".mdl-menu").evaluateAll((m) => m.forEach((x) => x.remove())); }
  }
}
check(bad.length === 0, "ningún botón de la cinta queda sin acción ni explicación " + bad.join(","));
await p.click('#menutabs [data-tab="Inicio"]');
await p.click('[data-act="publish"]'); await p.locator("dialog").getByRole("button", { name: "Carpeta compartida", exact: true }).click(); check((await modal().innerText()).includes("¿Desea guardar los cambios?"), "Publicar con cambios pide guardar (medido)"); await p.click("#pub-save"); await modal().waitFor(); await p.locator("#comp-elegir").waitFor(); check((await modal().innerText()).includes("Elige una carpeta"), "Publicar publica en una carpeta compartida (equivalente local)");
await modal().evaluateAll((m) => m.forEach((x) => x.remove()));

/* ---- Obtener datos ---- */
await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await modal().waitFor();
await p.locator('.gd-sb[data-p="Nuevo"]').click(); // la ventana nueva abre en Inicio; los chips están en Nuevo (ui_home4 cubre la ventana completa)
const cats = await p.locator(".gd-cat").allInnerTexts();
check(["Todo", "Archivo", "Base de datos", "Microsoft Fabric", "Power Platform", "Azure", "Servicios en línea", "Otro"].every((c) => cats.includes(c)), "Obtener datos: lista completa de categorías");
check((await p.locator("#gd-go").count()) === 0, "sin botón Conectar: un clic en el origen abre su ficha (medido)");
await p.fill("#gd-q", "csv"); check((await p.locator(".gd-it").count()) === 1, "búsqueda filtra a Texto o CSV");
await p.locator(".gd-it").click();
const [fc] = await Promise.all([p.waitForEvent("filechooser"), p.click("#gdf-browse")]);
check(!!fc, "Examinar… de la ficha Texto o CSV abre el selector de archivos");
await p.click("#gdf-cancel");
await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await p.fill("#gd-q", "teradata"); await p.locator(".gd-it", { hasText: "Base de datos Teradata" }).click();
check((await p.locator("#gd-note").innerText()).includes("no incluye"), "conector sin soporte: mensaje honesto");
await p.keyboard.press("Escape");

/* ---- Introducir datos ---- */
await p.click('.rbtn[data-act="enter"]'); await p.fill("#en-name", "Manual"); await p.fill("#en-text", "A,B\n1,x\n2,y"); await p.click("#en-ok"); await settle(800);
check(await p.evaluate(() => S.model.tables.some((x) => x.name === "Manual" && x.rows === 2)), "Introducir datos crea la tabla");

/* ---- Opciones: persistencia ---- */
await p.click('.tbi[data-act="options"]'); await modal().waitFor();
const oc = await p.locator(".op-c").allInnerTexts();
// notas/46 §1 (Desktop 2.160): las categorías medidas son «Editor de Power Query», «DirectQuery», «Script de R» y «Creación de scripts de Python»
check(["General", "Carga de datos", "Editor de Binam Queries", "DirectQuery", "Script de R", "Creación de scripts de Python", "Seguridad", "Privacidad", "Configuración regional", "Configuración de página"].every((c) => oc.includes(c)), "Opciones: categorías de Desktop");
await p.locator('.op-c[data-c="General"]').click(); await p.locator('input[data-k="grid"]').check();
await p.locator('input[data-k="statusbar"]').uncheck(); await p.click("#op-ok"); await settle(300);
check(await p.locator(".statusbar").isHidden() && await p.evaluate(() => S.grid), "Opciones aplican barra de estado y cuadrícula");
await p.reload(); await p.waitForSelector(".visual", { timeout: 20000 }); await settle(600);
check(await p.locator(".statusbar").isHidden() && await p.locator("#canvas.grid").count() === 1, "Opciones persisten tras recargar");
await p.evaluate(() => localStorage.removeItem("binam.options"));

/* ---- Acerca de / Guardar como / iniciar sesión ---- */
await p.click('#menutabs [data-tab="Ayuda"]'); await p.click('[data-act="about"]'); check((await modal().innerText()).includes("Binam Data Analysis 0.1"), "Acerca de muestra versión"); await p.keyboard.press("Escape");
await p.click("#btn-signin"); await p.click("#gh-perfil"); check((await modal().innerText()).includes("se guarda en este equipo") && (await p.locator("#perfil-nombre").count()) === 1, "Iniciar sesión abre el perfil local"); await p.keyboard.press("Escape");
await p.click('#menutabs [data-tab="Archivo"]');
const dl = p.waitForEvent("download"); await p.click('[data-act="saveas"]'); await p.fill("#sa-name", "prueba"); await p.click("#sa-ok");
check((await dl).suggestedFilename() === "prueba.binam", "Guardar como descarga con el nombre elegido");

/* ---- Temas ---- */
await p.click('#menutabs [data-tab="Diseño"]'); await p.locator('.thm[data-i="1"]').click(); await settle(300);
check(await p.evaluate(() => S.report.theme === 1 && getComputedStyle(document.querySelector("#canvas")).getPropertyValue("--c1").trim() === "#3a7ed8"), "tema aplicado a los colores del lienzo");
await p.click('.rbtn[data-act="themegal"]'); check((await p.locator(".th-it").count()) === 7, "Galería de temas lista 7 temas"); await p.keyboard.press("Escape");

/* ---- TMDL ---- */
await p.click('#leftnav [data-view="tmdl"]'); await p.waitForSelector("#tmdl-text");
// R82: bienvenida comentada, sin nada que aplicar, y el modelo en árbol
check((await p.inputValue("#tmdl-text")).startsWith("//") && (await p.locator("#tmdl-apply").isDisabled()) && (await p.locator("#tmdl-prev").isDisabled()), "TMDL: bienvenida con Aplicar y Vista previa desactivados");
check((await p.locator("#fieldtree .mnode > .thead").allInnerTexts()).map((x) => x.trim()).join() === "Culturas,Expresiones,Funciones,Grupos de cálculo,Medidas,Perspectivas,Relaciones,Roles,Tablas", "TMDL: la pestaña Modelo es un árbol por categorías");
await p.locator('#fieldtree [data-cat="Tablas"] > .thead').dblclick();
const tx = await p.inputValue("#tmdl-text");
check(/^table /m.test(tx) && /measure /.test(tx) && /^relationship /m.test(tx), "TMDL generado: tablas, medidas y relaciones");
check(await p.locator("#menutabs .mt").allInnerTexts().then((x) => x.join() === "Archivo,Inicio,Ayuda"), "TMDL: pestañas Archivo, Inicio, Ayuda");
await p.fill("#tmdl-text", tx + "\ntable Ventas\n\tmeasure 'Total TMDL' = SUM(Ventas[Cantidad])\n");
await p.click("#tmdl-prev"); await settle(800); check((await p.inputValue("#tmdl-text")).length > 0 && (await p.locator("#tmdl-out").innerText()).includes("Crear medida Total TMDL"), "Vista previa lista los cambios");
await p.click("#tmdl-apply"); await settle(800);
check(await p.evaluate(() => S.model.measures.some((m) => m.name === "Total TMDL")), "Aplicar crea la medida en el modelo");
await p.fill("#tmdl-text", "table Ventas\n\tmeasure Mala = SUM(Ventas[NoExiste]\n"); await p.click("#tmdl-apply"); await settle(500);
check((await p.locator("#tmdl-prob").innerText()).includes("(1)") || (await p.locator("#tmdl-out").innerText()).includes("Problemas"), "TMDL inválido no se aplica y se informa");
await p.click('#menutabs [data-tab="Inicio"]'); await p.screenshot({ path: out + "/chrome_tmdl.png" });

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
