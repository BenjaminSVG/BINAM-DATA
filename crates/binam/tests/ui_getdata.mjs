// Obtener datos medido en Desktop 2.159 (notes/27): menú ▾, ventana, fichas por origen (soportados y no soportados), vista previa de CSV, Elegir datos de Excel,
// Orígenes recientes, Catálogo de OneLake, Compartir, Publicar, Preparación de datos para IA y AI Chat, y (notes/27 §7-§11) listas completas por chip, Tabla en blanco,
// Consulta en blanco, barra de cambios pendientes, Combinar archivos de carpeta, Agregar tabla mediante ejemplos, Opciones de presentación y Examinar nativo.  node ui_getdata.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const work = path.resolve(out, "getdata_work"); fs.mkdirSync(work, { recursive: true });
fs.writeFileSync(path.join(work, "ventas.csv"), "Producto,Cantidad,Fecha\nA,1,2026-01-01\nB,2,2026-01-02\nC,3,2026-01-03\n");
fs.writeFileSync(path.join(work, "ej.csv"), "id,nombre\n1,Ana\n2,Luis\n");
fs.writeFileSync(path.join(work, "datos.json"), Buffer.from('[{"a":1,"b":"niño"},{"a":2,"b":"y"}]', "latin1"));
const fold = path.join(work, "carpeta"); fs.mkdirSync(fold, { recursive: true });
fs.writeFileSync(path.join(fold, "f1.csv"), "k,v\n1,a\n"); fs.writeFileSync(path.join(fold, "f2.csv"), "k,v\n2,b\n");
const xlsx = path.join(work, "libro.xlsx");
let haveXlsx = false;
try { execFileSync("python", ["-c", `import openpyxl;from datetime import date;wb=openpyxl.Workbook();ws=wb.active;ws.title='Hoja1';ws.append(['Producto','Cantidad','Fecha']);ws.append(['A',1,date(2026,7,21)]);ws.append(['B',2,date(2026,7,22)]);ws['C2'].number_format=ws['C3'].number_format='dd/mm/yyyy';w2=wb.create_sheet('Ventas');w2.append(['x','y']);w2.append([1,2]);wb.save(r'${xlsx}')`], { stdio: "ignore" }); haveXlsx = fs.existsSync(xlsx); } catch (e) { /* sin python/openpyxl */ }
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 300) => p.waitForTimeout(ms);
// iconos 65: las insignias de tipo de la vista previa son «ABC»/«123»/svg (antes «1²₃»/«▦») y el check del menú es un svg (antes «✓»)
const menuTexts = () => p.locator(".mdl-menu > *").allInnerTexts();
const menuClick = async (t) => { await p.locator(".mdl-menu button", { hasText: new RegExp("^" + t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$") }).click(); await settle(); };
const openMenu = async () => { await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector('.mdl-menu[data-menu="getdata"]'); };
const menuHas = async (t) => { await p.locator(".mdl-menu button", { hasText: t }).first().click(); await settle(); };
const modalGone = () => p.locator(".mdl-modal").count().then((n) => n === 0);
const h2 = () => p.locator(".gdf-h, .gd-main h2").first().innerText();

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Inicio"]');

/* ---- menú Obtener datos ▾: entradas y orden medidos ---- */
await openMenu();
const mt = (await menuTexts()).map((x) => x.trim());
// Texto visible actualizado por el cambio de marca.
check(mt.join("|") === "Obtener datos (versión preliminar)|✓ Nueva experiencia de Binam Queries|Orígenes de datos comunes|Libro de Excel|Modelos semánticos|Flujos de datos|Dataverse|SQL Server|Analysis Services|Texto o CSV|Web|Fuente OData|Consulta en blanco||Aplicaciones de plantilla de informe ↗||Más…", "menú Obtener datos: cabeceras, ✓, 10 orígenes comunes, aplicaciones de plantilla y Más… (" + mt.join("|") + ")");
await menuClick("Libro de Excel");
check((await h2()) === "Conectarse a un origen de datos" && (await p.locator(".gdf-sn").innerText()) === "Libro de Excel" && (await p.locator(".gdf-sc").innerText()) === "Archivo", "Libro de Excel abre la ficha «Conectarse a un origen de datos»");
check((await p.locator(".gdf-h2").innerText()) === "Configuración de origen de datos" && (await p.locator('label[for="gdf-path"]').innerText()).startsWith("Ruta de acceso al archivo") && (await p.locator("#gdf-browse").innerText()).includes("Examinar…"), "ficha de archivo: Ruta de acceso al archivo * + Examinar…");
check((await p.locator("#gdf-path").getAttribute("placeholder")).startsWith("Ejemplo: https://contoso-my.sharepoint.com/personal/ana_contoso_com/") && await p.locator("#gdf-next").isDisabled(), "ejemplo de ruta y Siguiente desactivado hasta escribir");
check(await p.locator("#gdf-cred").isVisible() && (await p.locator("#gdf-cred h3").innerText()) === "Credenciales de origen de datos" && (await p.locator("#gdf-auth").inputValue()) === "Anónima" && (await p.locator("#gdf-priv").inputValue()) === "Ninguno", "credenciales: Tipo Anónima y Nivel de privacidad Ninguno");
await p.fill("#gdf-path", "C:\\datos\\x.xlsx");
check(!(await p.locator("#gdf-cred").isVisible()) && await p.locator("#gdf-next").isEnabled(), "con una ruta local las credenciales se ocultan y Siguiente se activa");
await p.click("#gdf-back");
check((await h2()) === "Elegir origen de datos", "Atrás vuelve a Inicio");
await p.click("#gd-cancel"); check(await modalGone(), "Cancelar cierra la ventana");

/* ---- Texto o CSV: ficha -> vista previa -> Cargar ---- */
await openMenu(); await menuClick("Texto o CSV");
check((await p.locator(".gdf-sn").innerText()) === "Texto o CSV", "Texto o CSV: ficha de archivo");
await p.fill("#gdf-path", path.join(work, "ventas.csv")); await p.click("#gdf-next");
await p.waitForSelector(".gdf-grid th");
check((await p.locator(".gdf-h").innerText()) === "Vista previa de los datos del archivo", "vista previa de los datos del archivo");
check((await p.locator(".gdf-opts .gdf-l").allInnerTexts()).join("|") === "Origen de archivo|Delimitador|Detección del tipo de datos", "selectores Origen de archivo / Delimitador / Detección del tipo de datos");
check((await p.locator("#gdf-enc").inputValue()) === "65001" && (await p.locator("#gdf-del").inputValue()) === "," && (await p.locator("#gdf-det option:checked").innerText()) === "Basado en las primeras 200 filas", "valores por defecto: 65001 UTF-8, Coma, primeras 200 filas");
check((await p.locator(".gdf-grid th").allInnerTexts()).map((x) => x.replace(/^(ABC|1²₃|123|▦)/, "")).join("|") === "Producto|Cantidad|Fecha" && (await p.locator(".gdf-grid tbody tr").count()) === 3, "la tabla muestra encabezados promovidos y 3 filas");
check(await p.locator("#gdf-ex").isEnabled() && (await p.locator("#gdf-ex").innerText()) === "Agregar tabla mediante ejemplos", "«Agregar tabla mediante ejemplos» presente y activo");
await p.selectOption("#gdf-del", ";"); await settle(600);
check((await p.locator(".gdf-grid th").count()) === 1, "cambiar el delimitador recalcula la vista previa");
await p.selectOption("#gdf-del", ","); await settle(600);
await p.click("#gdf-car");
check((await menuTexts()).map((x) => x.trim()).join("|") === "Cargar|Transformar datos", "Cargar ▾: Cargar / Transformar datos");
await p.keyboard.press("Escape");
check(await p.locator("#gdf-car").isVisible() && !await p.locator('[data-menu="load"]').count(), "Escape solo cierra las opciones de carga");
await p.click("#gdf-car");
await menuClick("Cargar");
// el ejemplo ya tiene «Ventas»: la importada toma otro nombre y la del ejemplo se conserva
await p.waitForFunction(() => S.model.tables.some((t) => t.name === "ventas1"), null, { timeout: 15000 });
check(await modalGone() && await p.evaluate(() => S.model.tables.find((t) => t.name === "ventas1").columns.length === 3 && S.model.tables.find((t) => t.name === "Ventas").columns.length > 3), "Cargar crea «ventas1» con 3 columnas, conserva «Ventas» y cierra la ventana");

/* ---- Agregar tabla mediante ejemplos (notes/27 §8) ---- */
await openMenu(); await menuClick("Texto o CSV"); await p.fill("#gdf-path", path.join(work, "ej.csv")); await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th");
await p.click("#gdf-ex"); await p.waitForSelector("#gdx-grid");
check((await p.locator(".gdf-h").innerText()).startsWith("Agregar tabla mediante ejemplos") && (await p.locator(".gdx-sub").innerText()).startsWith("Extraer tabla mediante ejemplos: ") && (await p.locator("#gdf-xsize option").allInnerTexts()).join("|") === "Primeras 200 filas|Primeras 1 000 filas|Todas las filas", "Agregar tabla mediante ejemplos: título, «Extraer tabla mediante ejemplos: ruta» y tamaño de muestra (medido)");
await settle(500);
check((await p.inputValue("#gdx-text")) === "id,nombre\n1,Ana\n2,Luis" && (await p.locator("#gdx-grid th input").first().inputValue()) === "Columna 1" && (await p.locator("#gdx-grid tbody tr").count()) === 1 && await p.locator("#gdf-load").isDisabled(), "contenido del archivo, rejilla «Columna 1» con 1 fila y Cargar desactivado hasta dar un ejemplo");
await p.locator('#gdx-grid input[data-r="0"]').fill("Ana"); await p.locator('#gdx-grid input[data-r="0"]').blur(); await settle(300);
check((await p.locator("#gdx-grid tbody tr").count()) === 2 && (await p.locator('#gdx-grid input[data-r="1"]').inputValue()) === "Luis" && (await p.locator("#gdx-grid td.ex-s").count()) === 1 && (await p.locator("#gdx-grid td.ex-u").count()) === 1 && await p.locator("#gdf-load").isEnabled(), "escribir «Ana» infiere la columna y propone «Luis» (💡) como en Desktop");
await p.locator("#gdx-grid th input").first().fill("Persona"); await p.locator("#gdx-grid th input").first().blur(); await settle(200);
await p.click("#gdf-load");
await p.waitForFunction(() => S.model.tables.some((t) => t.name === "ej"), null, { timeout: 15000 }).catch(() => {});
check(await p.evaluate(() => { const t = S.model.tables.find((x) => x.name === "ej"); return !!t && t.columns.length === 1 && (t.columns[0].name || t.columns[0]) === "Persona"; }), "Agregar tabla mediante ejemplos: Cargar crea la tabla «ej» con la columna «Persona» inferida");

await p.click('.rbtn[data-act="na:Orígenes recientes"]');
await p.waitForSelector('.mdl-menu[data-menu="recent"]');
const rt = (await menuTexts()).map((x) => x.trim());
check(rt.length === 3 && /Texto o CSV: ej/.test(rt[0]) && /Texto o CSV: ventas/.test(rt[1]) && rt[2] === "Más…", "Orígenes recientes: lista de la sesión y Más… (" + rt.join("|") + ")");
await menuClick("Más…");
check((await p.locator(".mdl-modal .md-h b").innerText()) === "Orígenes recientes" && (await p.locator(".gdr-it").count()) === 2 && await p.locator("#gdr-go").isDisabled() && (await p.locator("#gdr-close").innerText()) === "Cerrar", "diálogo Orígenes recientes: lista, Conectar desactivado y Cerrar");
await p.click("#gdr-close");

/* ---- JSON y Carpeta ---- */
await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector(".mdl-menu"); await menuClick("Más…");
check((await p.locator(".gd-main h2").first().innerText()) === "Elegir origen de datos", "Más… abre la ventana en Inicio");
await p.fill("#gd-q", "json"); await settle(200); await p.locator('.gd-it[data-n="JSON"]').click();
await p.fill("#gdf-path", path.join(work, "datos.json"));
await p.selectOption("#gdf-json-enc", "1252");
await p.click("#gdf-next");
await p.waitForFunction(() => S.view === "pq", null, { timeout: 15000 });
check(await p.evaluate(() => PQ.list.some((q) => /Json\.Document/.test(q.m))) && await p.locator(".mdl-modal").count() === 0, "JSON: Siguiente abre directamente el editor de Binam Queries con la consulta (medido)");
check(await p.evaluate(() => /, 1252\)/.test(curQ().m) && PQ.run.rows[0][1] === "niño"), "JSON: usa la codificación seleccionada y conserva las tildes");
/* barra «Tiene cambios pendientes en sus consultas» (medido, notes/27 §9): cerrar el editor con «Ahora no» deja la barra */
await p.evaluate(() => { closeEditor(); }); await p.waitForSelector("#pq-later");
check((await p.locator(".pq-dh span").first().innerText()) === "Cerrar el Editor de Binam Queries" && (await p.locator(".pq-df button").allInnerTexts()).filter((x) => x.trim()).join("|") === "Descartar|Ahora no|Aplicar|Cancelar", "cerrar el editor con cambios: Descartar | Ahora no | Aplicar | Cancelar");
await p.click("#pq-later"); await settle(300);
check((await p.evaluate(() => S.view)) === "report" && await p.locator("#pq-pend").isVisible() && (await p.locator("#pq-pend .pend-t").innerText()) === "Tiene cambios pendientes en sus consultas que no se han aplicado." && (await p.locator("#pq-pend button").allInnerTexts()).slice(0, 2).join("|") === "Aplicar cambios|Descartar cambios", "«Ahora no» cierra el editor y muestra la barra con «Aplicar cambios» / «Descartar cambios»");
await p.click("#pend-discard");
check((await p.locator(".mdl-modal .md-h b").innerText()) === "¿Quiere descartar los cambios?" && (await p.locator(".mdl-modal .md-b p").first().innerText()) === "Ha cambiado:" && (await p.locator("#pend-list li").allInnerTexts()).join("|") === "datos" && (await p.locator(".mdl-modal .md-f button").allInnerTexts()).join("|") === "Descartar|Cancelar", "Descartar cambios: «¿Quiere descartar los cambios? Ha cambiado: • datos» con Descartar/Cancelar");
await p.click("#pend-discard-no");
check(await modalGone() && await p.locator("#pq-pend").isVisible() && await p.evaluate(() => PQ.list.some((q) => q.name === "datos")), "Cancelar deja la barra y las consultas como estaban");
await p.click("#pend-discard"); await p.click("#pend-discard-ok"); await settle(400);
check(await modalGone() && !(await p.locator("#pq-pend").isVisible()) && await p.evaluate(() => !PQ.list.some((q) => q.name === "datos") && !PQ.dirty), "Descartar quita la barra y la consulta nueva; el informe no cambia");
await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector(".mdl-menu"); await menuClick("Más…");
await p.locator('.gd-sb[data-p="Nuevo"]').click(); await p.fill("#gd-q", "carpeta"); await settle(200); await p.locator('.gd-it[data-n="Carpeta"]').click();
check((await p.locator('label[for="gdf-path"]').innerText()).startsWith("Ruta de acceso de la carpeta") && (await p.locator("#gdf-path").getAttribute("placeholder")) === "D:\\Binam Data\\Documents\\Customers", "Carpeta: «Ruta de acceso de la carpeta *» y ejemplo");
await p.fill("#gdf-path", fold); await p.click("#gdf-next");
await p.waitForSelector(".gdf-grid th");
check((await p.locator(".gdf-h").innerText()) === "Vista previa de los datos de la carpeta" && (await p.locator(".gdf-grid th").allInnerTexts()).map((x) => x.replace(/^(ABC|1²₃|123|▦)/, "")).join("|").startsWith("Content|Name|Extension|Date accessed") && (await p.locator(".gdf-grid tbody tr").count()) === 2, "Carpeta: vista previa de los archivos (medido: Content, Name, Extension, fechas…)");
check((await p.locator(".md-f button:not(.gdf-car):not(.gdf-load)").allInnerTexts()).join("|") === "Atrás|Cancelar|Combinar", "Carpeta: Atrás | Cancelar | Combinar | Cargar ▾");
await p.click("#gdf-comb"); await p.waitForSelector(".gdf-grid th");
check((await p.locator(".gdf-h").innerText()).startsWith("Combinar archivos") && (await p.locator(".gdf-path").innerText()) === "Seleccione el objeto que quiera extraer de cada archivo." && (await p.locator('#gdf-sample').evaluate((e) => e.parentElement.innerText)).startsWith("Archivo de ejemplo:"), "Combinar: página «Combinar archivos» (medido) con «Seleccione el objeto que quiera extraer de cada archivo.»");
check((await p.locator("#gdf-sample option").allInnerTexts()).join("|") === "Primer archivo|f1.csv|f2.csv" && (await p.locator(".gdf-opts .gdf-l").allInnerTexts()).join("|") === "Origen de archivo|Delimitador|Detección del tipo de datos" && (await p.locator("label.gdf-skipl").innerText()) === "Omitir archivos con errores" && !(await p.locator("#gdf-skip").isChecked()), "Combinar: Archivo de ejemplo (Primer archivo + archivos), opciones de CSV y «Omitir archivos con errores»");
check((await p.locator(".gdf-grid th").allInnerTexts()).map((x) => x.replace(/^(ABC|1²₃|123|▦)/, "")).join("|") === "k|v" && (await p.locator(".gdf-grid tbody tr").count()) === 1 && (await p.locator(".md-f button:not(.gdf-car):not(.gdf-load)").allInnerTexts()).join("|") === "Atrás|Cancelar", "Combinar: vista previa del archivo de ejemplo y pie Atrás | Cancelar | Cargar ▾ (sin Combinar)");
await p.click("#gdf-back"); await p.waitForSelector("#gdf-comb"); await p.click("#gdf-comb"); await p.waitForSelector(".gdf-grid th");
await p.evaluate(async () => {
  for (const name of ["Transformar archivo", "Archivo de ejemplo", "Parámetro"]) {
    S.model = await api("POST", "/api/import/csv?name=" + encodeURIComponent(name), "Original\n42");
  }
});
await p.click("#gdf-load");
await p.waitForFunction(() => S.model.tables.some((t) => t.name === "carpeta"), null, { timeout: 20000 }).catch(() => {});
const comb = await p.evaluate(() => ({ cols: (S.model.tables.find((t) => t.name === "carpeta") || { columns: [] }).columns.map((c) => c.name || c), aux: (S.model.queries || []).filter((q) => q.group === "Transformar archivo de carpeta").map((q) => q.name + (q.noload ? "(no carga)" : "")).sort(), tbls: S.model.tables.map((t) => t.name) }));
check(comb.cols.join("|") === "Source.Name|k|v", "Combinar: Cargar crea la tabla «carpeta» con Source.Name + columnas del archivo de ejemplo (" + comb.cols.join("|") + ")");
check(comb.aux.join("|") === "Archivo de ejemplo1(no carga)|Parámetro1(no carga)|Transformar Archivo de ejemplo(no carga)|Transformar archivo1(no carga)" && ["Transformar archivo", "Archivo de ejemplo", "Parámetro"].every(n => comb.tbls.includes(n)), "Combinar: renombra las consultas auxiliares que chocan con tablas existentes (" + comb.aux.join("|") + ")");
check(await p.evaluate(() => ["Transformar archivo", "Archivo de ejemplo", "Parámetro"].every(n => tableOf(n)?.columns[0]?.name === "Original")), "Combinar: conserva las tablas existentes");
check(await p.evaluate(async () => { const r = await api("POST", "/api/m/run", { m: "carpeta", limit: 10, queries: PQ.list.map((q) => ({ name: q.name, m: q.m })) }).catch((e) => ({ err: e.message })); return !r.err && r.rows.length === 2 && r.rows.map((x) => x[0]).sort().join("|") === "f1.csv|f2.csv"; }), "Combinar: la consulta combina las 2 filas con Source.Name = nombre del archivo");

/* ---- Excel: Elegir datos ---- */
if (haveXlsx) {
  await openMenu(); await menuClick("Libro de Excel");
  await p.fill("#gdf-path", xlsx); await p.click("#gdf-next");
  await p.waitForSelector(".gdf-leaf");
  check((await h2()) === "Elegir datos" && (await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "Hoja1|Ventas" && (await p.locator(".gdf-tc").innerText()) === "[2]", "Excel: Elegir datos lista Hoja1 y Ventas [2]");
  check(await p.locator("#gdf-load").isDisabled() && (await p.locator(".gdf-empty").innerText()).startsWith("Seleccionar elementos del panel lateral"), "Cargar desactivado y texto de estado vacío");
  await p.locator('.gdf-leaf[data-item="Hoja1"] input').check(); await settle(800);
  check((await p.locator(".gdf-ph").innerText()) === "Hoja1" && (await p.locator(".gdf-grid tbody tr").count()) === 2 && await p.locator("#gdf-load").isEnabled(), "marcar Hoja1 muestra su vista previa y activa Cargar");
  await p.click("#gdf-disp");
  check((await menuTexts()).map((x) => x.trim()).join("|") === "Seleccionar varios elementos|Solo elementos seleccionados|Habilitar vistas previas de datos" || (await menuTexts()).map((x) => x.replace(/\s+/g, "")).join("|") === "Seleccionarvarioselementos|Soloelementosseleccionados|Habilitarvistaspreviasdedatos", "Opciones de presentación: ✓ Seleccionar varios elementos / Solo elementos seleccionados / ✓ Habilitar vistas previas de datos (medido)");
  await menuHas("Solo elementos seleccionados");
  check((await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "Hoja1" && (await p.locator(".gdf-tc").innerText()) === "[1]", "Solo elementos seleccionados filtra el árbol a Hoja1");
  await p.click("#gdf-disp"); await menuHas("Solo elementos seleccionados");
  await p.click("#gdf-disp"); await menuHas("Habilitar vistas previas de datos");
  check((await p.locator(".gdf-empty").count()) === 1 && (await p.locator(".gdf-grid").count()) === 0, "Habilitar vistas previas de datos desactivado: no hay vista previa");
  await p.click("#gdf-disp"); await menuHas("Habilitar vistas previas de datos");
  await p.click("#gdf-disp"); await menuHas("Seleccionar varios elementos");
  check((await p.locator(".gdf-leaf input").count()) === 0 && await p.locator("#gdf-load").isEnabled(), "Seleccionar varios elementos desactivado: sin casillas y se selecciona un solo elemento");
  await p.click("#gdf-disp");
  check((await menuTexts()).map((x) => x.replace(/\s+/g, "")).join("|") === "Seleccionarvarioselementos|Habilitarvistaspreviasdedatos", "en selección única el menú pierde «Solo elementos seleccionados» (medido)");
  await menuHas("Seleccionar varios elementos");
  await p.click("#gdf-load");
  await p.waitForFunction(() => S.model.tables.some((t) => t.name === "Hoja1"), null, { timeout: 15000 });
  check(true, "Excel: Cargar crea la tabla Hoja1");
  check(await p.evaluate(async () => {
    const table = S.model.tables.find(t => t.name === "Hoja1");
    const data = await api("GET", "/api/table?name=Hoja1&limit=2");
    return table.columns.find(c => c.name === "Fecha")?.type === "date" &&
      data.rows.map(row => row[2]).join("|") === "2026-07-21|2026-07-22";
  }), "Excel: dd/mm/yyyy se importa como fecha con los días correctos");
} else console.log("SKIP Excel: python/openpyxl no disponible para generar el .xlsx de prueba");

/* ---- Examinar… de Carpeta/SQLite: nativo en la app de escritorio, desactivado en el navegador ---- */
await openMenu(); await menuClick("Más…"); await p.locator('.gd-sb[data-p="Nuevo"]').click(); await p.fill("#gd-q", "carpeta"); await settle(200); await p.locator('.gd-it[data-n="Carpeta"]').click();
check(await p.locator("#gdf-browse").isDisabled() && /Buscar carpeta/.test(await p.locator("#gdf-browse").getAttribute("title")), "Carpeta > Examinar…: en el navegador está desactivado y apunta a la app de escritorio («Buscar carpeta»)");
await p.click("#gdf-cancel");
await p.evaluate(() => { window.__calls = []; window.__BINAM_NATIVE__ = { call: async (op, a) => { window.__calls.push([op, a && a.kind]); return op === "pickfolder" ? { path: "C:\\datos\\carpeta" } : { path: "C:\\datos\\b.db" }; } }; });
await openMenu(); await menuClick("Más…"); await p.locator('.gd-sb[data-p="Nuevo"]').click(); await p.fill("#gd-q", "carpeta"); await settle(200); await p.locator('.gd-it[data-n="Carpeta"]').click();
await p.click("#gdf-browse");
check((await p.inputValue("#gdf-path")) === "C:\\datos\\carpeta" && await p.locator("#gdf-next").isEnabled() && JSON.stringify(await p.evaluate(() => window.__calls)) === '[["pickfolder",null]]', "app de escritorio: Examinar… de Carpeta llama al cuadro nativo «Buscar carpeta» (pickfolder) y rellena la ruta");
await p.click("#gdf-cancel");
await p.locator(".mdl-modal").evaluateAll((e) => e.forEach((x) => x.remove())).catch(() => {});
await openMenu(); await menuClick("Más…"); await p.locator('.gd-sb[data-p="Nuevo"]').click(); await p.fill("#gd-q", "sqlite"); await settle(200); await p.locator('.gd-it[data-n="SQLite"]').click();
await p.click("#gdf-browse");
check((await p.inputValue("#gdf-path")) === "C:\\datos\\b.db" && JSON.stringify(await p.evaluate(() => window.__calls.slice(1))) === '[["open","sqlite"]]', "app de escritorio: Examinar… de SQLite abre el selector de archivos (open/sqlite) y rellena la ruta");
await p.click("#gdf-cancel");
await p.evaluate(() => { delete window.__BINAM_NATIVE__; });
/* ---- Web y orígenes no soportados: ficha medida con aviso ---- */
await openMenu(); await menuClick("Web");
check((await p.locator(".gdf-sn").innerText()) === "Página web" && (await p.locator(".gdf-sc").innerText()) === "Otro" && (await p.locator('label[for="gdf-path"]').innerText()).startsWith("Dirección URL") && (await p.locator("#gdf-path").getAttribute("placeholder")).startsWith("Ejemplo: https://powerquery.microsoft.com/en-us/connector"), "Web: Página web / Otro / Dirección URL * con ejemplo");
await p.click("#gdf-cancel");
const noAvail = async (menuName, title, fields, extra) => {
  await openMenu(); await menuClick(menuName);
  const note = await p.locator("#gd-note").innerText();
  check((await p.locator(".gdf-sn").innerText()).trim() === title && /^No disponible en Binam Data\./.test(note), menuName + ": ficha «" + title + "» con aviso «No disponible en Binam Data»");
  check(await p.locator("#gdf-next").isDisabled(), menuName + ": Siguiente desactivado (nunca simula una conexión)");
  for (const f of fields) check(await p.locator(f).isDisabled(), menuName + ": campo " + f + " desactivado");
  if (extra) await extra();
  await p.click("#gdf-cancel");
};
// SQL Server ya es un origen disponible (T6 DirectQuery, ver ui_dq.mjs): campos editables, radios Importar/DirectQuery y Siguiente desactivado hasta escribir el servidor
await openMenu(); await menuClick("SQL Server");
check((await p.locator(".gdf-sn").innerText()).trim() === "Base de datos de SQL Server" && (await p.locator("#gd-note.hid").count()) === 1 && !(await p.locator("#gdf-srv").isDisabled()) && !(await p.locator("#gdf-db").isDisabled()) && await p.locator("#gdf-next").isDisabled(), "SQL Server: ficha disponible (sin aviso), campos editables y Siguiente desactivado hasta escribir el servidor");
check((await p.locator(".gdf-l", { hasText: "Modo de conectividad" }).count()) === 1 && (await p.locator("#gdf-imp").isChecked()) && !(await p.locator("#gdf-dq").isChecked()) && (await p.locator("#gdf-auth").inputValue()) === "Windows" && (await p.locator("#gdf-srv").getAttribute("placeholder")) === "Ejemplo: test.corp.contoso.com", "SQL Server: Servidor/Base de datos/Modo de conectividad (Importar)/Windows");
await p.click("#gdf-cancel");
await noAvail("Dataverse", "Dataverse", ["#gdf-srv", "#gdf-signin"], async () => {
  check((await p.locator("#gdf-srv").getAttribute("placeholder")) === "orgname.crm.dynamics.com" && /No ha iniciado sesión/.test(await p.locator(".gdf-sess").innerText()), "Dataverse: Dominio del entorno e «Iniciar sesión» desactivado");
});
await p.evaluate(() => {
  PQ.list.push({ name: "URL de prueba", m: paramM("https://example.invalid", "Text") });
  PQ.dirty = true;
});
const mockSource = async (route) => {
  if (!/OData\.Feed|Sql\.Database/.test(route.request().postDataJSON()?.m || "")) return route.continue();
  const steps = route.request().postDataJSON().steps;
  return route.fulfill({ json: steps ? { steps: steps.map((name) => ({ name })) } : { kind: "table", columns: ["Id"], rows: [[1]], total: 1 } });
};
await p.route("**/api/m/{run,steps}", mockSource);
await openMenu(); await menuClick("Fuente OData");
check(await p.locator("#gdf-next").isDisabled() && await p.locator("#gdf-path").isEnabled(), "OData: ficha disponible sin dirección inicial");
await p.selectOption("#gdf-url-param", "URL de prueba");
await p.fill("#gdf-path", "/Ventas");
await p.click("#gdf-next");
await p.waitForFunction(() => S.view === "pq");
check(await p.evaluate(() => curQ().m.includes('OData.Feed(#"URL de prueba" & "/Ventas")')), "OData: mantiene la referencia al parámetro en M");
await p.evaluate(() => commit('let\n    Origen = OData.Feed(#"URL de prueba" & "/Ventas", null, [ODataVersion = 4]),\n    Filas = Table.FirstN(Origen, 1)\nin\n    Filas'));
await p.locator('#pq-steps [data-i="0"] .gear').click();
const sourceForm = p.getByRole("dialog", { name: "OData", exact: true });
const urlField = sourceForm.getByRole("textbox", { name: "Dirección URL (M)", exact: true });
check(await urlField.inputValue() === '#"URL de prueba" & "/Ventas"', "Engranaje de OData: recupera la expresión de URL");
await urlField.fill('#"URL de prueba" & "/Clientes"');
await sourceForm.getByRole("button", { name: "Aceptar" }).click();
await p.waitForFunction(() => curQ().m.includes('"/Clientes"'));
check(await p.evaluate(() => curQ().m.includes('"/Clientes", null, [ODataVersion = 4]') && curQ().m.includes("Filas = Table.FirstN(Origen, 1)") && parseLet(curQ().m).result === "Filas"), "Engranaje de OData: conserva las opciones, los pasos siguientes y el resultado");
await p.evaluate(() => newQuery("Ventas SQL", 'let\n    Origen = Sql.Database("Servidor A", "Ventas", [Query = "SELECT 1 AS Id"]),\n    Filas = Table.FirstN(Origen, 1)\nin\n    Filas'));
await p.locator('#pq-steps [data-i="0"] .gear').click();
const sqlForm = p.getByRole("dialog", { name: "Base de datos de SQL Server", exact: true });
const sqlServer = sqlForm.getByRole("textbox", { name: "Servidor (M)", exact: true });
const sqlDb = sqlForm.getByRole("textbox", { name: "Base de datos (M)", exact: true });
check(await sqlServer.inputValue() === '"Servidor A"' && await sqlDb.inputValue() === '"Ventas"', "Engranaje de SQL Server: recupera el servidor y la base de datos");
await sqlServer.fill('"Servidor B"');
await sqlForm.getByRole("button", { name: "Aceptar" }).click();
await p.waitForFunction(() => curQ().m.includes('"Servidor B"'));
check(await p.evaluate(() => curQ().m.includes('Sql.Database("Servidor B", "Ventas", [Query = "SELECT 1 AS Id"])') && parseLet(curQ().m).result === "Filas"), "Engranaje de SQL Server: conserva la instrucción SQL y el paso final");
await p.unroute("**/api/m/{run,steps}", mockSource);
await p.evaluate(() => { PQ.dirty = false; setView("report"); });
await noAvail("Flujos de datos", "Flujos de datos", ["#gdf-signin"], null);
// Texto visible actualizado por el cambio de marca.
await noAvail("Modelos semánticos", "Modelos semánticos de Fabric", [], null);
await openMenu(); await menuClick("Analysis Services");
check((await p.locator(".gdf-h2").innerText()) === "Base de datos SQL Server Analysis Services" && (await p.locator('input[name="gdf-mode"]').nth(1).isChecked()), "Analysis Services: ficha propia con DirectQuery marcado");
await p.click("#gdf-cancel");

/* ---- Consulta en blanco ---- */
await openMenu(); await menuClick("Consulta en blanco");
check((await p.locator(".gd-main h2").innerText()) === "Consulta en blanco" && (await p.locator(".gd-sb.on").innerText()) === "Consulta en blanco" && (await p.inputValue("#gdf-m")) === 'let\n    Origen = ""\nin\n    Origen' && await p.locator("#gdf-next").isEnabled() && (await p.locator(".md-f button").allInnerTexts()).join("|") === "Cancelar|Siguiente", "Consulta en blanco: página con la barra lateral, editor let/Origen/in y Siguiente activo (medido)");
await p.click("#gdf-next"); await settle(1200);
check(await modalGone() && (await p.evaluate(() => S.view)) === "pq" && (await p.evaluate(() => PQ.cur)) === "Consulta1", "Siguiente abre el editor de Binam Queries con la consulta «Consulta1» (medido)");
await p.evaluate(() => { closeEditor(); }); await p.waitForSelector("#pq-later"); await p.click("#pq-later"); await settle(300);
await p.click("#pend-apply");
await p.waitForFunction(() => !document.getElementById("pq-pend") || document.getElementById("pq-pend").hidden, null, { timeout: 15000 });
check(await modalGone() && await p.evaluate(() => (S.model.queries || []).some((q) => q.name === "Consulta1") && !PQ.dirty), "Aplicar cambios: diálogo «Cargar», quita la barra y aplica la consulta (diferencia: Binam Data carga un valor de texto como tabla de una columna; Desktop no crea tabla)");
await openMenu(); await menuClick("Más…"); await p.locator('.gd-sb[data-p="Tabla en blanco"]').click();
check((await p.locator(".gd-main h2").innerText()) === "Tabla en blanco" && (await p.locator(".gdb-intro").innerText()) === "Copie y pegue datos en la tabla o escríbalos manualmente." && (await p.locator("#gdb-hdr").innerText()).trim() === "Usar primera fila como encabezado" && (await p.inputValue("#gdb-name")) === "Tabla" && (await p.locator("#gdb-grid th input").first().inputValue()) === "Columna 1" && (await p.locator("#gdb-grid tbody tr").count()) === 2, "Tabla en blanco: texto, «Usar primera fila como encabezado», rejilla Columna 1 + «+» y Nombre «Tabla» (medido)");
await p.click("#gdb-hdr-car");
check((await menuTexts()).map((x) => x.trim()).join("|") === "Usar primera fila como encabezado|Usar encabezados como primera fila", "Operaciones de encabezado: 2 entradas medidas");
await p.locator(".mdl-menu").evaluateAll((e) => e.forEach((x) => x.remove()));
await p.click("#gdf-next");
check((await p.locator(".mdl-modal .md-h b").last().innerText()) === "Introducir datos" && (await p.locator(".mdl-modal .md-b").last().innerText()) === "Todas las celdas de esta tabla están vacías. ¿Está seguro de que quiere crear esta tabla?" && (await p.locator("#gdb-crear, #gdb-nocrear").allInnerTexts()).join("|") === "Crear|Cancelar", "Siguiente con la tabla vacía: «Introducir datos – Todas las celdas de esta tabla están vacías…» Crear/Cancelar (medido)");
await p.click("#gdb-nocrear");
await p.click("#gdb-addc"); await p.click("#gdb-addr");
check((await p.locator("#gdb-grid thead input").count()) === 2 && (await p.locator("#gdb-grid tbody tr").count()) === 3, "«+» agrega columna y fila");
await p.locator("#gdb-grid tbody tr").first().locator("input").first().fill("uno"); await p.locator("#gdb-name").fill("Mi tabla");
await p.click("#gdf-next"); await p.waitForFunction(() => S.view === "pq", null, { timeout: 15000 });
const bt = await p.evaluate(() => { const q = PQ.list.find((x) => x.name === "Mi tabla"); return { m: q && q.m, run: PQ.run && { c: PQ.run.columns, r: PQ.run.rows } }; });
check(bt.m && /Table\.FromRows\(Json\.Document\(Binary\.Decompress\(Binary\.FromText\("/.test(bt.m) && /Serialized\.Text = true/.test(bt.m) && bt.run && bt.run.c.join("|") === "Columna 1|Columna 2" && bt.run.r[0][0] === "uno", "Tabla en blanco: Siguiente abre el editor con la consulta «Mi tabla» (Table.FromRows(Json.Document(Binary.Decompress…)), como Desktop)");
await p.evaluate(() => { PQ.dirty = false; setView("report"); }); await settle(300);

/* ---- ventana: categorías, etiqueta «Vista previa», orígenes por chip ---- */
await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector(".mdl-menu"); await menuClick("Más…");
await p.locator('.gd-sb[data-p="Nuevo"]').click();
const chip = async (c) => { await p.locator(`.gd-cat[data-cat="${c}"]`).click(); await settle(100); return p.locator(".gd-it").evaluateAll((e) => e.map((x) => x.dataset.n)); };
check((await chip("Archivo")).join("|") === "Libro de Excel|Texto o CSV|XML|JSON|Carpeta|PDF|Parquet|Carpeta de SharePoint", "chip Archivo: 8 orígenes en el orden medido");
// Texto visible actualizado por el cambio de marca.
check((await chip("Microsoft Fabric")).join("|") === "Datamarts|Warehouse|Lakehouse|Base de datos SQL en Fabric|Bases de datos KQL|Modelos semánticos de Fabric|OneLake Files", "chip Microsoft Fabric: 7 orígenes medidos");
// Texto visible actualizado por el cambio de marca.
check((await chip("Power Platform")).join("|") === "Flujos de datos (heredado)|Common Data Service (heredado)|Dataverse|Flujos de datos", "chip Power Platform: 4 orígenes medidos");
const az = await chip("Azure");
check(az.length === 18 && az.slice(0, 4).join("|") === "Base de datos de Azure SQL|Azure Synapse Analytics (SQL DW)|Azure Analysis Services|Blobs de Azure" && az.slice(-3).join("|") === "Microsoft Azure Data Manager para Energía|Registro de dispositivos de Azure (ADR)|Área de trabajo de Azure Synapse Analytics", "chip Azure: 18 orígenes con los 3 nombres largos completos (medido con UI Automation)");
const so = await chip("Servicios en línea");
check(so.length === 58 && so[7] === "15Five" && so.includes("Data.World - Obtener un conjunto de datos") && so.includes("Navegador de ventas de LinkedIn") && so.includes("Dynamics 365 Business Central (local)") && so[so.length - 1] === "eWay-CRM", "chip Servicios en línea: 58 orígenes con nombres completos");
const ot = await chip("Otro");
check(ot.length === 68 && ot.slice(0, 4).join("|") === "API web|Página web|Lista de SharePoint|OData" && ot.includes("Shortcuts Business Insights") && ot.includes("SingleStore Direct Query Connector") && ot.slice(-2).join("|") === "Tabla en blanco|Consulta en blanco", "chip Otro: API web, Página web, Lista de SharePoint, OData… 65 de Desktop + Datos de ejemplo + Tabla en blanco y Consulta en blanco al final (medido)");
const bdl = await chip("Base de datos");
check(bdl.length === 50 && bdl[16] === "Vertica" && bdl[17] === "Actian" && bdl.includes("Servidor de aplicaciones de SAP BW") && bdl.includes("Bases de datos PICK / MultiValue con Linkar"), "chip Base de datos: 49 de Desktop (17 destacados + 32) + SQLite");
const todo = await chip("Todo");
check(todo.slice(0, 9).join("|") === "Libro de Excel|Texto o CSV|XML|JSON|Carpeta|PDF|Parquet|Carpeta de SharePoint|Base de datos de SQL Server" && todo[25] === "Datamarts" && todo.slice(-2).join("|") === "Tabla en blanco|Consulta en blanco" && todo.indexOf("Actian") > todo.indexOf("API web") && todo.length === 213, "Todo: primero los destacados de cada categoría y después el resto, con Tabla en blanco y Consulta en blanco al final (" + todo.length + ")");
await chip("Microsoft Fabric");
check((await p.locator('.gd-it[data-n="Datamarts"] .gd-pv').innerText()) === "Vista previa" && (await p.locator('.gd-it[data-n="Warehouse"] .gd-pv').count()) === 0, "etiqueta «Vista previa» solo en los orígenes en vista previa");
check((await p.locator("#gd-go").count()) === 0 && (await p.locator(".md-f button:visible").allInnerTexts()).join("|") === "Cancelar", "la ventana solo tiene el botón Cancelar (no hay Conectar)");
await p.locator('.gd-cat[data-cat="Todo"]').click();
await p.locator('.gd-it[data-n="Base de datos DB2 de IBM"]').click();
check((await h2()) === "Conectarse a un origen de datos" && /^No disponible en Binam Data\./.test(await p.locator("#gd-note").innerText()) && (await p.locator(".gdf-sc").innerText()) === "Base de datos", "origen sin ficha medida: cabecera, categoría y aviso");
await p.click("#gdf-cancel");

// fichas guiadas por ODBC: dicen qué falta o el controlador hallado, y nunca incluyen secretos
await openMenu(); await menuClick("Más…");
if (!(await p.locator(".gd-cat").count())) await p.locator('.gd-sb[data-p="Nuevo"]').click();
await p.locator('.gd-cat[data-cat="Todo"]').click();
await p.locator('.gd-it[data-n="Base de datos PostgreSQL"]').click();
await p.waitForFunction(() => document.querySelector("#gdf-drvhelp")?.textContent);
const ayuda = await p.locator("#gdf-drvhelp").innerText();
check(/Falta el controlador: instala psqlODBC.*64 bits|Sin probar contra un servidor real/.test(ayuda) && (await p.locator("#gdf-f-server").count()) === 1 && (await p.locator("#gdf-pwd").getAttribute("type")) === "password", "PostgreSQL: ficha ODBC con servidor, puerto, base y qué controlador falta");
check(await p.locator("#gdf-next").isDisabled(), "PostgreSQL: Siguiente desactivado sin datos");
await p.click("#gdf-cancel");

/* ---- Catálogo de OneLake ---- */
await p.locator('.rbtn[data-act="onelake"] .lb > .ico-s').click();
await p.waitForSelector('.mdl-menu[data-menu="onelake"]');
// Texto visible actualizado por el cambio de marca.
check((await menuTexts()).map((x) => x.trim()).join("|") === "Catálogo de OneLake|Modelos semánticos de Fabric|Datamarts (versión preliminar)|Lakehouses|Almacenes|Bases de datos KQL|SQL databases|Instantáneas de almacenamiento", "menú Catálogo de OneLake: 7 entradas medidas");
await menuClick("Lakehouses");
check((await p.locator(".gd-main h2").innerText()) === "Catálogo de OneLake" && /no incluye/.test(await p.locator(".gd-main").innerText()), "Catálogo de OneLake: página con aviso de nube");
await p.click("#gd-cancel");

/* ---- Compartir, Publicar, Preparación de datos para IA y AI Chat ---- */
await p.click("#btn-share"); await p.waitForSelector('.mdl-menu[data-menu="compartido"]');
check((await menuTexts()).map((x) => x.trim()).filter(Boolean).join("|") === "Compartir|Publicar mis cambios|Traer cambios|Historial|Abrir informe compartido|Exportar a PDF|Exportar a PowerPoint", "Compartir ▾ verde: solo opciones que funcionan (carpeta compartida y exportar)");
const fondo = await p.locator('.mdl-menu[data-menu="compartido"]').evaluate((e) => [getComputedStyle(e).backgroundColor, getComputedStyle(document.documentElement).getPropertyValue("--panel"), e.getBoundingClientRect().height]);
check(!/rgba\(.*, 0(\.\d+)?\)$/.test(fondo[0]) && fondo[2] > 150, "el menú verde es opaco y muestra todas sus filas " + fondo.join(" "));
await p.evaluate(() => document.querySelectorAll(".mdl-menu").forEach((x) => x.remove()));
await p.keyboard.press("Escape"); await p.locator(".mdl-modal").first().evaluate((e) => e.remove()).catch(() => {});
await p.click('.rbtn[data-act="publish"]'); await p.locator("dialog").getByRole("button", { name: "Carpeta compartida", exact: true }).click();
check((await p.locator(".mdl-modal .md-h b").innerText()) === "Binam Data" && (await p.locator(".mdl-modal .md-b").innerText()).includes("¿Desea guardar los cambios?") && (await p.locator(".mdl-modal .md-f button").allInnerTexts()).join("|") === "Guardar|Cancelar", "Publicar con cambios pide «¿Desea guardar los cambios?» Guardar/Cancelar");
await p.click("#pub-cancel"); check(await modalGone(), "Cancelar cierra el aviso sin publicar");
await p.click('.rbtn[data-act="prepia"]');
check((await p.locator(".mdl-modal .md-h b").innerText()) === "Preparación de datos para IA" && (await p.locator("#prep-ok").count()) === 1, "Preparación de datos para IA: descripciones y sinónimos");
await p.keyboard.press("Escape");
await p.click('.rbtn[data-act="copilot"]');
await p.locator("#ai-setup").waitFor({ state: "visible" });
check((await p.locator("#ai-panel h2").innerText()).startsWith("AI Chat") && /falta/.test(await p.locator("#ai-setup").innerText()) && await p.locator("#ai-input").isDisabled() && !/no está disponible|copilot/i.test(await p.locator("#ai-panel").innerText()), "AI Chat: sin configurar explica qué falta y no deja escribir");
await p.click("#ai-setup-options"); await p.locator("#ai-preset").waitFor();
for (const [n, url] of [["OpenAI", "https://api.openai.com/v1"], ["Mistral", "https://api.mistral.ai/v1"], ["Gemini (Google)", "https://generativelanguage.googleapis.com/v1beta/openai"], ["DeepSeek", "https://api.deepseek.com/chat/completions"], ["Qwen (DashScope)", "https://dashscope-intl.aliyuncs.com/compatible-mode/v1"], ["Kimi (Moonshot)", "https://api.moonshot.ai/v1"], ["MiniMax", "https://api.minimax.io/v1"], ["Ollama (local)", "http://localhost:11434/v1"]]) {
  await p.locator("#ai-preset").selectOption({ label: n });
  check((await p.locator("#ai-url").inputValue()) === url && (await p.locator("#ai-name").inputValue()) === n && (await p.locator("#ai-key").inputValue()) === "", `ajuste predefinido ${n}: rellena la dirección y ninguna clave`);
}
await p.click("#op-ok");
await p.click('#ai-close'); check(!(await p.locator("#ai-panel").isVisible()), "el panel de AI Chat se cierra");

if (process.env.BINAM_TEST_VENTAS_XLSX) {
  const names = await p.evaluate(() => S.model.tables.map(t => t.name));
  await openMenu();
  await menuClick("Libro de Excel");
  await p.fill("#gdf-path", process.env.BINAM_TEST_VENTAS_XLSX);
  await p.click("#gdf-next");
  await p.locator('.gdf-leaf[data-item="Ventas"] input').check();
  await p.click("#gdf-load");
  const loaded = await p.waitForFunction(names => S.model.tables.find(t => !names.includes(t.name)), names);
  check((await loaded.jsonValue()).columns[0]?.type === "date", "El libro de ventas de ejemplo importa la primera columna como fecha");
  await loaded.dispose();
}

const real = errors.filter((e) => !/status of 400/.test(e));
check(real.length === 0, "sin errores de consola " + real.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
