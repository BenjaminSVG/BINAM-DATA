// Carpetas de visualización, categoría de datos, sinónimos y tabla de fechas marcada: node ui_meta.mjs <url> <outdir>
// Todo sin medir contra Desktop (la sesión no tuvo Desktop abierto): ver notes/18-metadatos-modelo.md.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const A = (method, path, body) => p.evaluate(async ([m, u, bd]) => { const r = await fetch(u, { method: m, headers: bd == null ? {} : { "Content-Type": "application/json" }, body: bd == null ? undefined : JSON.stringify(bd) }); let j = null; try { j = await r.json(); } catch {} return { s: r.status, j }; }, [method, path, body]);
const meta = (b_, k) => p.evaluate(([b_, k]) => ((S.model.meta || {})[b_] || {})[k] || {}, [b_, k]);

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(500);

await p.click('#leftnav [data-view="model"]'); await wait(600);
const selCol = async (t, c) => {
  const cell = p.locator(`#mdl-diagram .mcard[data-t="${t}"] .mc-r[data-c="${c}"]`).first();
  await cell.scrollIntoViewIfNeeded().catch(() => {});
  const bx = await cell.boundingBox(); if (bx) await p.mouse.click(bx.x + bx.width / 2, bx.y + bx.height / 2);
  await wait(500);
};

/* ---- carpeta de visualización ---- */
await selCol("Productos", "Producto");
check(await p.locator("#pr-folder").count() === 1, "propiedades de columna: «Carpeta de visualización»");
await p.fill("#pr-folder", " Catalogo \\ Nombres "); await p.locator("#pr-folder").dispatchEvent("change"); await wait(600);
check((await meta("cols", "Productos[Producto]")).folder === "Catalogo\\Nombres", "la carpeta se normaliza y se guarda (Catalogo\\Nombres)");
await p.fill("#pr-folder", "Catalogo"); await p.locator("#pr-folder").dispatchEvent("change"); await wait(500);
await selCol("Productos", "Precio");
await p.fill("#pr-folder", "Catalogo\\Importes"); await p.locator("#pr-folder").dispatchEvent("change"); await wait(500);

await p.click('#leftnav [data-view="report"]'); await wait(600);
const tbl = p.locator('#fieldtree .tbl', { has: p.locator('.thead', { hasText: "Productos" }) }).first();
if (!(await tbl.evaluate((e) => e.classList.contains("open")))) await tbl.locator(".thead").click(); await wait(300);
check(await tbl.locator('.dfold[data-folder="Catalogo"]').count() === 1, "panel Datos: carpeta «Catalogo» bajo Productos");
check(await tbl.locator('.dfold[data-folder="Catalogo"] .fname').count() === 1, "carpeta cerrada: no muestra sus campos (solo su nombre)");
await tbl.locator('.dfold[data-folder="Catalogo"] > .dfhead').click(); await wait(300);
check(await tbl.locator('.dfold[data-folder="Catalogo"] .dfold[data-folder$="Importes"]').count() === 1 && await tbl.locator('.dfold[data-folder="Catalogo"] > .dfbody > .field').count() === 1, "carpeta abierta: subcarpeta «Importes» y el campo Producto");
await tbl.locator('.dfold[data-folder$="Importes"] > .dfhead').click(); await wait(300);
check((await tbl.locator('.dfold[data-folder$="Importes"] .field .fname').allInnerTexts()).join() === "Precio", "la subcarpeta contiene Precio");
check((await tbl.locator(':scope > .cols > .field .fname').allInnerTexts()).every((n) => !["Precio", "Producto"].includes(n)), "los campos con carpeta no se repiten sueltos");
const f1 = await tbl.locator('.dfold[data-folder$="Importes"] .field').first().getAttribute("draggable");
check(f1 === "true", "el campo dentro de la carpeta sigue siendo arrastrable");

/* ---- categoría de datos ---- */
await p.click('#leftnav [data-view="model"]'); await wait(600);
await selCol("Clientes", "Ciudad");
const opts = await p.locator("#pr-cat option").allInnerTexts();
check(opts[0] === "Sin categorizar" && opts.includes("Ciudad") && opts.includes("País o región") && !opts.includes("Latitud"), "texto: lista con Ciudad y País, sin Latitud/Longitud: " + opts.join("|"));
await p.selectOption("#pr-cat", "City"); await wait(600);
check((await meta("cols", "Clientes[Ciudad]")).cat === "City", "elegir «Ciudad» guarda cat=City");
await selCol("Productos", "Precio");
const nopts = await p.locator("#pr-cat option").allInnerTexts();
check(nopts.join("|") === "Sin categorizar|Código postal|Latitud|Longitud", "número: solo Código postal, Latitud y Longitud: " + nopts.join("|"));
await p.selectOption("#pr-cat", "Latitude"); await wait(600);
check((await meta("cols", "Productos[Precio]")).cat === "Latitude", "Latitud guardada en una columna numérica");
let r = await A("POST", "/api/datacategory", { table: "Clientes", name: "Cliente", category: "Latitude" });
check(r.s === 400, "motor: Latitud en texto se rechaza (400)");

