// Cambiar nombre y eliminar columnas desde la interfaz, y deshacer con Ctrl+Z.  node ui_columnas.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";

const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1600, height: 1000 } });
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
await p.goto(url);
await p.locator("#startup-splash").waitFor({ state: "detached" });
await p.evaluate(async () => {
  await api("POST", "/api/project", {
    tables: { V: { columns: [{ name: "Id", values: [1, 2] }, { name: "Total", values: [10, 20] }] } }, relationships: [],
    measures: { Suma: { home: "V", expression: "SUM(V[Total])" } },
    queries: [{ name: "V", m: 'let\n    Origen = #table({"Id", "Total"}, {{1, 10}, {2, 20}})\nin\n    Origen' }],
  });
  await loadAll();
});
const model = () => p.evaluate(() => api("GET", "/api/model"));
const cols = async () => (await model()).tables.find((t) => t.name === "V")?.columns.map((c) => c.name).join(",");
const menu = async (column, item) => {
  if (!(await p.locator(`#fieldtree .field:has-text("${column}")`).first().isVisible())) await p.locator('#fieldtree .tbl[data-table="V"] .thead').click();
  await p.locator(`#fieldtree .field:has-text("${column}")`).first().click({ button: "right" });
  await p.locator(".ix-menu").getByRole("menuitem", { name: item, exact: true }).click();
};

await menu("Total", "Cambiar nombre");
await p.locator('.ix-dlg input[data-k="n"]').fill("Neto");
await p.locator(".ix-dlg [data-ok]").click();
await p.waitForFunction(() => S.model.tables[0].columns.some((c) => c.name === "Neto"));
let m = await model();
check(m.measures[0].expression === "SUM(V[Neto])", "la medida sigue al nuevo nombre");
check(m.queries[0].m.includes('Table.RenameColumns(Origen, {{"Total", "Neto"}})'), "la consulta recibe el paso de cambio de nombre");
await p.evaluate(() => api("POST", "/api/refresh"));
check((await cols()) === "Id,Neto", "actualizar conserva el nombre nuevo");

await menu("Neto", "Eliminar del modelo");
await p.getByRole("button", { name: "Sí", exact: true }).click();
await p.waitForFunction(() => S.model.tables[0].columns.length === 1);
check((await model()).queries[0].m.includes("Table.RemoveColumns"), "la consulta recibe el paso de quitar columna");
await p.keyboard.press("Control+z");
await p.waitForFunction(() => S.model.tables[0].columns.length === 2);
check((await cols()) === "Id,Neto", "Ctrl+Z devuelve la columna");

await p.evaluate(() => deleteTable("V"));
check((await model()).tables.length === 0, "tabla eliminada");
await p.keyboard.press("Control+z");
await p.waitForFunction(() => S.model.tables.length === 1);
m = await model();
check(m.measures.length === 1 && m.queries.length === 1, "Ctrl+Z devuelve la tabla con su medida y su consulta");

const visualId = await p.evaluate(async () => {
  const v = addVisual("table");
  v.fields.values.push({ type: "measure", name: "Suma" });
  saveReport();
  await renameTable("V", "Ventas nuevas");
  return v.id;
});
await p.waitForFunction((id) => visual(id)?.fields.values[0]?.name === "Suma", visualId);
check((await model()).measures[0].expression === "SUM('Ventas nuevas'[Neto])",
  "renombrar la tabla conserva la medida del visual recién agregado");
check(await p.evaluate(async (id) => (await api("GET", "/api/report")).pages[0].visuals.some((v) => v.id === id), visualId),
  "el visual recién agregado sigue guardado después de renombrar");

check(errors.length === 0, "sin errores de JavaScript " + errors.join(" | "));
console.log(`${pass} pasados, ${fail} fallados`);
await b.close();
