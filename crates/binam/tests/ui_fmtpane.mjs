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
const mk = async (type) => (cur = await p.evaluate(([type, SUM, CAT]) => {
  addPage(); S.page = S.report.pages.length - 1; renderAll();
  const v = addVisual(type);
  Object.assign(v.fields, type === "card" ? { values: [SUM] } : { values: [SUM], groups: [CAT] });
  v.x = 0; v.y = 0; v.w = 10; v.h = 8; saveReport(); renderCanvas();
  S.sel = v.id; S.vtab = "format"; S.fsub = "visual"; renderViz();
  return v.id;
}, [type, SUM, CAT]));
const heads = () => p.locator("#vizpane .fmt > .fsec2 > .fhead .ft").allInnerTexts();
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const PRE = "Valores preestablecidos de estilo", PLOT = "Fondo de área de trazado";
const LINE = [PRE, "Eje X", "Eje Y", "Eje Y secundario", "Leyenda", "Múltiplos pequeños", "Líneas de cuadrícula", "Control deslizante de zoom", "Líneas", "Sombrear área", "Marcadores", "Etiquetas de datos", "Etiquetas de serie", PLOT];
const STK = [PRE, "Eje X", "Eje Y", "Leyenda", "Múltiplos pequeños", "Líneas de cuadrícula", "Control deslizante de zoom", "Líneas", "Sombrear área", "Marcadores", "Etiquetas de datos", "Etiquetas de serie", "Total de etiquetas", PLOT];
const EXPECT = {
  line: LINE, area: LINE,
  stackarea: STK,
  pctarea: STK.filter((x) => x !== "Total de etiquetas"),
  waterfall: [PRE, "Eje X", "Eje Y", "Leyenda", "Líneas de cuadrícula", "Columnas", "Desglose", "Etiquetas de datos", PLOT],
  funnel: [PRE, "Colores", "Etiquetas de datos", "Etiquetas de categoría", "Etiquetas de tasa de conversión"],
  scatter: [PRE, "Eje X", "Eje Y", "Leyenda", "Líneas de cuadrícula", "Control deslizante de zoom", "Marcadores", "Etiqueta de categoría", PLOT],
  pie: [PRE, "Leyenda", "Segmentos", "Etiquetas de detalles", "Rotación"],
  donut: [PRE, "Leyenda", "Segmentos", "Etiquetas de detalles", "Rotación", "Valor central"],
  treemap: [PRE, "Leyenda", "Colores", "Presentación", "Etiquetas de datos", "Etiquetas de categoría"],
  gauge: [PRE, "Eje medidor", "Colores", "Etiquetas de datos", "Etiqueta objetivo", "Valor de globo"],
  kpi: [PRE, "Valor de globo", "Iconos", "Eje de tendencia", "Etiqueta objetivo", "Fecha"],
  card: [PRE, "Diseño de varias categorías", "Encabezado de categoría", "Diseño de múltiples tarjetas", "Tarjetas", "Llamada", "Imagen", "Diseño de etiquetas de referencia", "Etiquetas de referencia", "Gráfico de Tendencias (versión preliminar)"],
  table: [PRE, "Presentación", "Cuadrícula", "Valores", "Encabezados de columna", "Totales", "Columna específica", "Elementos de celda", "Icono de URL", "Tamaño de la imagen", "Minigráficos", "Accesibilidad"],
  matrix: [PRE, "Presentación", "Cuadrícula", "Filas en blanco", "Valores", "Encabezados de columna", "Encabezados de fila", "Subtotales de columnas", "Subtotales de fila", "Total general de columna", "Total general de fila", "Columna específica", "Elementos de celda", "Icono de URL", "Tamaño de la imagen", "Minigráficos"],
  slicer: [PRE, "Configuración de la segmentación", "Encabezado de segmentación", "Valores", "Icono de selección"],
  // Mapa de burbujas medido en Desktop 2.160 (notes/41 §B): Configuración del mapa, Leyenda, Burbujas, Etiquetas de categoría.
  azuremap: [PRE, "Configuración del mapa", "Leyenda", "Burbujas", "Etiquetas de categoría"],
  filledmap: [PRE, "Configuración del mapa", "Leyenda", "Colores"],
};
for (const [t, exp] of Object.entries(EXPECT)) {
  await mk(t); await settle(500);
  // el panel se pinta de forma asincrona: espera por condicion a que coincida (hasta 15 s); si no coincide, la comprobacion falla con las cabeceras reales
  let hs = await heads();
  for (let i = 0; i < 50 && !same(hs, exp); i++) { await settle(300); hs = await heads(); }
  check(same(hs, exp), `Objeto visual (${t}) orden medido: ` + hs.join(", "));
  check((await p.locator("#vizpane .fmt .fhead.open").count()) === 0, `${t}: secciones plegadas por defecto`);
}
// Marcadores y Líneas comparten datos (fmt.lines) pero se abren por separado
await mk("line"); await settle(400);
await p.click('#vizpane .fhead[data-sec="markers"]'); await settle(200);
check((await p.locator('#vizpane .fhead.open[data-sec="markers"]').count()) === 1 && (await p.locator('#vizpane .fhead.open[data-sec="lines"]').count()) === 0, "Marcadores se abre sin abrir Líneas");
await p.selectOption('#vizpane [data-fmt="lines.markers"]', "on"); await settle(300);
check((await p.evaluate((id) => visual(id).format.lines.markers, cur)) === "on", "Marcadores escribe lines.markers");
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`
${pass} passed, ${fail} failed`);
await b.close();
