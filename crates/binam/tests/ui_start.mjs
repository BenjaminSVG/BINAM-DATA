// Pantalla de Inicio (como Power BI Desktop 2.159): arranque limpio, tarjetas, Recomendado, Recientes, filtros y vuelta a Inicio.  node ui_start.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9031";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 300) => p.waitForTimeout(ms);
const vis = (sel) => p.evaluate((s) => { const e = document.querySelector(s); return !!e && !e.hidden && e.getClientRects().length > 0; }, sel);
const txt = (sel) => p.evaluate((s) => document.querySelector(s)?.innerText.replace(/\s+/g, " ").trim() ?? null, sel);
const box = (sel) => p.evaluate((s) => { const r = document.querySelector(s)?.getBoundingClientRect(); return r ? { w: Math.round(r.width), h: Math.round(r.height), x: Math.round(r.x), y: Math.round(r.y) } : null; }, sel);
const modal = () => p.evaluate(() => { const m = document.querySelector(".mdl-modal"); return m ? (m.getAttribute("aria-label") || m.innerText.slice(0, 60)) : null; });
const closeModal = async () => { await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove())); await wait(150); };
const fresh = async (q = "?start=1", seed) => {
  await p.goto(url + "/"); await p.evaluate((s) => { try { localStorage.removeItem("binam.recent"); localStorage.removeItem("binam.start.banner"); if (s) localStorage.setItem("binam.recent", JSON.stringify(s)); } catch (e) { /* */ } }, seed || null);
  await p.goto(url + "/" + q); await p.waitForSelector("#menutabs .mt"); await wait(500);
};

/* ---- 0. los navegadores automatizados sin ?start=1 no ven Inicio (las demás suites no cambian) ---- */
await fresh("");
check(!(await vis("#startscreen")), "navegador automatizado sin ?start=1: no se muestra Inicio (compatibilidad con las demás suites)");

