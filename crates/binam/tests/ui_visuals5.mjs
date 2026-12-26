import { createRequire } from "node:module";
import assert from "node:assert/strict";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import os from "node:os";

const fixture = process.env.BINAM_LAB_PBIP;
if (!fixture) {
  console.log("SKIP: define BINAM_LAB_PBIP con la ruta al archivo PBIP normalizado");
  console.log("0 passed, 0 failed");
  process.exit(0);
}

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://127.0.0.1:8787", output = process.env.TEMP || "."] = process.argv.slice(2);
const project = JSON.parse(fs.readFileSync(fixture, "utf8").replace(/^\uFEFF/, ""));

const json = (file) => JSON.parse(fs.readFileSync(file, "utf8").replace(/^\uFEFF/, ""));
const readPages = (pbip, document = json(pbip)) => {
  const pages = path.join(path.dirname(pbip), document.artifacts.find((item) => item.report).report.path, "definition", "pages");
  return json(path.join(pages, "pages.json")).pageOrder.map((id) => {
    const dir = path.join(pages, id);
    const visual = json(path.join(dir, "visuals", fs.readdirSync(path.join(dir, "visuals"))[0], "visual.json")).visual;
    const roles = Object.fromEntries(Object.entries(visual.query?.queryState || {}).map(([role, state]) => [role, state.projections]));
    return { name: json(path.join(dir, "page.json")).displayName, type: visual.visualType, roles, objects: visual.objects || {} };
  });
};
const expected = readPages(fixture, project);

// La muestra guarda los nombres anteriores; al exportar salen los medidos en Desktop 2.161 (95109c6).
const TYPES_2161 = {
  goalVisual: "scorecard", paginatedReportVisual: "rdlVisual", listSlicerVisual: "listSlicer",
  powerAppsVisual: "PowerApps_PBI_CV_C29F1DCC_81F5_4973_94AD_0517D44CC06A", powerAutomateVisual: "FlowVisual_C29F1DCC_81F5_4973_94AD_0517D44CC06A",
};
const ROLES_2161 = { shapeMap: { Color: "Value" }, keyDriversVisual: { Explain: "ExplainBy" }, decompositionTreeVisual: { Explain: "ExplainBy" } };
const asDesktop2161 = (row) => ({
  ...row,
  type: TYPES_2161[row.type] || row.type,
  roles: Object.fromEntries(Object.entries(row.roles).map(([role, projections]) => [
    ROLES_2161[row.type]?.[role] || role,
    row.type === "listSlicerVisual" ? projections.map((p) => ({ ...p, active: true })) : projections,
  ])),
});

