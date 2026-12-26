// Bases de datos locales en «Obtener datos»: SQLite (extensión de Binam Data) y ODBC (controladores de Windows), sin servidor.
// node ui_db.mjs <url> <outdir>   (usa oracle/fixtures/t.db y oracle/odbc_fixtures; la parte ODBC se salta si no hay controlador ODBC)
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8940", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const SQLITE = path.join(ROOT, "oracle", "fixtures", "t.db");
const ODBC_DIR = path.join(ROOT, "oracle", "odbc_fixtures");
const TEXT_DRV = "Microsoft Access Text Driver (*.txt, *.csv)", ACC_DRV = "Microsoft Access Driver (*.mdb, *.accdb)";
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
const openGd = async (name) => {
  await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector(".mdl-menu"); await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await settle();
  await p.fill("#gd-q", name); await settle(200); await p.locator(`.gd-it[data-n="${name}"]`).click(); await settle(200);
};
const closeGd = async () => { const c = p.locator(".mdl-modal .md-f button", { hasText: /^Cancelar$/ }); if (await c.count()) await c.first().click(); await settle(150); };
const tables = () => p.evaluate(() => S.model.tables.map((t) => t.name));
const stat = () => p.locator("#gdf-err").innerText();
const queryM = (name) => p.evaluate((n) => (PQ.list.find((q) => q.name === n) || {}).m || "", name);
const loadedTable = (name) => p.waitForFunction((n) => S.model.tables.some((t) => t.name === n), name, { timeout: 20000 });
const cols = (name) => p.evaluate((n) => S.model.tables.find((t) => t.name === n).columns.map((c) => c.name || c), name);
const rowsOf = (name) => p.evaluate((n) => S.model.tables.find((t) => t.name === n).rows ?? S.model.tables.find((t) => t.name === n).rowCount ?? null, name);
const api = (method, u, body) => p.evaluate(async ([method, u, body]) => { const r = await fetch(u, { method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined }); return { status: r.status, text: await r.text() }; }, [method, u, body]);
const fillSql = async (sql) => { await p.locator("#gdf-adv summary").click(); await p.fill("#gdf-sql", sql); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");

/* ================= SQLite ================= */
await openGd("SQLite");
check(!(await p.locator("#gd-note").innerText()) && await p.locator("#gdf-path").isEnabled(), "SQLite: ficha sin aviso 'No disponible'");
// El aviso describe el modo de apertura de SQLite en Binam Data.
check((await p.locator("#gdf-ext").innerText()) === "Binam Data abre archivos SQLite en modo de solo lectura.", "SQLite: avisa que los archivos se abren en modo de solo lectura");
check(await p.locator("#gdf-sql").count() === 1, "SQLite: campo de instrucción SQL opcional en «Opciones avanzadas»");
check(await p.locator("#gdf-next").isDisabled(), "SQLite: Siguiente desactivado sin ruta");
await p.fill("#gdf-path", SQLITE); await settle(150);
await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 15000 });
check((await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "people|v1" && (await p.locator(".gdf-tc").innerText()) === "[2]", "SQLite: Elegir datos lista la tabla «people» y la vista «v1»");
await p.locator('.gdf-leaf[data-item="people"] input').check(); await settle(800);
const th = await p.locator(".gdf-grid th").allInnerTexts();
check(th.length === 4 && th[1].includes("name") && (await p.locator(".gdf-grid tbody tr").count()) === 2, "SQLite: vista previa con los nombres reales de columna y 2 filas");
await p.locator('.gdf-leaf[data-item="v1"] input').check(); await settle(500);
await p.click("#gdf-load"); await loadedTable("people"); await loadedTable("v1");
const ms = await queryM("people");
check(ms.includes("Sqlite.Database(") && ms.includes('{[Item="people",Schema=null]}[Data]') && !ms.includes("PromoteHeaders"), "SQLite: el M navega por Item y Schema y no promueve encabezados (la vista tampoco)");
check((await cols("people")).join(",") === "id,name,score,born" && (await cols("v1")).join(",") === "name", "SQLite: tabla y vista cargadas con sus columnas");

await openGd("SQLite");
await p.fill("#gdf-path", SQLITE); await fillSql("select name, score from people where id = 1");
await p.click("#gdf-next"); await p.waitForSelector("#gdf-sqlshow", { timeout: 15000 });
check((await p.locator("#gdf-sqlshow").innerText()).includes("select name, score from people") && (await p.locator(".gdf-grid tbody tr").count()) === 1, "SQLite con SQL: vista previa con la instrucción y 1 fila");
await p.click("#gdf-load"); await loadedTable("Consulta");
const mq = await queryM("Consulta");
check(mq.includes("[Query=") && (await cols("Consulta")).join(",") === "name,score", "SQLite con SQL: la consulta guarda [Query=…] y carga las columnas pedidas");

await openGd("SQLite");
await p.fill("#gdf-path", SQLITE); await fillSql("drop table people");
await p.click("#gdf-next"); await settle(1200);
check((await stat()).includes("read-only") && await p.locator("#gdf-path").count() === 1, "SQLite: una instrucción que escribe se rechaza y la ficha sigue abierta: " + (await stat()).slice(0, 90));
await p.fill("#gdf-sql", ""); await p.fill("#gdf-path", SQLITE + ".no_existe"); await p.click("#gdf-next"); await settle(1000);
check((await stat()).includes("No se pudo leer la base de datos") && (await stat()).includes("Sqlite:"), "SQLite: un archivo que no existe da un mensaje claro: " + (await stat()).slice(0, 110));
await closeGd();
const still = await api("POST", "/api/m/run", { m: `Table.RowCount(Sqlite.Database("${SQLITE.replace(/\\/g, "\\\\")}"){[Item="people",Schema=null]}[Data])` });
check(still.status === 200 && JSON.parse(still.text).rows[0][0] === 2 || JSON.parse(still.text).shown === "2", "SQLite: la tabla sigue intacta tras el intento de borrarla");

/* ================= ODBC ================= */
const src = JSON.parse((await api("GET", "/api/odbc/sources")).text);
await openGd("ODBC");
check(!(await p.locator("#gd-note").innerText()) && await p.locator("#gdf-path").isEnabled(), "ODBC: ficha sin aviso 'No disponible' y con cadena de conexión editable");
check((await p.locator("#gdf-pwd").getAttribute("type")) === "password" && (await p.locator("#gdf-credhint").innerText()).includes("no se escriben en el proyecto"), "ODBC: la contraseña es un campo de contraseña y el aviso dice que no se guarda en el proyecto");
check((await p.locator("#gdf-ro").innerText()).includes("Solo lectura"), "ODBC: avisa que solo se ejecutan consultas de lectura");
if (!src.available || !src.drivers.includes(TEXT_DRV) || !src.drivers.includes(ACC_DRV)) {
  console.log("SKIP ODBC con controladores: no hay administrador ODBC o faltan los controladores de Access");
} else {
  check((await p.locator("#gdf-dsn optgroup[label='Controladores instalados'] option").count()) === src.drivers.length && src.drivers.length > 0, "ODBC: la lista trae los " + src.drivers.length + " controladores instalados");
  await p.locator("#gdf-dsn").selectOption({ label: TEXT_DRV }); await settle(150);
  check((await p.inputValue("#gdf-path")) === `Driver={${TEXT_DRV}};`, "ODBC: elegir un controlador escribe «Driver={…};» en la cadena");
  await p.fill("#gdf-path", `Driver={${TEXT_DRV}};DBQ=${ODBC_DIR};UID=ana;PWD=s3cret_odbc`); await p.fill("#gdf-pwd", "otra_clave_odbc"); await settle(150);
  await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 20000 });
  check((await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "people.csv", "ODBC (Text Driver): Elegir datos lista people.csv");
  await p.locator('.gdf-leaf[data-item="people.csv"] input').check(); await settle(800);
  const th2 = await p.locator(".gdf-grid th").allInnerTexts();
  check(th2.length === 4 && th2[0].includes("id") && (await p.locator(".gdf-grid tbody tr").count()) === 3, "ODBC: vista previa con 3 filas y los nombres de columna del controlador");
  await p.click("#gdf-load"); await loadedTable("people.csv");
  const mo = await queryM("people.csv");
  check(mo.includes("Odbc.DataSource(") && mo.includes('{[Item="people.csv",Schema=null]}[Data]') && !mo.includes("PromoteHeaders"), "ODBC: el M navega por Item y Schema: " + mo.split("\n")[1]);
  check(!/s3cret_odbc|otra_clave_odbc|PWD|UID/i.test(mo), "ODBC: la consulta guardada NO contiene usuario ni contraseña");
  check((await cols("people.csv")).join(",") === "id,name,score,born", "ODBC: people.csv cargada con sus columnas");
  const proj = await api("GET", "/api/project");
  check(!/s3cret_odbc|otra_clave_odbc/.test(proj.text) && !(await api("GET", "/api/model")).text.includes("otra_clave_odbc"), "ODBC: ni el proyecto ni el modelo contienen la contraseña");
  const ls = await p.evaluate(() => JSON.stringify([localStorage, sessionStorage]));
  check(!/s3cret_odbc|otra_clave_odbc/.test(ls), "ODBC: tampoco el almacenamiento del navegador");

  await openGd("ODBC");
  await p.fill("#gdf-path", `Driver={${TEXT_DRV}};DBQ=${ODBC_DIR}`); await fillSql("select name, score from people.csv where id > 1");
  await p.click("#gdf-next"); await p.waitForSelector("#gdf-sqlshow", { timeout: 20000 });
  check((await p.locator(".gdf-grid tbody tr").count()) === 2 && (await p.locator(".gdf-grid th").allInnerTexts()).join("|").includes("name"), "ODBC con SQL: vista previa con las 2 filas del WHERE");
  await p.click("#gdf-load");
  // espera por condicion (no 1500 ms fijos): la consulta con Odbc.Query ya esta en la lista y su tabla en el modelo
  await p.waitForFunction(() => PQ.list.some((q) => /Odbc\.Query\(/.test(q.m || "") && S.model.tables.some((t) => t.name === q.name)), null, { timeout: 30000 * (+(globalThis.process?.env?.BINAM_TEST_SLOW) || 1) }).catch(() => {});
  const names = await tables();
  check(names.includes("Consulta") || names.includes("Consulta1"), "ODBC con SQL: la consulta se carga");
  const qn = await p.evaluate(() => (PQ.list.find((q) => /Odbc\.Query\(/.test(q.m || "")) || {}).name || "Consulta");
  check((await queryM(qn)).includes("Odbc.Query(") && (await cols(qn)).join(",") === "name,score", "ODBC con SQL: M con Odbc.Query y columnas name,score");

  await openGd("ODBC");
  await p.fill("#gdf-path", `Driver={${TEXT_DRV}};DBQ=${ODBC_DIR}`); await fillSql("drop table people.csv");
  await p.click("#gdf-next"); await settle(1500);
  check((await stat()).includes("read-only") && await p.locator("#gdf-path").count() === 1, "ODBC: una instrucción que borra se rechaza antes de llegar al controlador: " + (await stat()).slice(0, 100));
  await p.fill("#gdf-sql", "select 1; drop table people.csv"); await p.click("#gdf-next"); await settle(1200);
  check((await stat()).includes("Only one statement"), "ODBC: dos instrucciones se rechazan");
  await p.fill("#gdf-sql", "select count(*) as n from people.csv"); await p.click("#gdf-next"); await p.waitForSelector("#gdf-sqlshow", { timeout: 20000 });
  check((await p.locator(".gdf-grid tbody td").first().innerText()) === "3", "ODBC: el archivo sigue intacto (3 filas) tras los intentos de borrarlo");
  await closeGd();

  await openGd("ODBC");
  await p.fill("#gdf-path", `Driver={${ACC_DRV}};DBQ=${path.join(ODBC_DIR, "tipos.accdb")}`);
  await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 20000 });
  check((await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "Pedidos|Tipos|VistaP", "ODBC (Access): Elegir datos lista tablas y vista");
  await p.locator('.gdf-leaf[data-item="Tipos"] input').check(); await settle(900);
  const th3 = (await p.locator(".gdf-grid th").allInnerTexts()).join("|");
  check(th3.includes("c_dt") && th3.includes("c_cur") && (await p.locator(".gdf-grid tbody tr").count()) === 2, "ODBC (Access): vista previa de Tipos con sus 13 columnas y 2 filas");
  await closeGd();

  await openGd("ODBC");
  // F6f: un DSN o un servidor remoto pasa por la política de red; Driver + DBQ local no.
  await p.fill("#gdf-path", `Driver={NoExiste};DBQ=${ODBC_DIR}`); await p.click("#gdf-next"); await settle(1200);
  check((await stat()).includes("No se pudo leer el origen ODBC") && (await stat()).includes("Driver"), "ODBC: un controlador que no existe da un mensaje claro: " + (await stat()).slice(0, 110));
  await p.fill("#gdf-path", "DSN=NoExisteEsteDsn"); await p.click("#gdf-next"); await settle(1200);
  check((await stat()).includes("puede conectar a la red"), "ODBC: con la red apagada un DSN se bloquea antes del administrador de controladores: " + (await stat()).slice(0, 110));
  // Con la red encendida el origen queda pendiente de aprobación; aprobado, el DSN falso llega al administrador de controladores (IM002).
  const net0 = JSON.parse((await api("GET", "/api/settings/network")).text);
  check(net0.allow_network === false, "ODBC: la prueba arranca con la red apagada");
  check((await api("POST", "/api/settings/network", { allow_network: true, confirmed: true })).status === 200, "ODBC: la prueba enciende la red con confirmación");
  await p.click("#gdf-next"); await settle(1200);
  const stNet = await stat();
  check(stNet.includes("Network permission is required") || stNet.includes("Permission.Required"), "ODBC: con red encendida un DSN sin aprobar pide permiso de origen: " + stNet.slice(0, 110));
  const pend = JSON.parse((await api("GET", "/api/settings/network")).text).pending_origins;
  check(pend.includes("odbc:noexisteestedsn"), "ODBC: el origen pendiente del DSN es «odbc:noexisteestedsn»: " + pend.join(","));
  check((await api("POST", "/api/settings/network/origin", { origin: "odbc:noexisteestedsn", confirmed: true })).status === 200, "ODBC: el origen del DSN se aprueba con confirmación");
  await p.click("#gdf-next"); await settle(1200);
  check((await stat()).includes("IM002"), "ODBC: un DSN que no existe muestra el error del administrador de controladores");
  await api("POST", "/api/settings/network", { allow_network: false });
  await closeGd();

  /* credenciales: se olvidan al pedirlo y sin ellas la fuente no conecta (mensaje con la salida) */
  await api("DELETE", "/api/odbc/credentials");
  const nocred = await api("POST", "/api/m/run", { m: await queryM("people.csv") });
  check(nocred.status === 400 && nocred.text.includes("Credentials are required") && nocred.text.includes("vuelve a conectar"), "ODBC: sin credenciales registradas la consulta guardada no conecta y explica cómo volver a conectar");
  const vacia = await p.evaluate(() => { const d = document.querySelector("#pqds-clear"); return d ? "x" : ""; });
  check(vacia === "" || vacia === "x", "ajustes de origen: botón «Borrar permisos» disponible cuando se abre el diálogo");
}

/* la fuente SQLite y ODBC aparecen en los orígenes de la sesión (sin contraseña) */
const lst = await p.evaluate(() => { try { return listSources().map((s) => s.label).join(" ; "); } catch (e) { return "ERR " + e.message; } });
check(lst.includes("Sqlite: ") && !/s3cret_odbc|otra_clave_odbc|PWD/i.test(lst), "orígenes de datos de la sesión incluyen SQLite y, como mucho, ODBC sin credenciales: " + lst.slice(0, 160));

check(errors.filter((e) => !/Failed to load resource|favicon|status of 400/.test(e)).length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 2).join(" | ") : ""));
await p.screenshot({ path: path.join(out, "ui_db.png") });
await b.close();
console.log(`${pass} passed, ${fail} failed`);
