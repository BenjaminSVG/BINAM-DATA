// Inicio (Datos y Consultas): Excel real, orígenes recientes, menús ▾, feedback de Actualizar.  node ui_home2.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const here = path.dirname(fileURLToPath(import.meta.url));
const XLSX = path.resolve(here, "../../../oracle/fixtures/book1.xlsx");
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const menuItems = () => p.locator(".mdl-menu button").allInnerTexts();
const caret = (act, label) => p.locator(`.rbtn[data-act="${act}"]${label ? `[aria-label="${label}"]` : ""} .lb > .ico-s`).first().click();

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.click('#menutabs [data-tab="Inicio"]');

/* ---- menús ▾ ---- */
await caret("getdata");
let it = await menuItems();
// Texto visible actualizado por el cambio de marca.
check(it.join("|") === "✓ Nueva experiencia de Binam Queries|Libro de Excel|Modelos semánticos|Flujos de datos|Dataverse|SQL Server|Analysis Services|Texto o CSV|Web|Fuente OData|Consulta en blanco|Aplicaciones de plantilla de informe ↗|Más…", "Obtener datos ▾: entradas y orden medidos (" + it.join("|") + ")");
check(await p.locator("#gd-go").count() === 0, "el ▾ no abre el diálogo, solo el menú");
await p.locator(".mdl-menu button", { hasText: "Más…" }).click();
check(await p.locator(".gd-card").count() === 8, "Más… abre el diálogo Obtener datos (Inicio)");
await p.keyboard.press("Escape");
await p.locator('.rbtn[data-act="getdata"] .lb').first().click({ position: { x: 4, y: 4 } }).catch(() => {});
await p.keyboard.press("Escape");

await caret("view:pq", "Transformar datos");
it = await menuItems();
check(it.join("|") === "Transformar datos|Configuración de origen de datos|Editar parámetros|Editar variables", "Transformar datos ▾ (textos medidos): " + it.join("|"));
check(await p.locator(".mdl-menu button:disabled").allInnerTexts().then((x) => x.join("|")) === "Editar parámetros|Editar variables", "sin parámetros: Editar parámetros y Editar variables desactivados (como Desktop)");
await p.keyboard.press("Escape"); await p.mouse.click(5, 500);
await p.evaluate(() => api("POST", "/api/queries", { name: "ParamX", m: '"1" meta [IsParameterQuery=true, Type="Text", IsParameterQueryRequired=true]', load: false }).then((m) => { S.model = m; }));
await caret("view:pq", "Transformar datos");
await p.locator(".mdl-menu button", { hasText: "Editar parámetros" }).click(); await settle(300);
check(await p.locator(".pq-dlg", { hasText: "Administrar parámetros" }).count() > 0, "Parámetros abre Administrar parámetros");
await p.keyboard.press("Escape"); await settle(200);
await caret("view:pq", "Transformar datos");
await p.locator(".mdl-menu button", { hasText: "Configuración de origen de datos" }).click(); await settle(300);
check(await p.locator(".pq-dlg", { hasText: "Configuración de origen de datos" }).count() > 0, "Configuración de origen de datos abre su diálogo");
await p.keyboard.press("Escape"); await settle(200);
await caret("view:pq", "Transformar datos");
await p.locator(".mdl-menu button", { hasText: /^Transformar datos$/ }).click(); await settle(300);
check(await p.evaluate(() => S.view) === "pq", "Transformar datos abre Binam Queries");
await p.click('#leftnav [data-view="report"]'); await settle(300);

await p.evaluate(async () => { await api("DELETE", "/api/queries?name=ParamX"); S.model.queries = (S.model.queries || []).filter((q) => q.name !== "ParamX"); });
/* ---- Orígenes recientes vacío ---- */
await p.locator('.rbtn[data-act="na:Orígenes recientes"]').click();
it = await menuItems();
check(it.length === 1 && it[0] === "Más…", "Orígenes recientes vacío: solo Más… (medido en Desktop)");
await p.keyboard.press("Escape"); await p.mouse.click(5, 500);