const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  await page.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  await page.goto(url);
  const loaded = await page.evaluate((path) => api("POST", "/api/import_pbip", { path }), fixture);
  let converted, canRender = loaded.ok === true;
  if (loaded.status === "pending_confirmation") {
    assert.ok(process.env.BINAM_CONVERT, "BINAM_CONVERT es necesario para leer el informe sin evaluar las consultas externas");
    converted = JSON.parse(execFileSync(process.env.BINAM_CONVERT, ["import-model", fixture], { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 }));
    assert.equal(converted.ok, true);
    console.log("INFO PBIP con fuentes externas: se comprueba el informe sin ejecutar sus consultas");
    if (process.env.BINAM_SAMPLE_A_PBIX && path.extname(process.env.BINAM_SAMPLE_A_PBIX).toLowerCase() === ".pbix") {
      // La ruta PBIX carga la instantánea guardada; no ejecuta M al abrir.
      const local = await page.evaluate(async (path) => {
        const result = await api("POST", "/api/import_pbip", { path });
        return result.status === "pending_confirmation"
          ? api("POST", "/api/import_pbip", { path, confirm_paths: result.external_paths }) : result;
      }, process.env.BINAM_SAMPLE_A_PBIX);
      assert.equal(local.ok, true, local.status);
      await page.evaluate((r) => api("PUT", "/api/report", r), converted.project.report);
      canRender = true;
      console.log("INFO El modelo local con datos procede del PBIX de muestra A");
    }
  } else {
    assert.equal(loaded.ok, true, loaded.status);
  }
  if (canRender) await page.evaluate(() => loadAll());
  const rendered = canRender ? await page.evaluate(async () => {
    const rows = [];
    const host = h("div", { style: "width:620px;height:440px;position:absolute;top:-1000px" });
    document.body.append(host);
    for (const pg of S.report.pages) {
      for (const v of pg.visuals) {
        const body = h("div", { style: "width:100%;height:100%" });
        host.replaceChildren(body);
        await drawVisual(v, body, S.tick);
        const error = body.querySelector(".err")?.textContent ?? null;
        rows.push({ name: pg.name, type: v.pbi?.visualType, binam: v.type, error, content: !!body.querySelector("svg.vz, .mrc, .kpi, .kpiv, .card-wrap, table, .dtree, .slv, .slicer, input, select, .tiles, .sl-items"), fields: Object.fromEntries(Object.entries(v.fields).filter(([, chips]) => chips.length).map(([well, chips]) => [well, chips.length])), marks: body.querySelectorAll("svg .mk, tbody tr, .card-val, .mv-card, .vb input").length, text: body.textContent.trim().slice(0, 160) });
      }
    }
    host.remove();
    return rows;
  }) : converted.project.report.pages.flatMap((pg) => pg.visuals.map((v) => ({ name: pg.name, type: v.pbi?.visualType, binam: v.type })));
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "lab-visuals.json"), JSON.stringify({ expected, rendered, load: loaded.load, diagnostics: converted?.diagnostics || loaded.diagnostics }, null, 2));
  assert.equal(rendered.length, expected.length);
  const actual = new Map(rendered.map((row) => [row.name, row]));
  for (const row of expected) assert.equal(actual.get(row.name)?.type, row.type, row.name);
  const errors = rendered.filter((row) => row.error);
  assert.deepEqual(errors.filter((row) => !["pyvis", "rvis"].includes(row.binam) || !/no están habilitados/.test(row.error)), []);
  if (canRender) {
    const loadedInDesktop = /^(0[1-9]|1[0-9]|2[4-9]|33|38|40) /;
    assert.deepEqual(rendered.filter((row) => loadedInDesktop.test(row.name) && !row.content), []);
    const percent = rendered.find((row) => row.name.startsWith("05 ") && row.name.endsWith("Formato"));
    assert.match(percent.text, /\d+[.,]\d{2}\s*%/);
    const funnel = rendered.find((row) => row.name.startsWith("15 ") && row.name.endsWith("Formato"));
    assert.match(funnel.text, /170[.,]6\s*%/);
  }
  if (converted) {
    const tempRoot = path.resolve(os.tmpdir());
    const tmp = fs.mkdtempSync(path.join(tempRoot, "binam-lab-"));
    assert.equal(path.dirname(tmp), tempRoot);
    try {
      const data = path.join(tmp, "project.json");
      fs.writeFileSync(data, JSON.stringify(converted.project));
      const result = JSON.parse(execFileSync(process.env.BINAM_CONVERT, ["export-pbip", data, path.join(tmp, "export")], { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 }));
      assert.equal(result.ok, true);
      assert.deepEqual(readPages(result.pbip), expected.map(asDesktop2161));
      console.log("PASS vuelta PBIR: visualType, roles, campos proyectados y objects exactos en 88 páginas");
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  }
  if (canRender && process.env.BINAM_LAB_SHOTS) {
    for (const index of [10, 20, 30, 40, 41, 50, 60, 70, 80, 88]) {
      await page.evaluate(async (index) => {
        document.querySelector("#lab-shot")?.remove();
        const current = S.report.pages[index - 1];
        const v = current.visuals[0];
        const shell = h("div", { id: "lab-shot", style: "position:fixed;inset:12px auto auto 12px;width:960px;height:540px;background:white;z-index:99999;display:flex;flex-direction:column" });
        const body = h("div", { style: "min-height:0;flex:1" });
        shell.append(h("h3", { style: "margin:8px;font-size:15px" }, current.name), body);
        document.body.append(shell);
        await drawVisual(v, body, S.tick);
      }, index);
      await page.locator("#lab-shot").screenshot({ path: path.join(output, `lab-page-${index}.png`) });
    }
  }
  console.log(`PASS ${rendered.length} páginas con visualType preservado${canRender ? " y sin errores de renderizado inesperados" : " (dibujo omitido)"}`);
  console.log(`${converted ? 2 : 1} passed, 0 failed`);
} finally {
  await browser.close();
}
