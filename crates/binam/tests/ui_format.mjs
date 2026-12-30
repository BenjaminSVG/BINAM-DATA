// Panel Formato: nombres y orden de secciones (Desktop 2.159), buscador, guardar/cargar. node ui_format.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 700) => p.waitForTimeout(ms);
const SUM = { type: "agg", agg: "SUM", table: "Ventas", column: "Cantidad" };
const CAT = { table: "Productos", column: "Categoria" };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await settle(2500);

let cur = null;
const mk = async (type) => (cur = await mk0(type));
const mk0 = (type) => p.evaluate(([type, SUM, CAT]) => {
  addPage(); S.page = S.report.pages.length - 1; renderAll();
  const v = addVisual(type);
  Object.assign(v.fields, type === "card" ? { values: [SUM] } : { values: [SUM], groups: [CAT] });
  v.x = 0; v.y = 0; v.w = 10; v.h = 8; saveReport(); renderCanvas();
  S.sel = v.id; S.vtab = "format"; renderViz();
  return v.id;
}, [type, SUM, CAT]);
const tab = async (k) => { await p.evaluate(([k, id]) => { S.sel = id; S.vtab = "format"; S.fsub = k; renderViz(); }, [k, cur]); await settle(200); };
const heads = () => p.locator("#vizpane .fmt > .fsec2 > .fhead .ft").allInnerTexts();
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const VISUAL = ["Valores preestablecidos de estilo", "Eje X", "Eje Y", "Leyenda", "Múltiplos pequeños", "Líneas de cuadrícula", "Control deslizante de zoom", "Columnas", "Etiquetas de datos", "Fondo de área de trazado"];
const GENERAL = ["Propiedades", "Título", "Botones de acción", "Efectos", "Formato de datos", "Iconos de encabezado", "Información sobre herramientas", "Texto alternativo"];

// ---- gráfico de columnas ----
const col = await mk("column");
await settle(900);
await tab("visual");
const tabs = await p.locator("#vizpane .fsubs button").allInnerTexts();
check(same(tabs, ["Objeto visual", "General"]), "pestañas: " + tabs.join(" | "));
let hs = await heads();
check(same(hs, VISUAL), "Objeto visual (columnas): " + hs.join(", "));
check((await p.locator("#vizpane .fmt .fhead.open").count()) === 0, "todas las secciones plegadas por defecto");
check((await p.locator('#vizpane .fhead.off[data-dis="presets"]').count()) === 1, "Valores preestablecidos: desactivado con aviso");
await tab("general");
hs = await heads();
check(same(hs, GENERAL), "General (columnas): " + hs.join(", "));

// buscador
const q = p.locator('#vizpane input[aria-label="Buscar en el formato"]');
await q.fill("zoom");
await settle(200);
let vis = await p.locator("#vizpane .fmt > .fsec2:not([hidden]) > .fhead .ft").allInnerTexts();
check(vis.length === 0 || vis.every((x) => /zoom/i.test(x)), "buscador (General): sin coincidencias de zoom en General -> " + vis.join(","));
await tab("visual");
await q.fill("zoom"); await settle(200);
vis = await p.locator("#vizpane .fmt > .fsec2:not([hidden]) > .fhead .ft").allInnerTexts();
check(same(vis, ["Control deslizante de zoom"]), "buscador filtra secciones: " + vis.join(","));
await q.fill("cuadr"); await settle(200);
vis = await p.locator("#vizpane .fmt > .fsec2:not([hidden]) > .fhead .ft").allInnerTexts();
check(same(vis, ["Líneas de cuadrícula"]), "buscador por fragmento: " + vis.join(","));
await q.fill(""); await settle(200);
check((await p.locator("#vizpane .fmt > .fsec2:not([hidden])").count()) === VISUAL.length, "buscador vacío muestra todas");

// columnas contiene colores; función real de fondo de área de trazado
await p.locator('#vizpane .fhead[data-sec="bars"]').click();
check((await p.locator('#vizpane .fhead[data-sec="colors"]').count()) === 1, "«Columnas» contiene «Colores de datos»");
const n0 = await p.locator(`.visual[data-id="${col}"] rect.plotbg`).count();
await p.locator('#vizpane .fhead[data-sec="plotarea"]').click(); // sin interruptor en la cabecera: «Mostrar» va dentro (notes/68 R78)
await p.locator('#vizpane [data-fmt="plotarea.show"]').evaluate((e) => e.click());
await settle(800);
const n1 = await p.locator(`.visual[data-id="${col}"] rect.plotbg`).count();
check(n0 === 0 && n1 === 1, "Fondo de área de trazado dibuja el fondo");

