import { createRequire } from "node:module";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_page2_"));
const template = fileURLToPath(new URL("./data/pbip_mini/", import.meta.url));
const files = fs.readdirSync(template, { recursive: true, withFileTypes: true });
for (const entry of files.filter((e) => e.isFile())) {
  const rel = path.relative(template, path.join(entry.parentPath, entry.name));
  const dest = path.join(dir, rel);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, fs.readFileSync(path.join(template, rel), "utf8").replaceAll("__DATA__", dir.replaceAll("\\", "/")));
}
const schema = "https://developer.microsoft.com/json-schemas/fabric/item/report/definition";
const write = (file, value) => {
  const dest = path.join(dir, file);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, JSON.stringify(value));
};
const report = "Mini.Report/definition";
write("Mini.pbip", { version: "1.0", artifacts: [{ report: { path: "Mini.Report" } }] });
write("Mini.Report/definition.pbir", { version: "4.0", datasetReference: { byPath: { path: "../Mini.SemanticModel" } } });
write(report + "/version.json", { $schema: schema + "/versionMetadata/1.0.0/schema.json", version: "2.0.0" });
write(report + "/report.json", { $schema: schema + "/report/3.4.0/schema.json" });
write(report + "/pages/pages.json", { $schema: schema + "/pagesMetadata/1.1.0/schema.json", pageOrder: ["main", "detail", "tip"], activePageName: "main" });
const writePage = (name, displayName, fields = {}) => write(report + `/pages/${name}/page.json`, {
  $schema: schema + "/page/2.1.0/schema.json", name, displayName, width: 960, height: 720, displayOption: "FitToPage", ...fields,
});
const fieldExpr = { Column: { Expression: { SourceRef: { Entity: "Sales" } }, Property: "Region" } };
const pageBinding = { name: "Pod", type: "Drillthrough", parameters: [{ name: "Param_Region", boundFilter: "Region", fieldExpr }] };
writePage("main", "Inicio", { displayOption: "FitToWidth" });
writePage("detail", "Detalles", {
  visibility: "HiddenInViewMode", pageBinding,
  filterConfig: { filters: [{ name: "Region", field: fieldExpr, type: "Categorical", howCreated: "Drillthrough" }] },
});
writePage("tip", "Tooltip", { width: 320, height: 240, type: "Tooltip", displayOption: "ActualSize" });

const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const p = await ctx.newPage();
  await p.goto(process.argv[2] || "http://localhost:8795");
  await p.click('#menutabs [data-tab="Archivo"]');
  await p.click('#ribbon .rbtn[data-act="pbip"]');
  await p.fill(".pq-dlg input", path.join(dir, "Mini.pbip"));
  await p.click(".pq-dlg [data-ok]");
  await p.waitForFunction(() => S.report?.pages[0]?.id === "main");
  const tabs = p.locator("#pagebar .pg[data-i]");
  assert.deepEqual(await tabs.evaluateAll((all) => all.map((b) => b.textContent.replace("×", "").trim())), ["Inicio", "Detalles", "Tooltip"]);
  assert.equal(await tabs.nth(1).evaluate((b) => b.classList.contains("hid")), true);
  assert.equal(await p.locator("#pane-filters").evaluate(el => el.classList.contains("collapsed")), false);
  assert.equal(await p.evaluate(() => S.zEff), await p.evaluate(() => clampZ(($("#canvaswrap").clientWidth - 32) / PAGE_W)));
  await p.evaluate(() => ACT.reading());
  assert.equal(await tabs.nth(1).isVisible(), false);
  assert.equal(await tabs.nth(2).isVisible(), false);
  const drill = await p.evaluate(() => {
    const field = { table: "Sales", column: "Region" };
    const [[, i]] = IX.dtOk(field);
    IX.act.drill(i, field, "East");
    return { page: page().id, filter: S.cross.values[0] };
  });
  assert.deepEqual(drill, { page: "detail", filter: "East" });
  await p.locator("#pagebar .ix-return").click();
  await p.evaluate(() => ACT.reading());
  const src = await tabs.nth(2).boundingBox(), dst = await tabs.nth(1).boundingBox();
  await p.mouse.move(src.x + src.width / 2, src.y + src.height / 2);
  await p.mouse.down();
  await p.mouse.move(dst.x + dst.width / 2, dst.y + dst.height / 2, { steps: 8 });
  await p.mouse.up();
  assert.deepEqual(await p.evaluate(() => S.report.pages.map((pg) => pg.id)), ["main", "tip", "detail"]);
  await p.waitForFunction(async () => (await api("GET", "/api/report")).pages[1]?.id === "tip");
  console.log("PASS importación PBIR, ancho, pestañas de lectura, navegación de detalle con filtro y orden persistido");

  const out = path.join(dir, "export");
  await p.evaluate((dest) => api("POST", "/api/export_pbip", { dir: dest }), out);
  const readPage = (name) => {
    const entry = fs.readdirSync(out, { recursive: true }).find((f) => f.split(path.sep).slice(-3).join("/") === `pages/${name}/page.json`);
    return JSON.parse(fs.readFileSync(path.join(out, entry), "utf8"));
  };
  assert.equal(readPage("main").displayOption, "FitToWidth");
  assert.equal(readPage("detail").visibility, "HiddenInViewMode");
  assert.deepEqual(readPage("detail").pageBinding, pageBinding);
  const tip = readPage("tip");
  assert.deepEqual([tip.width, tip.height, tip.type, tip.displayOption], [320, 240, "Tooltip", "ActualSize"]);
  console.log("PASS PBIR reexporta displayOption, visibility, pageBinding y type");
} finally {
  await browser.close();
  fs.rmSync(dir, { force: true, recursive: true });
}
