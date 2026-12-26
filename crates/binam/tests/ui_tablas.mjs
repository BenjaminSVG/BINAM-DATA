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
wb = openpyxl.Workbook(); ws = wb.active; ws.title = 'Informe'
rows = [['Ventas 2026'], ['Producto', 'Cantidad'], ['A', 1], ['B', 2], [], ['Ciudad', 'Total'], ['Lima', 5]]
for r in rows: ws.append(r)
c = wb.create_sheet('Limpia'); c.append(['x', 'y']); c.append([1, 2])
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

/* ---- Excel: dos bloques con un título encima; la hoja limpia no se sugiere ---- */
await open("Libro de Excel", xlsx);
await p.waitForSelector('.gdf-leaf[data-item="Tabla 2"]');
const nodes = await p.locator(".gdf-node .gdf-tn").allInnerTexts();
check(nodes.join("|") === "Libro de Excel|Tablas sugeridas" && (await p.locator('.gdf-leaf[data-item="Tabla 3"]').count()) === 0, "dos tablas sugeridas, ninguna de la hoja limpia: " + nodes.join("|"));
await box("Tabla 1").check(); await settle(800);
const th = await p.locator(".gdf-grid th").allInnerTexts();
check(th.length === 2 && th[0].includes("Producto") && (await p.locator(".gdf-grid tbody tr").count()) === 2, "vista previa: encabezados sin el título y 2 filas: " + th.join(","));
await box("Tabla 2").check(); await settle(500);
await p.click("#gdf-load"); await loaded("Tabla 1"); await loaded("Tabla 2");
const m1 = await queryM("Tabla 1"), r1 = await run(m1), r2 = await run(await queryM("Tabla 2"));
check(m1.includes("Table.Skip(") && m1.includes("Table.SelectColumns(") && JSON.stringify(r1.rows) === '[["A",1],["B",2]]', "la consulta reproduce el primer bloque: " + JSON.stringify(r1.rows));
check(JSON.stringify(r2.rows) === '[["Lima",5]]' && r2.columns.join() === "Ciudad,Total", "y el segundo: " + JSON.stringify(r2));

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
