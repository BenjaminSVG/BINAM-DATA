// Inicio (Obtener datos): ventana nueva (Inicio/Nuevo/Recientes/OneLake/Tabla en blanco/Consulta en blanco), búsqueda difusa, menús ▾ medidos, Más objetos visuales, Nueva medida.  node ui_home4.mjs <url> <outdir>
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
const settle = (ms = 400) => p.waitForTimeout(ms);
const menuItems = () => p.locator(".mdl-menu button").allInnerTexts();
const caret = (act, label) => p.locator(`.rbtn[data-act="${act}"]${label ? `[aria-label="${label}"]` : ""} .lb > .ico-s`).first().click();
const names = () => p.locator(".gd-it").evaluateAll((e) => e.map((x) => x.dataset.n));
const search = async (t) => { await p.fill("#gd-q", t); await settle(150); return names(); };
const openWin = async () => { await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await p.waitForSelector(".gd2"); };
const close = async () => { await p.keyboard.press("Escape"); await p.mouse.click(5, 500); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.click('#menutabs [data-tab="Inicio"]');

/* ---- ventana Obtener datos: barra lateral e Inicio ---- */
await openWin();
check((await p.locator(".gd-sb").allInnerTexts()).join("|") === "Inicio|Nuevo|Datos recientes|Catálogo de OneLake|Tabla en blanco|Consulta en blanco", "barra lateral con los 6 destinos medidos");
check((await p.locator(".gd-main h2").first().innerText()) === "Elegir origen de datos", "abre en Inicio: Elegir origen de datos");
// Texto visible actualizado por el cambio de marca.
check((await p.locator(".gd-card").evaluateAll((e) => e.map((x) => x.dataset.n))).join("|") === "Libro de Excel|Base de datos de SQL Server|Carpeta de SharePoint|Texto o CSV|Flujos de datos (heredado)|Flujos de datos|Dataverse|Lista de SharePoint Online", "Nuevos orígenes: 8 fichas en el orden medido");
const h3 = await p.locator(".gd-main h3").allInnerTexts();
check(h3.includes("Nuevos orígenes") && h3.includes("Datos recientes (vista previa)") && h3.includes("Catálogo de OneLake"), "secciones de Inicio: " + h3.join(" / "));
check(await p.locator(".gd-tab").allInnerTexts().then((x) => x.join("|")) === "Recientes|Favoritos" && /Aún no hay datos recientes\./.test(await p.locator(".gd-rec").innerText()), "Datos recientes: pestañas Recientes/Favoritos y texto vacío medido");
check(!/Presentamos la nueva experiencia/i.test(await p.locator(".mdl-modal").innerText()), "sin aviso promocional 'Presentamos la nueva experiencia'");
check((await p.locator("#gd-go").count()) === 0 && (await p.locator(".md-f button:visible").allInnerTexts()).join("|") === "Cancelar", "la ventana solo tiene Cancelar (medido: un clic en el origen abre su ficha)");

/* ---- aviso de nube al elegir lo no soportado ---- */
/* SQL Server ya NO está en esta lista: desde DirectQuery T6 tiene ficha operativa (ver ui_getdata y ui_dq). */
for (const [n, re] of [["Dataverse", /^No disponible en Binam Data\. Requiere una conexión a un servicio en la nube que Binam Data no incluye/]]) {
  await p.locator(`.gd-card[data-n="${n}"]`).click();
  check(re.test(await p.locator("#gd-note").innerText()) && await p.locator("#gdf-next").isDisabled(), n + ": ficha con aviso «No disponible en Binam Data» y Siguiente desactivado");
  await p.click("#gdf-back");
}
check(await p.locator(".gd2").count() === 1, "Atrás vuelve a la ventana (Inicio)");

/* ---- Nuevo: chips, orden medido, búsqueda difusa ---- */
await p.locator('.gd-sb[data-p="Nuevo"]').click();
check((await p.locator(".gd-cat").allInnerTexts()).join("|") === "Todo|Archivo|Base de datos|Microsoft Fabric|Power Platform|Azure|Servicios en línea|Otro", "chips medidos (Todo … Otro)");
let all = await names();
check(all.slice(0, 7).join("|") === "Libro de Excel|Texto o CSV|XML|JSON|Carpeta|PDF|Parquet", "orden medido de la rejilla: " + all.slice(0, 7).join("|"));
check(all.indexOf("Base de datos de SQL Server") > all.indexOf("Parquet") && all.includes("Snowflake") && all.includes("Lakehouse") && all.includes("SQLite") && all.includes("Página web"), "rejilla incluye bases de datos, Fabric, Página web y SQLite");
await p.locator('.gd-cat[data-cat="Archivo"]').click();
all = await names();
check(all.includes("JSON") && all.includes("Carpeta") && !all.includes("Snowflake"), "chip Archivo filtra");
await p.locator('.gd-cat[data-cat="Todo"]').click();
check((await search("excel")).join("|") === "Libro de Excel", "búsqueda exacta: excel");
check((await search("exel")).includes("Libro de Excel"), "errata 'exel' encuentra Libro de Excel");
check((await search("EXCEL")).includes("Libro de Excel"), "mayúsculas");
check((await search("analiticos")).includes("Datos y analíticos de Bloomberg"), "sin acento 'analiticos' encuentra «analíticos»");
check((await search("analíticos")).includes("Datos y analíticos de Bloomberg"), "con acento");
check((await search("carpta")).includes("Carpeta"), "errata 'carpta' encuentra Carpeta");
check((await search("postgre")).includes("Base de datos PostgreSQL"), "subcadena 'postgre' encuentra PostgreSQL");
check((await search("snowflke")).includes("Snowflake"), "errata larga 'snowflke' (distancia 1)");
check((await search("csv")).join("|") === "Texto o CSV", "csv solo Texto o CSV (sin falsos positivos cortos)");
check((await search("zzzzzz")).length === 0 && /Ningún origen coincide/.test(await p.locator(".gd-main").innerText()), "sin resultados: mensaje");
check(await p.locator("mark").count() === 0, "sin resaltado si no hay coincidencia");
await search("sql");
check(await p.locator(".gd-it .gd-n mark").count() > 0, "las coincidencias se resaltan");
await p.fill("#gd-q", ""); await settle(150);
check((await p.locator(".gd-main h2").first().innerText()) === "Elegir origen de datos", "vaciar el buscador desde Inicio vuelve a Inicio");

/* búsqueda desde Inicio salta a resultados */
await p.fill("#gd-q", "sqlite"); await settle(150);
check((await names()).join("|") === "SQLite", "buscar en Inicio muestra resultados: SQLite");
await p.locator(".gd-it").click();
check(!(await p.locator("#gd-note").innerText()) && await p.locator("#gdf-path").isEnabled(), "SQLite es soportado: ficha sin aviso y con ruta editable");
await p.keyboard.press("Escape");

/* ---- Catálogo de OneLake, recientes ---- */
await openWin();
await p.locator('.gd-sb[data-p="Catálogo de OneLake"]').click();
check((await p.locator(".gd-main").innerText()).includes("Requiere una conexión a un servicio en la nube"), "Catálogo de OneLake: aviso de nube");
await p.locator('.gd-sb[data-p="Datos recientes"]').click();
check(/Aún no hay datos recientes\./.test(await p.locator(".gd-main").innerText()), "Datos recientes vacío");
await p.keyboard.press("Escape");

/* ---- Consulta en blanco: consulta M vacía ---- */
const nq = await p.evaluate(() => (S.model.queries || []).length);
await openWin();
await p.locator('.gd-sb[data-p="Consulta en blanco"]').click(); await p.click("#gdf-next"); await settle(1500);
check(await p.locator(".mdl-modal").count() === 0, "Consulta en blanco cierra la ventana");
const qs = await p.evaluate(() => (S.model.queries || []).map((q) => q.name + "::" + q.m));
check(qs.length >= nq + 1 || await p.evaluate(() => typeof PQ !== "undefined" && PQ.list.some((q) => /Consulta/.test(q.name))), "Consulta en blanco crea una consulta M nueva (" + qs.slice(-1)[0] + ")");

await p.evaluate(() => setView("report")); await settle(300); // Siguiente abre el editor de Power Query (medido)
/* ---- Tabla en blanco: tabla vacía editable ---- */
await openWin();
await p.locator('.gd-sb[data-p="Tabla en blanco"]').click();
await p.locator(".pq-enter").waitFor({ timeout: 8000 });
check(await p.locator(".pq-enter th.add:not(.rn)").count() === 1 && await p.locator(".pq-enter th.rn.add").count() === 1, "Tabla en blanco: cuadrícula editable (+ columna, + fila)");
await p.locator(".pq-enter tbody td input").first().fill("hola");
await p.locator(".pq-enter th.add:not(.rn)").click();
check(await p.locator(".pq-enter thead input").count() === 2, "se puede añadir una columna");
await p.keyboard.press("Escape"); await settle(300);
await p.keyboard.press("Escape"); await settle(300);
await p.locator(".pq-dlg [data-ok]").first().click({ timeout: 2000 }).catch(() => {});
await settle(500);
await p.evaluate(() => document.querySelectorAll(".pq-dlg, .mdl-modal").forEach((x) => x.remove()));

/* ---- menús ▾ medidos ---- */
if (await p.evaluate(() => S.view) !== "report") await p.click('#leftnav [data-view="report"]');
await settle(300);
await caret("refresh");
check((await menuItems()).join("|") === "Esquema y datos|Esquema|Datos|Programar actualización…", "Actualizar ▾: Esquema y datos | Esquema | Datos (medidos) y Programar actualización… (propia)");
await p.locator(".mdl-menu button", { hasText: /^Esquema$/ }).click();
await p.waitForFunction(() => /Actualiz|No hay consultas/.test(document.querySelector("#st-msg")?.textContent || ""), null, { timeout: 15000 });
check(true, "Esquema informa en la barra de estado: " + await p.locator("#st-msg").innerText());
await caret("view:pq", "Transformar datos");
check((await menuItems()).join("|") === "Transformar datos|Configuración de origen de datos|Editar parámetros|Editar variables", "Transformar datos ▾ con los textos medidos");
await p.keyboard.press("Escape"); await p.mouse.click(5, 500);
await p.locator('.rbtn[data-act="na:Orígenes recientes"]').click();
check((await menuItems()).join("|") === "Más…", "Orígenes recientes vacío: solo Más… (medido)");
await close();

/* ---- Más objetos visuales ---- */
await p.locator('.rbtn[data-act="na:Más objetos visuales"]').click();
check((await menuItems()).join("|") === "De AppSource|De mis archivos", "Más objetos visuales ▾: De AppSource | De mis archivos");
check(await p.locator(".mdl-menu button", { hasText: "De AppSource" }).isDisabled() && /Requiere una conexión a un servicio en la nube/.test(await p.locator(".mdl-menu button", { hasText: "De AppSource" }).getAttribute("title")), "De AppSource desactivado con aviso de nube");
const [fcv] = await Promise.all([p.waitForEvent("filechooser"), p.locator(".mdl-menu button", { hasText: "De mis archivos" }).click()]);
check((await fcv.isMultiple()) === false, "De mis archivos abre el selector de archivos");
await fcv.setFiles({ name: "grafico.pbiviz", mimeType: "application/octet-stream", buffer: Buffer.from("PK") });
await p.locator(".mdl-modal").waitFor();
check((await p.locator(".mdl-modal").innerText()).includes("Paquete ZIP dañado"), "De mis archivos rechaza un ZIP dañado");
const expectedBadZip = errors.findIndex((message) => /status of 400 \(Bad Request\)/.test(message));
if (expectedBadZip >= 0) errors.splice(expectedBadZip, 1);
await p.keyboard.press("Escape");

/* ---- Nueva medida en la tabla seleccionada ---- */
const tbls = await p.evaluate(() => S.model.tables.map((t) => t.name));
const target = tbls[tbls.length - 1];
await p.locator("#fieldtree .tbl .thead", { hasText: target }).first().click();
await p.click('#ribbon [data-act="newmeasure"]');
await p.waitForSelector("#fb-name");
check((await p.inputValue("#fb-name")) === "Medida" && (await p.locator(".fb-eq").innerText()) === "=" && (await p.inputValue("#fb-expr")) === "", "Nueva medida: barra con 'Medida =' y fórmula vacía");
check((await p.inputValue("#fb-home")) === target, "la medida se crea en la tabla seleccionada (" + target + ")");
await p.keyboard.press("Escape");

const real = errors.filter((e) => !/status of 400/.test(e));
check(real.length === 0, "sin errores de consola " + real.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