/* ---- 1. arranque limpio: la vista Inicio con todos sus elementos ---- */
await fresh("?start=1");
check(await vis("#startscreen"), "arranque limpio sin archivo: se muestra la pantalla de Inicio");
const sb = await box(".st-side");
check(sb && sb.w === 243, `barra lateral de 243 px (${sb && sb.w})`);
const navs = await p.evaluate(() => [...document.querySelectorAll(".st-side .st-nav")].map((b) => b.innerText.trim()));
check(JSON.stringify(navs) === JSON.stringify(["Inicio", "Abrir", "Iniciar sesión", "Opciones y configuración", "Acerca de"]), "barra lateral: Inicio, Abrir | Iniciar sesión, Opciones y configuración, Acerca de (" + navs.join(", ") + ")");
check(await p.evaluate(() => document.querySelector("#st-n-home").classList.contains("on")), "«Inicio» está seleccionado");
check(await p.evaluate(() => !!document.querySelector(".st-side hr")), "hay un separador sobre las opciones inferiores");
check(!(await vis("#st-n-back")), "sin informe abierto no hay «Volver al informe»");
check(await vis("#st-banner") && (await vis("#st-banner-go")) && (await vis("#st-banner-x")), "banner con icono, texto, botón y X de cierre");
check(/Binam Data/.test(await txt("#st-banner")) && !/FabCon|Microsoft|FABNOTEPBI/i.test(await txt("#st-banner")), "el banner es de Binam Data (sin publicidad de Microsoft)");
check((await txt(".st-sec-h h2")) === "Seleccione un origen de datos o empiece con un informe en blanco", "título de la sección de orígenes");
const cards = await p.evaluate(() => [...document.querySelectorAll(".st-card")].map((c) => { const r = c.getBoundingClientRect(); return [c.innerText.trim(), Math.round(r.width), Math.round(r.height)]; }));
check(JSON.stringify(cards.map((c) => c[0])) === JSON.stringify(["Informe en blanco", "Catálogo de OneLake", "Libro de Excel", "SQL Server", "Empezar con datos de muestra", "Obtener datos de otros orígenes"]), "seis tarjetas en orden (" + cards.map((c) => c[0]).join(" | ") + ")");
check(cards.every((c) => c[1] === 160 && c[2] === 160), "tarjetas de 160x160 px");
check(await p.evaluate(() => [...document.querySelectorAll(".st-card")].every((c) => c.querySelector("svg"))), "cada tarjeta tiene su icono");
check(/No disponible/.test(await p.evaluate(() => document.querySelector("#st-card-onelake").title)), "Catálogo de OneLake: tooltip explica que no está disponible");
const heads = await p.evaluate(() => [...document.querySelectorAll(".st-sec-h h2")].map((h) => h.innerText));
check(heads[1] === "Recomendado", "sección «Recomendado»");
check(await vis("#st-rec-prev") && (await vis("#st-rec-next")), "flechas < > de Recomendado");
check((await txt("#st-rec-intro")) === "Introducción: ¿Qué es Binam Data?" && (await p.evaluate(() => !!document.querySelector("#st-rec-intro .st-art svg"))), "tarjeta «Introducción» con ilustración y pie");
check(await p.evaluate(() => [...document.querySelectorAll(".st-chev")].length === 2), "los títulos tienen chevron");
const pills = await p.evaluate(() => [...document.querySelectorAll(".st-pill")].map((x) => { const c = getComputedStyle(x); return [x.innerText, c.backgroundColor, c.color]; }));
check(pills.length === 2 && pills[0][0] === "Recientes" && pills[1][0] === "Compartido conmigo", "pestañas Recientes y Compartido conmigo");
check(pills[0][1] === "rgb(0, 0, 0)" && pills[0][2] === "rgb(255, 255, 255)", "«Recientes» activa: fondo negro, texto blanco");
check(/Filtrar por palabra clave/.test(await p.evaluate(() => document.querySelector("#st-filter").placeholder)) && (await vis("#st-filter-btn")), "buscador «Filtrar por palabra clave» y botón Filtro");
check(JSON.stringify(await p.evaluate(() => [...document.querySelectorAll(".st-th [role=columnheader]")].map((x) => x.innerText))) === JSON.stringify(["Nombre", "Ubicación", "Abierto"]), "tabla: columnas Nombre, Ubicación, Abierto");
check(/Aún no hay archivos recientes/.test(await txt("#st-empty") || ""), "sin recientes: mensaje de lista vacía");
check((await p.evaluate(() => document.elementFromPoint(800, 500).closest("#startscreen") !== null)), "Inicio cubre toda la ventana (la cinta no es accesible detrás)");

/* ---- 2. banner descartable y chevrons ---- */
await p.click("#st-banner-x"); await wait(150);
check(!(await vis("#st-banner")), "la X cierra el banner");
await p.click('.st-chev[data-sec="src"]'); await wait(150);
check(!(await vis(".st-cards")), "el chevron contrae la sección de orígenes");
await p.click('.st-chev[data-sec="src"]'); await wait(150);
check(await vis(".st-cards"), "y la vuelve a expandir");

/* ---- 3. clic en cada tarjeta ---- */
await p.click("#st-card-onelake"); await wait(400);
check(/OneLake/.test(await p.evaluate(() => document.querySelector(".mdl-modal")?.innerText || "")) && /no usa cuentas|no se conecta|no est/i.test(await p.evaluate(() => document.querySelector(".mdl-modal")?.innerText || "")) && (await vis("#startscreen")), "Catálogo de OneLake: abre el catálogo con el aviso de no disponible y sigue en Inicio");
await closeModal();
await p.click("#st-card-excel"); await wait(600);
check(!!(await modal()) && /Excel/.test(await p.evaluate(() => document.querySelector(".mdl-modal")?.innerText || "")), "Libro de Excel: abre la ficha de Obtener datos de Excel");
await closeModal();
await p.click("#st-card-sql"); await wait(600);
check(!!(await modal()) && /SQL Server/.test(await p.evaluate(() => document.querySelector(".mdl-modal")?.innerText || "")), "SQL Server: abre la ficha de SQL Server");
await closeModal();
await p.click("#st-card-more"); await wait(600);
check(!!(await modal()) && /Elegir origen de datos|Nuevos orígenes|Obtener datos/.test(await p.evaluate(() => document.querySelector(".mdl-modal")?.innerText || "")), "Obtener datos de otros orígenes: abre Obtener datos");
await closeModal();
check(await vis("#startscreen"), "tras cancelar los diálogos sigue la pantalla de Inicio");
await p.click("#st-intro, #st-rec-intro"); await wait(300);
check(/Introducción/.test((await modal()) || ""), "tarjeta Introducción: abre la guía propia");
await closeModal();
await p.click("#st-n-about"); await wait(300);
check(!!(await modal()), "Acerca de: abre el diálogo"); await closeModal();
await p.click("#st-n-opts"); await wait(300);
check(/Opciones/.test((await modal()) || ""), "Opciones y configuración: abre las opciones"); await closeModal();
await p.click("#st-n-signin"); await wait(300);
check((await modal()) === "Cuenta de GitHub", "Iniciar sesión: cuenta de GitHub"); await p.click("#gh-perfil"); check((await modal()) === "Perfil local", "Cuenta de GitHub: perfil local"); await closeModal();

