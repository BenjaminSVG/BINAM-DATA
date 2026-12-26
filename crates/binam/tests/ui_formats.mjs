// Formatos de archivo en «Obtener datos»: Parquet, Excel .xls, XML, HTML local, PDF, detección por extensión y contenido, mensajes de error.
// node ui_formats.mjs <url> <outdir>   (usa los archivos de oracle/formats_fixtures)
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8910", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const FX = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../oracle/formats_fixtures");
const fx = (n) => path.join(FX, n);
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

await p.goto(url);
await p.waitForSelector("#menutabs .mt");

/* ---- detección por contenido (funciones puras de formats.js) ---- */
const sn = (bytes, name) => p.evaluate(([bytes, name]) => FMT.sniff(new Uint8Array(bytes), name), [[...bytes], name]);
const fileBytes = (n) => [...fs.readFileSync(fx(n))];
check((await sn(fileBytes("plain.parquet"), "datos.csv")) === "parquet", "contenido PAR1 con extensión .csv -> parquet");
check((await sn(fileBytes("book.xls"), "libro.txt")) === "xls" && (await sn(fileBytes("book_lo.xlsx"), "x.dat")) === "xlsx", "OLE2 -> xls y zip con xl/workbook.xml -> xlsx, sea cual sea la extensión");
check((await sn(fileBytes("book.ods"), "a.xlsx")) === "ods" && (await sn(fileBytes("fake.pbix"), "a.zip")) === "pbix" && (await sn(fileBytes("book.pdf"), "a.csv")) === "pdf", "ods, pbix y pdf se reconocen por contenido");
check((await sn(fileBytes("page.html"), "p.txt")) === "html" && (await sn(fileBytes("doc.xml"), "d.txt")) === "xml" && (await sn([...Buffer.from('[{"a":1}]')], "j.csv")) === "json" && (await sn(fileBytes("q.csv"), "q.json")) === "text", "html, xml, json y texto por contenido");

/* ---- filtros del selector ---- */
const accepts = {};
for (const [n, acc] of [["Libro de Excel", ".xlsx,.xlsm,.xls"], ["Texto o CSV", ".csv,.txt,.tsv,.prn"], ["JSON", ".json"], ["XML", ".xml"], ["Parquet", ".parquet"], ["PDF", ".pdf"]]) {
  await openGd(n);
  accepts[n] = await p.locator("#gdf-file").getAttribute("accept");
  check(accepts[n] === acc, `selector de «${n}»: filtro ${acc}`);
  await closeGd();
}

/* ---- Parquet: archivo elegido, vista previa y carga ---- */
await openGd("Parquet");
check(!/^No disponible/.test(await p.locator("#gd-note").innerText()) && await p.locator("#gdf-browse").isEnabled(), "Parquet: ficha disponible");
await p.locator("#gdf-file").setInputFiles(fx("plain.parquet")); await settle(300);
await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th", { timeout: 15000 });
const heads = await p.locator(".gdf-grid th").allInnerTexts();
check(heads.length === 14 && heads.some((x) => x.includes("i32")) && heads.some((x) => x.includes("bin")), "Parquet: vista previa con las 14 columnas del archivo");
check((await p.locator(".gdf-grid tbody tr").count()) === 4, "Parquet: 4 filas");
const cells = await p.locator(".gdf-grid tbody tr").first().innerText();
check(/alpha/.test(cells) && /2024-01-15/.test(cells) && /12\.34/.test(cells), "Parquet: texto, fecha y decimal legibles");
await p.click("#gdf-load"); await loadedTable("plain");
check((await queryM("plain")).includes("Parquet.Document(Binary.FromText("), "Parquet: el M generado usa Parquet.Document");
const dt = await p.evaluate(() => { const t = S.model.tables.find((x) => x.name === "plain"); return { cols: t.columns.map((c) => c.name || c) }; });
check(dt.cols.length === 14 && dt.cols.includes("dec") && dt.cols.includes("ts"), "Parquet: la tabla se carga en el modelo con sus 14 columnas");

/* ---- Parquet por ruta escrita: snappy + diccionario y zstd ---- */
for (const f of ["dict_snappy.parquet", "zstd.parquet"]) {
  await openGd("Parquet");
  await p.fill("#gdf-path", fx(f)); await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th", { timeout: 15000 });
  check((await p.locator(".gdf-grid tbody tr").count()) === 4, `Parquet ${f}: se lee por ruta`);
  const tn = f.replace(".parquet", "").replace(/_/g, " ");
  await p.click("#gdf-load"); await loadedTable(tn);
  check((await queryM(tn)).includes("File.Contents("), `Parquet ${f}: M con File.Contents`);
}

/* ---- el tipo manda sobre el origen elegido ---- */
await openGd("Texto o CSV");
await p.locator("#gdf-file").setInputFiles(fx("big.parquet")); await settle(300);
await p.click("#gdf-next"); await p.waitForSelector(".gdf-grid th", { timeout: 15000 });
check((await p.locator(".gdf-grid th").count()) === 3 && /parquet/i.test(await p.locator(".gdf-path").innerText()), "un .parquet elegido en «Texto o CSV» se carga como Parquet (3 columnas)");
await closeGd();

