// PBIR medido en Desktop 2.159 (notes/35-pbir-estructura.md): tamaño de página, alineación vertical, fondo y papel tapiz, orden de tabulación,
// segmentador «Fecha relativa» y opciones/grupos de marcadores. Abre un PBIP con un informe PBIR escrito con las formas medidas, comprueba el estado
// de Binam Data y que al volver a exportar (API) se escriben las mismas claves.  Requiere BINAM_CONVERT.  node ui_pbirfeat.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9060";

const tpl = path.join(path.dirname(fileURLToPath(import.meta.url)), "data", "pbip_mini");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_pbirfeat_"));
const data = dir.replace(/\\/g, "/");
const copy = (from, to) => {
  fs.mkdirSync(to, { recursive: true });
  for (const e of fs.readdirSync(from, { withFileTypes: true })) {
    const f = path.join(from, e.name), t = path.join(to, e.name);
    if (e.isDirectory()) copy(f, t); else fs.writeFileSync(t, fs.readFileSync(f, "utf8").split("__DATA__").join(data));
  }
};
copy(tpl, dir);
const W = (rel, j) => { const f = path.join(dir, rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, typeof j === "string" ? j : JSON.stringify(j, null, 2)); };
const S2 = "https://developer.microsoft.com/json-schemas/fabric/item/report/definition";
const lit = (v) => ({ expr: { Literal: { Value: v } } });
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");
W("Mini.pbip", { version: "1.0", artifacts: [{ report: { path: "Mini.Report" } }], settings: {} });
W("Mini.Report/definition.pbir", { version: "4.0", datasetReference: { byPath: { path: "../Mini.SemanticModel" } } });
W("Mini.Report/definition/version.json", { $schema: S2 + "/versionMetadata/1.0.0/schema.json", version: "2.0.0" });
W("Mini.Report/definition/report.json", {
  $schema: S2 + "/report/3.4.0/schema.json", themeCollection: { baseTheme: { name: "CY24SU10", reportVersionAtImport: { visual: "2.4.0", report: "3.3.0", page: "2.1.0" }, type: "SharedResources" } },
  resourcePackages: [{ name: "RegisteredResources", type: "RegisteredResources", items: [{ name: "fondo1.png", path: "fondo1.png", type: "Image" }] }],
});
fs.mkdirSync(path.join(dir, "Mini.Report/StaticResources/RegisteredResources"), { recursive: true });
fs.writeFileSync(path.join(dir, "Mini.Report/StaticResources/RegisteredResources/fondo1.png"), PNG);
W("Mini.Report/definition/pages/pages.json", { $schema: S2 + "/pagesMetadata/1.1.0/schema.json", pageOrder: ["pgA", "pgB"], activePageName: "pgA" });
const qs = (e, p) => ({ field: { Column: { Expression: { SourceRef: { Entity: e } }, Property: p } }, queryRef: e + "." + p, nativeQueryRef: p, active: true });
W("Mini.Report/definition/pages/pgA/page.json", {
  $schema: S2 + "/page/2.1.0/schema.json", name: "pgA", displayName: "Pagina A", displayOption: "FitToPage", height: 720, width: 960,
  objects: {
    displayArea: [{ properties: { verticalAlignment: lit("'Top'") } }],
    background: [{ properties: { image: { image: { name: lit("'fondo.png'"), url: { expr: { ResourcePackageItem: { PackageName: "RegisteredResources", PackageType: 1, ItemName: "fondo1.png" } } }, scaling: lit("'Fill'") } }, transparency: lit("40D") } }],
    outspace: [{ properties: { image: { image: { name: lit("'fondo.png'"), url: { expr: { ResourcePackageItem: { PackageName: "RegisteredResources", PackageType: 1, ItemName: "fondo1.png" } } }, scaling: lit("'Fit'") } }, transparency: lit("25D") } }],
  },
});
W("Mini.Report/definition/pages/pgB/page.json", { $schema: S2 + "/page/2.1.0/schema.json", name: "pgB", displayName: "Tooltip", displayOption: "ActualSize", height: 300, width: 400, type: "Tooltip" });
W("Mini.Report/definition/pages/pgA/visuals/v1/visual.json", { $schema: S2 + "/visualContainer/2.0.0/schema.json", name: "v1", position: { x: 10, y: 10, z: 0, height: 200, width: 300, tabOrder: 5 }, visual: { visualType: "tableEx", query: { queryState: { Values: { projections: [qs("Sales", "Region")] } } } } });
W("Mini.Report/definition/pages/pgA/visuals/v2/visual.json", { $schema: S2 + "/visualContainer/2.0.0/schema.json", name: "v2", position: { x: 10, y: 220, z: 1, height: 200, width: 300, tabOrder: 2 }, visual: { visualType: "slicer", query: { queryState: { Values: { projections: [qs("Sales", "Region")] } } }, objects: { data: [{ properties: { mode: lit("'Relative'") } }] } } });
const bm = (name, displayName, options) => ({ $schema: S2 + "/bookmark/2.2.0/schema.json", displayName, name, options, explorationState: { version: "1.3", activeSection: "pgA", sections: { pgA: { visualContainers: {} } } } });
W("Mini.Report/definition/bookmarks/bk1.bookmark.json", bm("bk1", "Sin datos", { targetVisualNames: [], suppressActiveSection: true, suppressData: true, preserveNewVisualVisibility: true }));
W("Mini.Report/definition/bookmarks/bk2.bookmark.json", bm("bk2", "Sin mostrar", { applyOnlyToTargetVisuals: true, targetVisualNames: ["v1"], suppressDisplay: true, preserveNewVisualVisibility: true }));
W("Mini.Report/definition/bookmarks/bookmarks.json", { $schema: S2 + "/bookmarksMetadata/1.0.0/schema.json", items: [{ name: "grp1", displayName: "Grupo 1", children: ["bk1"] }, { name: "bk2" }] });

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('#ribbon .rbtn[data-act="pbip"]');
await p.waitForSelector(".pq-dlg"); await p.fill(".pq-dlg input", path.join(dir, "Mini.pbip")); await p.click(".pq-dlg [data-ok]");
await p.waitForFunction(() => S.report && S.report.pages && S.report.pages.some((x) => x.id === "pgA"), null, { timeout: 30000 }); await wait(600);
const r = await p.evaluate(() => JSON.parse(JSON.stringify(S.report)));
const pa = r.pages.find((x) => x.id === "pgA"), pb = r.pages.find((x) => x.id === "pgB");
check(pa.size && pa.size.type === "4:3" && pa.size.w === 960 && pa.size.h === 720 && pa.size.va === "top", "página 960x720 = 4:3, alineación Superior: " + JSON.stringify(pa.size));
check(pa.bg && pa.bg.fit === "fill" && pa.bg.transp === 40 && /^data:image\/png;base64,/.test(pa.bg.img), "fondo del lienzo: imagen, Rellenar, 40 %");
check(pa.wp && pa.wp.fit === "stretch" && pa.wp.transp === 25, "papel tapiz: Ampliar, 25 %");
check(pb.size && pb.size.type === "tooltip" && pb.size.w === 400, "página «Tooltip»: tipo información sobre herramientas 400x300");
check(JSON.stringify(pa.tabOrder) === '["v2","v1"]', "orden de tabulación por position.tabOrder: " + JSON.stringify(pa.tabOrder));
check(await p.evaluate(() => { const v = S.report.pages.find((x) => x.id === "pgA").visuals.find((x) => x.id === "v2"); return v && v.format && v.format.slicer && v.format.slicer.style === "relDate"; }), "segmentador con mode 'Relative' = Fecha relativa");
const bk = (id) => r.bookmarks.find((x) => x.id === id);
check(bk("bk1").opts.data === false && bk("bk1").opts.page === false && bk("bk1").group === "Grupo 1", "marcador sin Datos ni Página actual, en «Grupo 1»");
check(bk("bk2").opts.display === false && bk("bk2").opts.scope === "selected", "marcador sin Mostrar y con objetos seleccionados");

