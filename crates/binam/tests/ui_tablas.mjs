// «Tablas sugeridas» (Excel) y «Seleccionar tablas relacionadas» (SQLite) en «Elegir datos» (notes/102).  node ui_tablas.mjs <url> <outdir>
// Necesita python con openpyxl para crear el libro y la base; sin él, falla.
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const work = path.resolve(out, "tablas_work"); fs.mkdirSync(work, { recursive: true });
const xlsx = path.join(work, "bloques.xlsx"), db = path.join(work, "fk.db");
fs.rmSync(db, { force: true });
execFileSync("python", ["-I", "-c", `
import openpyxl, sqlite3, sys
from openpyxl.worksheet.table import Table
wb = openpyxl.Workbook()
vertical = wb.active
vertical.title = 'Vertical'
for row in [['Producto', 'Cantidad'], ['A', 1], ['B', 2], ['C', 3], [' '],
            ['Ciudad', 'Total'], ['Lima', 5], ['Quito', 6], [],
            ['Mes', 'Total'], ['Enero', 7]]:
    vertical.append(row)
lado = wb.create_sheet('Lado')
for row in [['A', 'B', None, 'C', 'D'], [1, 2, None, 3, 4], [5, 6, None, 7, 8]]:
    lado.append(row)
titulo = wb.create_sheet('Titulo')
for row in [['Reporte anual'], [], ['Año', 'Total'], [2025, 12], [2026, 15]]:
    titulo.append(row)
limpia = wb.create_sheet('Limpia')
for row in [['A', 'B'], [1, 2], [3, 4]]:
    limpia.append(row)
definida = wb.create_sheet('Definida')
for row in [['Ventas'], [], ['Producto', 'Total'], ['A', 1], ['B', 2]]:
    definida.append(row)
definida.add_table(Table(displayName='VentasDefinidas', ref='A3:B5'))
for i, row in enumerate([['Otro', 'Total'], ['C', 3], ['D', 4]], start=3):
    for j, value in enumerate(row, start=4):
        definida.cell(i, j, value)
wb.save(sys.argv[1])
d = sqlite3.connect(sys.argv[2])
d.executescript('create table cliente(id integer primary key); create table pedido(id integer primary key, c int references Cliente(id)); create table linea(id int, p int references pedido(id)); create table suelta(x int); insert into cliente values(1);')
d.commit()
`, xlsx, db]);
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
const open = async (name, file) => { await openGd(name); await p.fill("#gdf-path", file); await p.click("#gdf-next"); await p.waitForSelector(".gdf-leaf"); };
const box = (n) => p.locator(`.gdf-leaf[data-item="${n}"] input`);
const queryM = (name) => p.evaluate((n) => (PQ.list.find((q) => q.name === n) || {}).m || "", name);
const loaded = (name) => p.waitForFunction((n) => S.model.tables.some((t) => t.name === n), name, { timeout: 20000 });
const run = (m) => p.evaluate((m) => api("POST", "/api/m/run", { m, limit: 50 }), m);

await p.goto(url);
await p.waitForSelector("#menutabs .mt");

/* ---- Excel: libro de referencia de Desktop 2.161 ---- */
await open("Libro de Excel", xlsx);
const nodes = await p.locator(".gdf-node .gdf-tn").allInnerTexts();
const suggestions = ["Reporte anual (Titulo)", "Tabla 1 (Vertical)", "Tabla 2 (Vertical)", "Tabla 3 (Lado)", "Tabla 4 (Lado)"];
const actual = (await p.locator(".gdf-leaf[title^='Hoja:'] span").allInnerTexts()).filter(Boolean); // el icono también es un span
check(nodes.join("|") === "Libro de Excel|Tablas sugeridas" && actual.join("|") === suggestions.join("|"), "cinco sugerencias en orden: " + actual.join("|"));
check(await box("VentasDefinidas").count() === 1, "la tabla definida aparece en el libro");
check((await p.locator('.gdf-leaf[title="Hoja: Definida"]').count()) === 0, "la hoja con una tabla definida y un rango aparte no genera sugerencias");
await box("Tabla 1 (Vertical)").check();
await p.waitForSelector(".gdf-grid tbody tr");
const th = await p.locator(".gdf-grid th").allInnerTexts();
check(th.length === 2 && th.every((name, i) => name.endsWith("Column" + (i + 1))) && (await p.locator(".gdf-grid tbody tr").count()) === 4, "vista previa con encabezados genéricos y cuatro filas");
await box("Tabla 2 (Vertical)").check();
await box("Reporte anual (Titulo)").check();
await p.waitForSelector(".gdf-grid tbody tr");
check((await p.locator(".gdf-grid tbody tr").first().innerText()).includes("Año"), "la vista previa omite el título y conserva la fila de encabezados");
await p.click("#gdf-load");
for (const n of ["Tabla 1 (Vertical)", "Tabla 2 (Vertical)", "Reporte anual (Titulo)"]) await loaded(n);
const m1 = await queryM("Tabla 1 (Vertical)"), r1 = await run(m1), r2 = await run(await queryM("Tabla 2 (Vertical)"));
check(m1.includes("Table.Skip(") && m1.includes("Table.SelectColumns(") && JSON.stringify(r1.rows) === '[["Producto","Cantidad"],["A",1],["B",2],["C",3]]', "la consulta reproduce el primer bloque: " + JSON.stringify(r1.rows));
check(JSON.stringify(r2.rows) === '[["Ciudad","Total"],["Lima",5],["Quito",6]]' && r2.columns.join() === "Column1,Column2", "el segundo bloque conserva la fila de encabezados: " + JSON.stringify(r2));
const mt = await queryM("Reporte anual (Titulo)"), rt = await run(mt);
check(mt.includes("[DelayTypes=false, ReadNumericDates=true]") && mt.includes("Table.Skip(Hoja_sheet, each try") && rt.columns.join() === "Column1,Column2" && JSON.stringify(rt.rows) === '[["Año","Total"],[2025,12],[2026,15]]', "la consulta salta dinámicamente el título: " + JSON.stringify(rt));

/* ---- importar una hoja con el nombre de una tabla que ya existe no la reemplaza ---- */
await p.evaluate(async () => { await api("POST", "/api/import/csv?name=Limpia", "propia\n1\n2\n3"); await loadAll(); });
await open("Libro de Excel", xlsx);
await box("Limpia").check(); await p.waitForSelector(".gdf-grid tbody tr");
await p.click("#gdf-load"); await loaded("Limpia1");
const kept = await p.evaluate(() => S.model.tables.find((t) => t.name === "Limpia").columns.map((c) => c.name));
check(kept.join() === "propia", "la tabla existente se conserva y la nueva es «Limpia1»: " + kept.join());

/* ---- SQLite: claves foráneas, un salto por pulsación ---- */
await open("SQLite", db);
check(await p.locator("#gdf-related").isDisabled(), "relacionadas: desactivado sin selección");
await box("pedido").check(); await p.click("#gdf-related"); await p.waitForFunction(() => document.querySelector('.gdf-leaf[data-item="linea"] input').checked);
check(await box("cliente").isChecked() && !(await box("suelta").isChecked()), "desde pedido marca cliente y linea, no la suelta");
await p.click("#gdf-related"); await p.waitForFunction(() => /No hay más/.test(document.querySelector("#gdf-err").textContent));
check(true, "sin más relacionadas avisa");

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
