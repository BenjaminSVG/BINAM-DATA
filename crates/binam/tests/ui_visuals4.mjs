import { createRequire } from "node:module";
import assert from "node:assert/strict";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://127.0.0.1:8787"] = process.argv.slice(2);
const browser = await chromium.launch({ channel: "msedge", headless: true });

try {
  const page = await browser.newPage();
  await page.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  await page.goto(url);
  await page.waitForSelector("#menutabs .mt");
  await page.evaluate(() => ACT.sample());
  await page.waitForSelector(".visual .card-val");

  const gauge = await page.evaluate(() => {
    addPage();
    const v = addVisual("gauge");
    const qty = (agg) => ({ type: "agg", agg, table: "Ventas", column: "Cantidad" });
    v.fields.values = [qty("AVERAGE")];
    v.fields.minimum = [qty("MIN")];
    v.fields.maximum = [qty("MAX")];
    saveReport();
    renderCanvas();
    renderViz();
    return v.id;
  });
  const dial = page.locator(`.visual[data-id="${gauge}"]`);
  await dial.locator(".gauge-val").waitFor();
  assert.equal(await dial.locator("svg.vz line").count(), 0);
  assert.equal(await dial.locator("svg.vz text").count(), 3);
  assert.equal(await page.getByText("Valor mínimo", { exact: true }).count(), 1);
  assert.equal(await page.getByText("Valor máximo", { exact: true }).count(), 1);
  const boundText = await dial.locator("svg.vz text").allTextContents();
  assert.notEqual(boundText[0], boundText[1]);
  console.log("PASS medidor: pozos mínimo y máximo conectados al motor");

  const root = await page.evaluate(async () => {
    addPage();
    const v = addVisual("decomp");
    v.fields.values = [{ type: "agg", agg: "AVERAGE", table: "Ventas", column: "Cantidad" }];
    v.fields.groups = [{ table: "Productos", column: "Categoria" }, { table: "Clientes", column: "Pais" }];
    const q = queryFor(v);
    const result = await api("POST", "/api/query", q);
    const expected = fv(v, result.rows[0][0], result.columns[0]);
    renderCanvas();
    return { id: v.id, expected, groupCount: q.groups.length };
  });
  assert.equal(root.groupCount, 0);
  const tree = page.locator(`.visual[data-id="${root.id}"]`);
  assert.equal(await tree.locator(".dn.root b").innerText(), root.expected);
  await tree.locator(".dexp").click(); // Desktop abre solo la raíz (R141)
  await tree.locator('button.dn').first().click();
  await tree.locator('.dcol[data-lvl="2"]').waitFor();
  console.log("PASS árbol: promedio de raíz calculado sin agrupar y expansión local");

  await page.evaluate(() => { S.sel = null; S.vtab = "build"; renderViz(); });
  await page.locator('#vizpane .vi[data-type="btnslicer"]').click();
  const slicer = await page.evaluate(() => {
    const v = visual(S.sel);
    return [v.type, v.pbi?.visualType, fo(v, "slicer", "style")];
  });
  assert.deepEqual(slicer, ["slicer", "advancedSlicerVisual", "tiles"]);
  console.log("PASS segmentación de botones: visualType PBIR guardado en el informe");
  await page.evaluate(() => { S.sel = null; S.vtab = "build"; renderViz(); });
  const gallery = await page.locator("#vizpane .vgrid .vi").evaluateAll((buttons) => buttons.map((b) => ({
    type: b.dataset.type, label: b.title, aria: b.getAttribute("aria-label"), x: b.offsetLeft, y: b.offsetTop,
  })));
  assert.deepEqual(gallery.map((b) => b.type).slice(34), [
    "goals", "gantt", "paginated", "btnslicer", "lstslicer", "inpslicer", "image", "arcgis", "powerapps", "automate", "moreviz",
  ]);
  assert.equal(gallery.length, 45);
  assert.deepEqual(gallery.slice(36, 42).map((b) => b.label), [
// Texto visible actualizado por el cambio de marca.
    "Informe paginado", "Segmentación de botones", "Segmentación de lista", "Segmentación de entrada", "Imagen", "ArcGIS Maps",
  ]);
  assert.ok(gallery.every((b, i) => b.label === b.aria && b.y === gallery[Math.floor(i / 6) * 6].y && b.x === gallery[i % 6].x));
  await page.locator('#vizpane .vi[data-type="image"]').click();
  await page.locator(".visual .img-ph").waitFor();
  await page.locator('#vizpane .vi[data-type="card"]').click();
  assert.equal(await page.evaluate(() => visual(S.sel).pbi.visualType), "cardVisual");
  console.log("PASS galería: seis columnas, 45 iconos, rótulos y creación de Imagen y Tarjeta nueva");

  await page.evaluate(async () => {
    S.model = await api("POST", "/api/import/csv?name=Agenda", "Tarea,Inicio,Fin\nDiseño,2026-12-01,2026-12-07\nPrueba,2026-12-07,2026-12-08\nInválida,2026-12-09,2026-12-02");
    addPage();
    S.sel = null;
    renderViz();
  });
  await page.locator('#vizpane .vi[data-type="gantt"]').click();
  await page.evaluate(() => {
    const v = visual(S.sel);
    for (const [well, column] of [["groups", "Tarea"], ["startDate", "Inicio"], ["endDate", "Fin"]]) {
      v.fields[well] = [{ table: "Agenda", column }];
    }
    saveReport();
    renderCanvas();
  });
  const tasks = page.locator(".gantt-task");
  await tasks.nth(1).waitFor();
  assert.equal(await tasks.count(), 2);
  assert.ok(Number(await tasks.first().getAttribute("width")) > Number(await tasks.last().getAttribute("width")));
  await page.locator("#vizpane").getByRole("tab", { name: "Formato", exact: true }).click();
  await page.getByText("Barras de tareas", { exact: true }).waitFor();
  console.log("PASS Gantt: tareas del modelo, duración proporcional, intervalo inválido omitido y panel Formato");
  console.log("5 passed, 0 failed");
} finally {
  await browser.close();
}