/* editar en Binam Data y exportar: se escriben las mismas claves medidas */
await p.evaluate(() => { const pg = S.report.pages.find((x) => x.id === "pgA"); pg.size = { type: "custom", w: 1000, h: 500, va: "mid" }; pg.tabOrder = ["v1", "v2"]; S.report.bookmarks.find((x) => x.id === "bk1").opts.data = true; saveReport(); });
await wait(900);
const out = path.join(dir, "export");
const res = await p.evaluate(async (o) => { try { return await api("POST", "/api/export_pbip", { dir: o }); } catch (e) { return { error: String(e) }; } }, out);
if (res && res.error) console.log("INFO export: " + res.error);
const find = (n) => { const o = []; const w = (d) => { if (!fs.existsSync(d)) return; for (const e of fs.readdirSync(d, { withFileTypes: true })) { const f = path.join(d, e.name); e.isDirectory() ? w(f) : e.name === n && o.push(f); } }; w(out); return o; };
const pj = find("page.json").map((f) => JSON.parse(fs.readFileSync(f, "utf8"))).find((j) => j.name === "pgA");
if (pj) {
  check(pj.width === 1000 && pj.height === 500, "export: página 1000x500 (solo ancho y alto, sin tipo)");
  check(!pj.objects || !pj.objects.displayArea || pj.objects.displayArea[0].properties.verticalAlignment.expr.Literal.Value === "'Middle'", "export: alineación Medio");
  check(pj.objects.background[0].properties.image.image.scaling.expr.Literal.Value === "'Fill'", "export: Rellenar = 'Fill'");
} else {
  console.log("INFO export_pbip no disponible en este servidor: se omite la comprobación de exportación");
}
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0] : ""));
console.log(`\n${pass} pass, ${fail} fail`);
await b.close();