await p.click("#st-card-sample"); await p.waitForFunction(() => !document.querySelector("#startscreen") || document.querySelector("#startscreen").hidden, null, { timeout: 20000 }); await wait(600);
check(!(await vis("#startscreen")), "Empezar con datos de muestra: carga el ejemplo y oculta Inicio");
check((await p.evaluate(() => S.model.tables.length)) > 0 && (await p.evaluate(() => document.querySelectorAll("#canvas .visual").length)) > 0, "el informe de muestra tiene tablas y objetos visuales");

/* ---- 4. volver a Inicio desde el informe ---- */
await p.click('#menutabs [data-tab="Archivo"]'); await wait(200);
check(await vis('#ribbon [data-act="startscreen"]') && (await vis('#ribbon [data-act="closereport"]')), "Archivo tiene «Inicio» y «Cerrar informe»");
await p.click('#ribbon [data-act="closereport"]'); await wait(300);
check(await vis("#startscreen"), "Cerrar informe: vuelve a la pantalla de Inicio");
check(!(await vis("#st-n-back")), "informe cerrado: sin «Volver al informe»");
let rows = await p.evaluate(() => [...document.querySelectorAll(".st-row")].map((r) => r.innerText.replace(/\s+/g, " ")));
check(rows.length === 1 && /Ejemplo de Binam Data/.test(rows[0]) && /hace un momento/.test(rows[0]), "Recientes lista el ejemplo recién abierto (" + rows[0] + ")");
await p.click("#st-card-sample"); await p.waitForFunction(() => document.querySelector("#startscreen").hidden, null, { timeout: 20000 }); await wait(600);
await p.evaluate(() => START.show()); await wait(200);
check(await vis("#st-n-back"), "con un informe abierto aparece «Volver al informe»");
await p.click("#st-n-back"); await wait(300);
check(!(await vis("#startscreen")) && (await p.evaluate(() => document.querySelectorAll("#canvas .visual").length)) > 0, "«Volver al informe» muestra el informe sin perderlo");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('#ribbon [data-act="startscreen"]'); await wait(300);
check(await vis("#startscreen"), "Archivo > Inicio también muestra la pantalla de Inicio");
await p.keyboard.press("Escape"); await wait(200);
check(!(await vis("#startscreen")), "Esc vuelve al informe abierto");

/* ---- 5. Informe en blanco ---- */
await p.evaluate(() => START.show()); await wait(200);
await p.click("#st-card-blank"); await wait(1200);
check(!(await vis("#startscreen")), "Informe en blanco: oculta Inicio");
check((await p.evaluate(() => S.model.tables.length)) === 0 && (await p.evaluate(() => document.querySelectorAll("#canvas .visual").length)) === 0, "Informe en blanco: sin tablas ni objetos visuales");
check(JSON.stringify(await p.locator("#welcome .wl-card").allInnerTexts()) === JSON.stringify(["Importar datos de Excel", "Importar datos de SQL Server", "Pegar datos en una tabla en blanco", "Usar datos de muestra"]) && (await p.locator("#welcome h2").innerText()) === "Agregar datos al informe" && (await p.inputValue("#projname")) === "Sin título", "R73: informe vacío con la bienvenida y el título «Sin título»");