/* ---- Libro de Excel real ---- */
const n0 = await p.evaluate(() => S.model.tables.length);
await p.click('.rbtn[data-act="getdata:Libro de Excel"]');
check(await p.locator("#gdf-path").count() === 1, "Libro de Excel de la cinta abre su ficha de conexión");
const [fc2] = await Promise.all([p.waitForEvent("filechooser"), p.click("#gdf-browse")]);
await fc2.setFiles(XLSX);
await p.click("#gdf-next"); await p.locator(".gdf-leaf").first().waitFor({ timeout: 15000 });
const navTxt = await p.locator(".gdf-navl").innerText();
check(/Hoja|Sheet|Table/i.test(navTxt) && /\[\d+\]/.test(navTxt), "Elegir datos lista hojas/tablas del .xlsx: " + navTxt.replace(/\s+/g, " ").slice(0, 80));
await p.locator(".gdf-leaf input").first().check(); await p.click("#gdf-load"); await settle(1500);
const n1 = await p.evaluate(() => S.model.tables.length);
check(n1 === n0 + 1, "Cargar añade la tabla al modelo (" + n0 + " -> " + n1 + ")");
check(await p.evaluate(() => S.model.queries.some((q) => /Excel\.Workbook/.test(q.m))), "la consulta usa Excel.Workbook");
check(await p.evaluate(() => S.view) === "report", "se carga sin salir del informe");

/* ---- recientes ---- */
await p.locator('.rbtn[data-act="na:Orígenes recientes"]').click();
it = await menuItems();
check(it.some((x) => /^Libro de Excel: book1\.xlsx$/.test(x)), "recientes lista el libro: " + it.join("|"));
await p.locator(".mdl-menu button", { hasText: "book1.xlsx" }).click(); await settle(1500);
check(await p.evaluate(() => S.model.tables.length) === n1 + 1, "clic en un reciente vuelve a cargar la hoja");
const n2 = n1 + 1;
// JSON: ficha con Examinar… -> vista previa -> Cargar
await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await p.fill("#gd-q", "json"); await p.locator('.gd-it[data-n="JSON"]').click();
const [fc3] = await Promise.all([p.waitForEvent("filechooser"), p.click("#gdf-browse")]);
await fc3.setFiles({ name: "datos.json", mimeType: "application/json", buffer: Buffer.from('[{"a":1,"b":"x"},{"a":2,"b":"y"}]') });
await p.click("#gdf-next"); await p.waitForFunction(() => S.view === "pq", null, { timeout: 15000 }); await p.evaluate(async () => { await applyAll(false); setView("report"); }); await settle(1500);
check(await p.evaluate(() => S.model.tables.some((t) => /datos/i.test(t.name))), "JSON desde la ficha carga la tabla");
await p.locator('.rbtn[data-act="na:Orígenes recientes"]').click();
it = await menuItems();
check(it.some((x) => /^JSON: datos$/.test(x)), "recientes incluye JSON");
await p.keyboard.press("Escape"); await p.mouse.click(5, 500);

/* ---- Actualizar ---- */
await caret("refresh");
it = await menuItems();
check(it.join("|") === "Esquema y datos|Esquema|Datos|Programar actualización…", "Actualizar ▾ (textos medidos y la entrada propia de Binam Data): " + it.join("|"));
await p.locator(".mdl-menu button", { hasText: "Esquema y datos" }).click();
// los archivos se importaron desde el navegador (copia en el informe): el aviso lo dice, no afirma haberlos releído
const AVISO = /^Actualización con avisos: Actualizar no vuelve a leer el archivo original de: .+ \(usan una copia guardada en el informe\)\. Vuelve a importarlo para ver los cambios\.$/;
await p.waitForFunction(() => /Actualización con avisos/.test(document.querySelector("#st-msg")?.textContent || ""), null, { timeout: 15000 });
check(AVISO.test(await p.locator("#st-msg").innerText()), "Actualizar todo informa en la barra de estado: " + await p.locator("#st-msg").innerText());
// error legible
await p.evaluate(async () => { await api("POST", "/api/queries", { name: "Rota", m: 'let\n    Origen = Folder.Files("C:\\\\no\\\\existe\\\\zzz")\nin\n    Origen', load: false }); S.model.queries = (S.model.queries || []).concat([{ name: "Rota" }]); });
await p.locator('.rbtn[data-act="refresh"]').first().click({ position: { x: 6, y: 6 } });
await p.waitForFunction(() => /Error al actualizar/.test(document.querySelector("#st-msg")?.textContent || ""), null, { timeout: 15000 });
check(/Error al actualizar: .+/.test(await p.locator("#st-msg").innerText()), "fallo de Actualizar: error legible en estado");
await p.evaluate(() => api("DELETE", "/api/queries?name=Rota"));

/* ---- aviso de nube ---- */
await p.locator('.rbtn[data-act="getdata:Dataverse"]').click();
check(/^No disponible en Binam Data\./.test(await p.locator("#gd-note").innerText()) && /no incluye/.test(await p.locator("#gd-note").innerText()), "Dataverse: ficha con aviso claro de nube (no simula la conexión)");
await p.keyboard.press("Escape");


const real = errors.filter((e) => !/status of 400/.test(e)); // el 400 es el refresco fallido provocado a propósito
check(real.length === 0, "sin errores de consola " + real.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