// iconos de encabezado y texto alternativo
await tab("general");
await p.locator('#vizpane .fhead[data-sec="headicons"] input').evaluate((e) => e.click());
await settle(500);
check(await p.locator(`.visual[data-id="${col}"].noicons`).count() === 1, "Iconos de encabezado off oculta la barra");
await p.locator('#vizpane .fhead[data-sec="alt"]').click();
await p.locator('#vizpane [data-fmt="alt.text"]').fill("Ventas por categoría");
await settle(300);
check((await p.locator(`.visual[data-id="${col}"]`).getAttribute("aria-label")) === "Ventas por categoría", "Texto alternativo -> aria-label");
await p.locator('#vizpane .fhead[data-sec="effects"]').click();
check((await p.locator('#vizpane .fhead[data-sec="shadow"]').count()) === 1, "Efectos contiene Fondo, Borde, Sombra");
await p.locator('#vizpane .fhead[data-sec="title"]').click();
await p.locator('#vizpane [data-fmt="title.text"]').fill("Título guardado");
await p.locator('#vizpane [data-fmt="title.subtitle"]').fill("Subtítulo propio");
await settle(400);
check((await p.locator(`.visual[data-id="${col}"] .pbi-subtitle`).innerText()) === "Subtítulo propio", "Subtítulo del formato de Título se ve al momento");
// escribir de seguido en un campo de formato es un solo paso de Deshacer
const sub = p.locator('#vizpane [data-fmt="title.subtitle"]');
await sub.fill(""); await sub.pressSequentially("Escrito", { delay: 30 });
await settle(400);
await p.locator("#btn-undo").click(); await settle(900);
check(await p.evaluate((id) => !visual(id).format.title?.subtitle, col), "lo escrito se deshace de una vez");
await p.locator("#btn-redo").click(); await settle(900);
check(await p.evaluate((id) => visual(id).format.title.subtitle === "Escrito", col), "y Rehacer lo recupera");
await p.evaluate((id) => { IX.select([id], id); renderViz(); }, col);

// guardar y cargar conserva valores
await p.evaluate(() => { const v = visual(S.sel); v.format.grid = { ...v.format.grid, color: "#123456" }; saveReport(); });
await p.evaluate(async () => { await api("PUT", "/api/report", JSON.stringify(S.report, (k, x) => (k[0] === "_" ? undefined : x))); S.report = await api("GET", "/api/report"); renderAll(); });
await settle(900);
const kept = await p.evaluate((id) => { const v = visual(id); return [fo(v, "title", "text"), fo(v, "alt", "text"), fo(v, "headicons", "show"), fo(v, "plotarea", "show"), fo(v, "grid", "color")]; }, col);
check(same(kept, ["Título guardado", "Ventas por categoría", false, true, "#123456"]), "guardar/cargar conserva valores: " + JSON.stringify(kept));
// proyecto antiguo (sin secciones nuevas) carga con valores por defecto
const old = await p.evaluate((id) => { const v = visual(id); delete v.format.plotarea; delete v.format.headicons; delete v.format.alt; return [fo(v, "plotarea", "show"), fo(v, "headicons", "show"), fo(v, "alt", "text")]; }, col);
check(same(old, [false, true, ""]), "proyecto antiguo: valores por defecto de las secciones nuevas");

// ---- otros tipos: lista general común ----
for (const t of ["card", "line"]) {
  await mk(t); await settle(600); await tab("general");
  hs = await heads();
  check(same(hs, GENERAL), `General (${t}): ` + hs.join(", "));
  await tab("visual");
  hs = await heads();
  check(hs.length > 0 && !hs.includes("Información sobre herramientas") && !hs.includes("Formato de datos"), `Objeto visual (${t}) conserva secciones propias (por medir): ` + hs.join(", "));
}
// sin visual seleccionado: el buscador sigue presente
await p.evaluate(() => { S.sel = null; renderViz(); });
check((await p.locator('#vizpane input[aria-label="Buscar en el formato"]').count()) === 1, "buscador presente sin visual seleccionado");

check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