/* ---- 6. Recientes con archivos, filtro y buscador ---- */
const now = Date.now();
await fresh("?start=1", [
  { name: "Ventas 2026.binam.json", kind: "project", loc: "C:\\Informes", t: now - 11 * 3600e3 },
  { name: "Clientes.csv", kind: "file", loc: "C:\\Datos", t: now - 3 * 86400e3 },
  { name: "Ejemplo de Binam Data", kind: "sample", loc: "Binam Data", t: now - 2 * 60e3 },
]);
rows = await p.evaluate(() => [...document.querySelectorAll(".st-row")].map((r) => [...r.querySelectorAll(".st-c")].map((c) => c.innerText.trim())));
check(rows.length === 3, "Recientes lista 3 archivos");
check(rows[0][0] === "Ventas 2026.binam.json" && rows[0][1] === "C:\\Informes" && rows[0][2] === "hace 11 horas", "fila: Nombre, Ubicación y «hace 11 horas»");
check(rows[1][2] === "hace 3 días" && rows[2][2] === "hace 2 minutos", "tiempos relativos en días y minutos");
await p.fill("#st-filter", "clien"); await wait(200);
rows = await p.evaluate(() => [...document.querySelectorAll(".st-row")].map((r) => r.innerText));
check(rows.length === 1 && /Clientes/.test(rows[0]), "el buscador filtra por palabra clave");
check(await p.evaluate(() => document.activeElement.id === "st-filter"), "el buscador conserva el foco al escribir");
await p.fill("#st-filter", "zzz"); await wait(200);
check(/Ningún archivo coincide/.test(await txt("#st-empty") || ""), "sin coincidencias: mensaje");
await p.fill("#st-filter", "c:\\datos"); await wait(200);
check((await p.evaluate(() => document.querySelectorAll(".st-row").length)) === 1, "el buscador también filtra por ubicación");
await p.fill("#st-filter", ""); await wait(200);
await p.click("#st-filter-btn"); await wait(200);
check(await vis(".st-fmenu"), "el botón Filtro abre su menú");
await p.click('.st-fmenu input[data-k="sample"]'); await wait(200);
check((await p.evaluate(() => document.querySelectorAll(".st-row").length)) === 2, "Filtro: desmarcar «Datos de muestra» oculta esa fila");
await p.click('.st-fmenu input[data-k="file"]'); await p.click('.st-fmenu input[data-k="sample"]'); await wait(200);
check((await p.evaluate(() => [...document.querySelectorAll(".st-row")].map((r) => r.innerText).join("|"))).includes("Ventas") && (await p.evaluate(() => document.querySelectorAll(".st-row").length)) === 2, "Filtro: combinar tipos");
await p.mouse.click(900, 700); await wait(150);
check(!(await vis(".st-fmenu")), "un clic fuera cierra el menú del filtro");
await p.click('.st-pill[data-tab="Compartido conmigo"]'); await wait(200);
check(/carpeta compartida/.test(await txt("#st-empty") || "") && (await p.locator("#st-shared-open").count()) === 1 && (await p.evaluate(() => document.querySelector('.st-pill[data-tab="Compartido conmigo"]').classList.contains("on"))), "Compartido conmigo: permite abrir un informe compartido");
await p.click('.st-pill[data-tab="Recientes"]'); await wait(200);
await p.evaluate(() => { document.querySelector("#st-filter").value = ""; });
// clic en una fila reciente: el ejemplo se vuelve a abrir
await p.evaluate(() => { START.show(); }); await wait(200);
await p.locator(".st-row", { hasText: "Ejemplo de Binam Data" }).click(); await p.waitForFunction(() => document.querySelector("#startscreen").hidden, null, { timeout: 20000 }); await wait(500);
check(!(await vis("#startscreen")) && (await p.evaluate(() => S.model.tables.length)) > 0, "clic en un reciente del ejemplo lo abre");
const rec = await p.evaluate(() => JSON.parse(localStorage.getItem("binam.recent")));
check(rec.length === 3 && rec[0].name === "Ejemplo de Binam Data", "el reciente reabierto sube al principio sin duplicarse");