/* ---- efecto en mapas ---- */
const w = await p.evaluate(() => { const f = { kind: "column", table: "Productos", column: "Precio", type: "number" }; return { well: wellFor({ type: "map", fields: {} }, f)[0], agg: defaultAggOf(f), tbl: wellFor({ type: "table", fields: {} }, f)[0] }; });
check(w.well === "lat" && w.agg === "AVERAGE", "mapa: una columna Latitud va al pozo Latitud y se promedia");
check(w.tbl !== "lat", "otros visuales no se ven afectados");
const ord = await p.evaluate(() => MET.geoOrder({ table: "Clientes", column: "Ciudad" }));
check(JSON.stringify(ord) === JSON.stringify(["city", "region", "country"]), "mapa: categoría Ciudad fija el orden de geocodificación");

/* ---- sinónimos ---- */
await p.fill("#pr-syn", " valor, Tarifa ,valor"); await p.locator("#pr-syn").dispatchEvent("change"); await wait(600);
check(JSON.stringify((await meta("cols", "Productos[Precio]")).syn) === JSON.stringify(["valor", "Tarifa"]), "sinónimos: limpios y sin duplicados");
check(await p.evaluate(() => MET.syns("Precio").includes("Tarifa")), "Q&A: los sinónimos se resuelven por nombre de campo");

/* ---- tabla de fechas: el motor la distingue ---- */
await A("DELETE", "/api/datetable?table=Calendario", null);
r = await A("POST", "/api/dax", { query: 'EVALUATE SELECTCOLUMNS(INFO.VIEW.TABLES(), "n", [Name], "c", [DataCategory])' });
const cat = (rows, n) => (rows.find((x) => x[0] === n) || [])[1];
check(cat(r.j.results[0].rows, "Calendario") == null, "sin marca: Calendario sin categoría");
r = await A("POST", "/api/datetable", { table: "Calendario", column: "Fecha" });
check(r.s === 200, "motor: marcar Calendario[Fecha]");
r = await A("POST", "/api/dax", { query: 'EVALUATE SELECTCOLUMNS(INFO.VIEW.TABLES(), "n", [Name], "c", [DataCategory])' });
check(cat(r.j.results[0].rows, "Calendario") === "Time" && cat(r.j.results[0].rows, "Ventas") == null, "INFO.VIEW.TABLES: solo Calendario es «Time»");
r = await A("POST", "/api/datetable", { table: "Calendario", column: "Mes" });
check(r.s === 400, "motor: una columna que no es fecha se rechaza");
r = await A("POST", "/api/datetable", { table: "Ventas", column: "Fecha" });
check(r.s === 400 && /únic/.test(JSON.stringify(r.j)), "motor: fechas duplicadas se rechazan");
await A("POST", "/api/datetable", { table: "Calendario", column: "Fecha" });
await p.evaluate(async () => { S.model = await api("GET", "/api/model"); });

/* ---- exportación TMDL ---- */
await p.click('#leftnav [data-view="tmdl"]'); await p.waitForSelector("#tmdl-text"); await wait(500); await p.evaluate(() => ACT.tmdlreload()); // R82: la vista abre con la bienvenida; el script se genera a petición
const tm = await p.inputValue("#tmdl-text");
check(tm.includes("\t\tdisplayFolder: Catalogo\\Nombres") === false && tm.includes("\t\tdisplayFolder: Catalogo\\Importes"), "TMDL: displayFolder de la columna");
check(tm.includes("\t\tdataCategory: City") && tm.includes("\t\tdataCategory: Latitude"), "TMDL: dataCategory de las columnas");
check(tm.includes("\t\tannotation OpenBI_Synonyms = valor, Tarifa"), "TMDL: sinónimos como anotación");
check(/table Calendario\n\tdataCategory: Time/.test(tm) && /column Fecha[^]*?\t\tisKey/.test(tm), "TMDL: tabla de fechas con dataCategory: Time e isKey");

/* ---- persiste con el proyecto ---- */
const proj = (await A("GET", "/api/project", null)).j;
check(proj.meta.cols["Productos[Precio]"].folder === "Catalogo\\Importes" && proj.meta.cols["Clientes[Ciudad]"].cat === "City" && proj.meta.tables.Calendario.date === "Fecha", "el proyecto guarda carpeta, categoría y tabla de fechas");

check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 2).join(" | "));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