/* ---- Excel .xls (BIFF8): hojas sin $, ordenadas, y M con Name ---- */
await openGd("Libro de Excel");
await p.locator("#gdf-file").setInputFiles(fx("book.xls")); await settle(300);
await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 15000 });
check((await p.locator(".gdf-leaf").allInnerTexts()).join("|") === "Hoja ñ|Sheet1" && (await p.locator(".gdf-tc").innerText()) === "[2]", ".xls: Elegir datos lista «Hoja ñ» y «Sheet1»");
await p.locator('.gdf-leaf[data-item="Sheet1"] input').check(); await settle(800);
const th = await p.locator(".gdf-grid th").allInnerTexts();
check(th.length === 5 && th[0].includes("Name") && (await p.locator(".gdf-grid tbody tr").count()) === 3, ".xls: vista previa con encabezados promovidos y 3 filas");
await p.click("#gdf-load"); await loadedTable("Sheet1");
const mx = await queryM("Sheet1");
check(mx.includes('{[Name="Sheet1"]}[Data]') && mx.includes("Table.PromoteHeaders"), ".xls: el M navega por Name (no por Item/Kind) y promueve encabezados");
const xc = await p.evaluate(() => S.model.tables.find((t) => t.name === "Sheet1").columns.map((c) => c.name || c));
check(xc.join(",") === "Name,Qty,Price,Date,Ok", ".xls: Sheet1 cargada con sus 5 columnas: " + xc.join(","));

/* ---- formatos que no se admiten: mensaje claro, sin consulta ---- */
const before = (await tables()).length;
await openGd("Libro de Excel");
await p.locator("#gdf-file").setInputFiles(fx("book.ods")); await settle(300); await p.click("#gdf-next"); await settle(500);
check(/OpenDocument \(\.ods\) no es compatible/.test(await stat()) && (await p.locator(".gdf-leaf").count()) === 0, ".ods: mensaje claro (Desktop tampoco lo lee)");
await closeGd();
await openGd("Libro de Excel");
await p.locator("#gdf-file").setInputFiles(fx("fake.pbix")); await settle(300); await p.click("#gdf-next"); await settle(500);
// Texto visible actualizado por el cambio de marca.
check(/Los archivos \.pbix y \.pbit son informes/.test(await stat()), ".pbix: «es un informe, no un origen de datos»");
await closeGd();
await openGd("PDF");
await p.locator("#gdf-file").setInputFiles(fx("book.pdf")); await settle(300); await p.click("#gdf-next"); await settle(500);
// Texto visible actualizado por el cambio de marca.
check(/Binam Data no admite la extracción de tablas de archivos PDF/.test(await stat()), "PDF: «no extrae tablas» con alternativa");
await closeGd();
await openGd("Texto o CSV");
await p.fill("#gdf-path", fx("book.ods")); await p.click("#gdf-next"); await settle(400);
check(/\.ods/.test(await stat()), "ruta escrita con extensión .ods: mismo mensaje");
await closeGd();
check((await tables()).length === before, "los rechazos no crean consultas ni tablas");

/* ---- XML ---- */
await openGd("XML");
await p.fill("#gdf-path", fx("doc.xml")); await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 15000 });
check((await p.locator(".gdf-tn").innerText()) === "XML", "XML: navegador con el origen «XML»");
await p.locator(".gdf-leaf").first().locator("input").check(); await settle(800);
check((await p.locator(".gdf-grid tbody tr").count()) >= 1, "XML: vista previa de la tabla");
await p.click("#gdf-load"); await settle(1500);
check((await p.evaluate(() => PQ.list.some((q) => /Xml\.Tables\(File\.Contents\(/.test(q.m)))), "XML: el M usa Xml.Tables(File.Contents(...))");

/* ---- HTML local desde Página web ---- */
await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector(".mdl-menu"); await p.locator(".mdl-menu button", { hasText: /^Web$/ }).click(); await settle(300);
await p.fill("#gdf-path", fx("page.html")); await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf", { timeout: 15000 });
const leaves = await p.locator(".gdf-leaf").allInnerTexts();
check(leaves.length === 3 && leaves[0].startsWith("Cap") && leaves[2] === "Document", "HTML local: tablas con su título y el Document: " + leaves.join("|"));
await p.locator(".gdf-leaf").first().locator("input").check(); await settle(800);
check((await p.locator(".gdf-grid tbody tr").count()) === 2, "HTML local: vista previa de la primera tabla (2 filas)");
await p.click("#gdf-load"); await settle(1500);
check((await p.evaluate(() => PQ.list.some((q) => /Web\.Page\(File\.Contents\(/.test(q.m) && /\{0\}\[Data\]/.test(q.m)))), "HTML local: Web.Page(File.Contents(...)){0}[Data]");

/* ---- el flujo antiguo (Nueva consulta) también acepta los formatos ---- */
const conn = await p.evaluate(() => CONNECTORS.filter((c) => ["XML", "PDF", "Parquet", "Libro de Excel", "Texto o CSV", "JSON"].includes(c.n)).map((c) => c.n + ":" + (c.dis ? "dis" : "ok")).join(","));
check(conn === "Texto o CSV:ok,JSON:ok,Libro de Excel:ok,XML:ok,PDF:ok,Parquet:ok", "conectores del editor: " + conn);

check(errors.filter((e) => !/Failed to load resource|favicon/.test(e)).length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 2).join(" | ") : ""));
await p.screenshot({ path: path.join(out, "ui_formats.png") });
await b.close();
console.log(`${pass} passed, ${fail} failed`);