/* ---- 7. abrir un CSV por la vía de archivos lo registra en Recientes ---- */
await p.evaluate(async () => { await openFileText("Pedidos.csv", "Id,Importe\n1,10\n2,20\n"); });
await wait(500);
rec[0] = await p.evaluate(() => JSON.parse(localStorage.getItem("binam.recent"))[0]);
check(rec[0].name === "Pedidos.csv" && rec[0].kind === "file", "abrir un CSV lo añade a Recientes");

check(await p.evaluate(() => {
  const prev = window.__BINAM_NATIVE__, ipc = window.ipc;
  try {
    const sent = [];
    window.ipc = { postMessage: s => sent.push(JSON.parse(s)) };
    window.__BINAM_NATIVE__ = { recent: [] };
    START.remember({name:"Libro.pbix",kind:"project",path:"C:/Libro.pbix"});
    return sent[0].op === "recent" && sent[0].items[0].name === START.recent()[0].name;
  } finally { window.__BINAM_NATIVE__ = prev; window.ipc = ipc; }
}), "Recientes del escritorio se envían a la ventana nativa (el archivo recent.json se prueba en binam-desktop)");
check(await p.evaluate(async () => {
  let closed = 0;
  const close = () => closed++;
  const save = ACT.save;
  try {
    GDX.dirty.on = true;
    requestNativeClose(close);
    document.querySelector("#close-cancel").click();
    if (closed) return false;
    ACT.save = async () => false;
    requestNativeClose(close);
    document.querySelector("#close-save").click();
    await Promise.resolve();
    if (closed || !GDX.dirty.on) return false;
    document.querySelector("#close-discard").click();
    ACT.save = async () => true;
    requestNativeClose(close);
    document.querySelector("#close-save").click();
    await Promise.resolve();
    return closed === 2;
  } finally { ACT.save = save; }
}), "Cerrar respeta Cancelar, guardar cancelado, No guardar y guardado correcto");
await p.evaluate(async () => {
  // solo se simula el cuadro nativo: el guardado es el real (Guardar como y Guardar, que escribe en el archivo activo, R89)
  const prev = window.__BINAM_NATIVE__, ipc = window.ipc;
  window.ipc = { postMessage() {} };
  try {
    for (const [save, path] of [[() => PBFILE.saveAsNative(), "D:/datos/otro.binam"], [() => ACT.save(), "D:/datos/otro.binam"]]) {
      window.__guardado = null;
      window.__BINAM_NATIVE__ = { recent: [], call: async (op, a) => { window.__guardado = JSON.parse(a.text); return { path, written: true }; } };
      GDX.dirty.on = true;
      await save();
      (window.__pasos ||= []).push([Object.keys(window.__guardado.tables).length === S.model.tables.length, document.querySelector("#projname").value, GDX.dirty.on]);
      const rec = window.__BINAM_NATIVE__.recent;
      window.__BINAM_NATIVE__ = prev; START.clear(); rec.reverse().forEach((r) => START.remember(r));
    }
  } finally { window.__BINAM_NATIVE__ = prev; window.ipc = ipc; }
});
check(await p.evaluate(() => JSON.stringify(window.__pasos)) === '[[true,"otro",false],[true,"otro",false]]', "Guardar como y Guardar escriben todas las tablas, ponen el título y limpian los cambios");
check(await p.evaluate(() => !START.visible() && START.recent()[0].name === "otro.binam" && document.querySelector("#projname").value === "otro" && document.querySelector("#savedat").textContent.includes("Hoy")), "Guardar actualiza título, hora y recientes");
await p.evaluate(async () => {
  START.show();
  await HOME.commit([{ name: "DesdeInicio", m: 'let Source = #table({"Id"}, {{1}}) in Source', detect: false }], true);
});
check(!(await vis("#startscreen")) && await p.evaluate(() => S.view === "pq" && PQ.list.some(q => q.name === "DesdeInicio")), "Transformar desde Inicio deja visible Binam Queries");
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} pasadas, ${fail} falladas`);
await b.close();
process.exit(fail ? 1 : 0);
