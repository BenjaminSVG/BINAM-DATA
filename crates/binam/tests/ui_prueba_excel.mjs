// Regresiones de interfaz del informe de prueba con un libro de Excel.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
const p = await browser.newPage();
await p.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
const errors = [];
p.on("pageerror", (e) => { errors.push(String(e)); console.error(e.stack); });
const url = process.argv[2] || "http://127.0.0.1:8787";
const project = {
  tables: { Ventas: { columns: [
    { name: "Categoria", values: ["A", "A", "B", "B"] },
    { name: "Mes", values: [1, 2, 1, 2] },
    { name: "Importe", values: [600000, 200000, 200000, 100000] },
  ] } },
  measures: { VentasTotales: { home: "Ventas", expression: "SUM(Ventas[Importe])" } },
  relationships: [],
  report: { pages: [{ id: "p1", name: "P", visuals: [] }] },
};
const open = async () => {
  await p.goto(url, { waitUntil: "domcontentloaded" });
  await p.waitForFunction(() => S.model && S.report);
  await p.evaluate(async (project) => {
    GDX.dirty.on = PQ.dirty = false;
    await openFileText("prueba.binam", JSON.stringify(project));
    if (!tableOf("Ventas")) throw Error(document.querySelector("#toast")?.textContent || "No se abrió el proyecto");
  }, project);
};
const visual = (type, extra) => ({
  type, id: "test", x: 0, y: 0, w: 8, h: 8,
  fields: { groups: [{ type: "column", table: "Ventas", column: "Categoria" }], values: [{ type: "measure", name: "VentasTotales" }] },
  ...extra,
});
const draw = (v) => p.evaluate((v) => { page().visuals = [norm(v)]; renderCanvas(); }, v);
const cases = {
  async M1() {
    await p.evaluate(async () => {
      setView("pq");
      await HOME.commit([{ name: "Prueba", m: 'let Origen = #table({"A","B"}, {{1,2}}), Paso = Table.FirstN(Origen, 1), Final = Table.LastN(Paso, 1) in Final', detect: false }], true);
      selectQuery("Prueba");
      await refresh();
    });
    await p.locator('#pq-grid th[data-i="0"] .pq-hd').click();
    assert.deepEqual(await p.evaluate(() => PQ.selCols), ["A"]);
    await p.locator('.pq-step[data-i="1"] .nm').click();
    await p.waitForSelector('.pq-step.on[data-i="1"]');
    await p.keyboard.press("Delete");
    await p.waitForFunction(() => !document.querySelector('.pq-step[data-i="2"]'), null, { timeout: 2000 });
    assert.deepEqual(await p.evaluate(() => PQ.steps.map((s) => s.name)), ["Origen", "Final"]);
    assert.deepEqual(await p.evaluate(() => PQ.run.columns), ["A", "B"]);
  },
  async M2() {
    await p.locator('[data-view="tmdl"]').click();
    assert.equal(await p.locator('#fieldtree [data-cat="Tablas"]').count(), 1);
    await p.locator('[data-view="report"]').click();
    assert.equal(await p.locator('#fieldtree .thead').getByText("Ventas", { exact: true }).count(), 1);
  },
  async M3() {
    await draw(visual("column"));
    await p.evaluate(() => M5.reset());
    await p.evaluate(() => IX.menu(10, 80, IX.moreItems(page().visuals[0])));
    await p.getByRole("menuitem", { name: /Ordenar por/ }).click();
    await p.getByRole("menuitem", { name: "Categoria" }).click();
    const sort = () => p.evaluate(() => queryFor(page().visuals[0]).order);
    assert.equal((await sort()).col, 0);
    await p.waitForFunction(() => !$("#btn-undo").classList.contains("dis"), null, { timeout: 2000 });
    await p.evaluate(() => { page().visuals[0].x++; saveReport(); M5.undo(); });
    assert.equal((await sort()).col, 0);
    await p.evaluate(() => M5.undo());
    assert.equal((await sort()).col, 1);
    await p.evaluate(() => M5.redo());
    assert.equal((await sort()).col, 0);
  },
  async M4() {
    await draw(visual("column", { format: { yAxis: { start: 500000, end: 750000 } } }));
    const bars = p.locator('.marks rect.mk');
    await bars.first().waitFor();
    assert.equal(await bars.count(), 1);
    const bounds = await bars.first().evaluate((r) => {
      const lines = [...r.ownerSVGElement.querySelectorAll("line")].filter((l) => l.getAttribute("y1") === l.getAttribute("y2")).map((l) => +l.getAttribute("y1"));
      // el extremo del eje (750 mil) puede no llevar línea de cuadrícula (R129): se calcula desde dos marcas del eje
        const ticks = [...r.ownerSVGElement.querySelectorAll("text")].map((t) => [t.textContent.match(/^(\d+(?:,\d+)?)\s*mill\.$/)?.[1], +t.getAttribute("y")]).filter(([v]) => v).map(([v, y]) => [parseFloat(v.replace(",", ".")) * 1e6, y]);
        if (ticks.length < 2) throw new Error("marcas: " + [...r.ownerSVGElement.querySelectorAll("text")].map((t) => t.textContent).join(" / "));
        const [a, b] = [ticks[0], ticks[ticks.length - 1]], at = (val) => Math.max(...lines) + ((val - 500000) / (b[0] - a[0])) * (b[1] - a[1]);
        return [r.y.baseVal.value, r.y.baseVal.value + r.height.baseVal.value, at(750000), Math.max(...lines)];
    });
    assert.ok(Math.abs(bounds[0] - bounds[2]) < 1 && Math.abs(bounds[1] - bounds[3]) < 1, bounds.join(", "));
  },
  async M5() {
    await draw(visual("table", {
      vcalcs: [{ label: "Doble", expr: "[VentasTotales] * 2" }],
      sparks: [{ y: { type: "measure", name: "VentasTotales" }, x: { table: "Ventas", column: "Mes" } }],
    }));
    await p.locator("tfoot .sparkline").waitFor();
    const [head, foot] = await p.evaluate(() => [$("#canvas thead tr").cells.length, $("#canvas tfoot .spk").cellIndex + 1]);
    assert.equal(head, 4);
    assert.equal(foot, head);
  },
  async M8() {
    await draw(visual("keyinf"));
    const top = p.locator(".ki").filter({ hasText: "Categoria es A" });
    await top.waitFor();
    assert.equal(await top.locator(".ar").evaluate((e) => e.style.color), "rgb(61, 163, 93)");
    await p.getByLabel("Dirección").selectOption("down"); // B baja la medida: sale al preguntar por la disminución (R141)
    assert.equal(await p.locator(".ki").filter({ hasText: "Categoria es B" }).locator(".ar").evaluate((e) => e.style.color), "rgb(214, 69, 80)");
  },
  async M10() {
    const responses = [];
    const route = async (r) => {
      responses.push(r.request().postDataJSON());
      await r.continue();
    };
    await p.route("**/api/project", route);
    try {
      const parent = process.platform === "win32" ? "D:/obi-build" : "/tmp";
      const folder = parent + "/sol-medui";
      const doc = { ...project, root: parent, path: parent + "/otro.binam", queries: [{ name: "Origen", m: `File.Contents("${folder}/Ventas.xlsx")` }] };
      const path = folder + "/Ventas.binam";
      // un .binam suelto no tiene carpeta de proyecto de confianza: incluso lo que está junto a él pide permiso
      await p.evaluate(([path, doc]) => { window.testOpen = PBFILE.openPicked({ name: "Ventas.binam", path, text: JSON.stringify(doc) }); }, [path, doc]);
      await p.locator("#trust-ok").waitFor();
      assert.equal(await p.locator("#trust-list li").count(), 1);
      await p.locator("#trust-ok").click();
      await p.evaluate(() => window.testOpen);
      assert.equal(await p.locator("#projname").inputValue(), "Ventas");
      assert.equal(responses.length, 2);
      assert.equal(responses[0].path, path);
      assert.equal(responses[0].root, undefined);
      doc.queries[0].m = `File.Contents("${parent}/Ventas.xlsx")`;
      await p.evaluate(([path, doc]) => { window.testOpen = openFileText(path, JSON.stringify(doc)); }, [path, doc]);
      await p.locator("#trust-cancel").waitFor({ timeout: 2000 });
      assert.match(await p.locator("#trust-list").textContent(), /Ventas\.xlsx/i);
      await p.locator("#trust-cancel").click();
      await p.evaluate(() => window.testOpen);
      assert.equal(responses.length, 3);
    } finally {
      await p.unroute("**/api/project", route);
    }
  },
  async M11() {
    await draw(visual("column"));
    await p.evaluate(() => IX.select(["test"], "test"));
    await p.locator("#fieldtree .fname").getByText("VentasTotales", { exact: true }).click();
    await p.getByText("Herramientas de medida", { exact: true }).waitFor({ timeout: 2000 });
    assert.equal(await p.locator('#menutabs [data-tab="Formato"]').count(), 1);
    assert.equal(await p.locator('#ribbon [aria-label="Nombre de la medida"]').inputValue({ timeout: 2000 }), "VentasTotales");
    await p.locator("#fieldtree .fname").getByText("Importe", { exact: true }).click();
    await p.getByText("Herramientas de columna", { exact: true }).waitFor({ timeout: 2000 });
    assert.equal(await p.locator('#ribbon [aria-label="Nombre de la columna"]').inputValue({ timeout: 2000 }), "Importe");
    await p.locator('[data-view="model"]').click();
    await p.locator("#fieldtree .fname").getByText("Importe", { exact: true }).click();
    assert.equal(await p.locator('#propbody [aria-label="Nombre de la columna"]').inputValue({ timeout: 2000 }), "Importe");
    await p.locator("#fieldtree .fname").getByText("VentasTotales", { exact: true }).click();
    assert.equal(await p.locator('#propbody [aria-label="Nombre de la medida"]').inputValue({ timeout: 2000 }), "VentasTotales");
  },
};
try {
  for (const [id, run] of Object.entries(cases)) {
    if (process.env.BINAM_EXCEL_CASE && process.env.BINAM_EXCEL_CASE !== id) continue;
    try {
      await open();
      await run();
      console.log("PASS " + id);
    } catch (e) {
      console.error("FAIL " + id, e);
      process.exitCode = 1;
    }
  }
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
