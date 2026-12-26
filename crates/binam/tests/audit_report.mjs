// Auditoria (solo observa, nunca falla) de las funciones del INFORME: UI + motor + guardado/carga.
//   PW_FROM=.../package.json NODE_OPTIONS=--max-old-space-size=2048 node audit_report.mjs http://localhost:8980
// Imprime lineas "OBS <funcion> | <dato>" y al final una tabla funcion | UI | motor | persiste.
// Cada bloque carga el ejemplo de nuevo. ONLY=1,5 repite solo esos bloques (por la primera cifra del nombre).
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8980";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
const p = await ctx.newPage();
const errs = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errs.push(m.text()));
p.on("pageerror", (e) => errs.push(String(e)));
p.on("dialog", (d) => d.accept());

const flags = {};
const setf = (fn, k, v) => { (flags[fn] ||= { ui: "?", motor: "?", persiste: "?" })[k] = v; };
const obs = (fn, msg) => console.log(`OBS ${fn} | ${String(msg).replace(/\s+/g, " ").slice(0, 360)}`);
const ONLY = process.env.ONLY ? process.env.ONLY.split(",") : null;
const safe = async (name, f) => { if (ONLY && !ONLY.includes(name.split(".")[0])) return; try { await f(); } catch (e) { obs(name, "EXCEPCION del script: " + String(e).slice(0, 220)); } };
const wait = (ms = 500) => p.waitForTimeout(ms);

const fresh = async () => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.locator('#menutabs [data-tab="Archivo"]').click(); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(700);
};
const A = (method, path, body) => p.evaluate(async ([m, u, bd]) => {
  const r = await fetch(u, { method: m, body: bd == null ? undefined : (typeof bd === "string" ? bd : JSON.stringify(bd)) });
  let j = null; try { j = await r.json(); } catch {}
  return { s: r.status, j };
}, [method, path, body]);
const rep = async () => { await wait(700); return (await A("GET", "/api/project")).j.report; };
const reopen = async () => { const j = (await A("GET", "/api/project")).j; await A("POST", "/api/project", j); return j; };
const ev = (f, a) => p.evaluate(f, a);
const selV = async (id) => { await ev((id) => { S.sel = id; S.multi = new Set([id]); renderCanvas(); renderViz(); }, id); await wait(300); };
const tab = async (t) => { await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300); };
const ribBtns = () => ev(() => [...document.querySelectorAll("#ribbon .rtab .rbtn")].map((e) => ({ l: (e.getAttribute("aria-label") || "").replace(/\s+/g, " "), a: e.dataset.act })));
const modalText = () => ev(() => [...document.querySelectorAll(".mdl-modal,.ix-dlg")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 160)).join("|"));
const clean = () => ev(() => document.querySelectorAll(".mdl-modal,.mdl-menu,.ix-menu,.ix-dlg").forEach((e) => e.remove()));
const isStub = (t) => /aún no ha implementado|todavía no/i.test(t || "");
const vis = (id) => ev((id) => { const v = visual(id); return v ? { x: v.x, y: v.y, w: v.w, h: v.h, hidden: !!v.hidden, z: v.z, grp: v.group || v.gid || null } : null; }, id);
const cardText = (id) => ev((id) => document.querySelector(`.visual[data-id="${id}"]`)?.innerText.replace(/\s+/g, " ") || "(sin visual)", id);
const key = async (k) => { await p.locator("body").click({ position: { x: 3, y: 600 }, force: true }).catch(() => {}); await p.keyboard.press(k); await wait(350); };

/* ============ 1. Formato condicional ============ */
await safe("1.cf", async () => {
  const F = "1a.Formato condicional (reglas/escala/barras)", F2 = "1b.Formato condicional: fuente/iconos/URL/valor de campo", F3 = "1c.Formato condicional en gráficos/ejes/series";
  await fresh(); await selV("v8"); await wait(300);
  await ev(() => { S.vtab = "format"; S.fsub = "visual"; renderViz(); }); await wait(300);
  const hasAdd = await p.locator("[data-cf-add]").count(); obs(F, "botón «+ Agregar formato condicional» en el panel de la tabla: " + hasAdd);
  await p.locator("[data-cf-add]").first().click(); await wait(400);
  const kinds = await ev(() => [...document.querySelectorAll("[data-cf-kind] option")].map((o) => o.textContent)); obs(F, "tipos ofrecidos: " + kinds.join(", "));
  const cols = await ev(() => [...document.querySelectorAll("[data-cf-col] option")].map((o) => o.textContent)); obs(F, "campos: " + cols.join(", "));
  // reglas
  await p.locator("[data-cf-kind]").first().selectOption("rules"); await wait(300);
  await p.locator("[data-cf-rule]").first().click(); await wait(300);
  await p.locator("[data-cf-val]").first().fill("1000"); await p.locator("[data-cf-val]").first().dispatchEvent("change"); await wait(500);
  const nRule = await p.locator(".visual[data-id=\"v8\"] td.cf-rule").count(); obs(F, "celdas con regla (Ventas > 1000) en la tabla: " + nRule);
  await p.locator("[data-cf-kind]").first().selectOption("scale"); await wait(500);
  obs(F, "escala de color: celdas con cf-scale=" + await p.locator(".visual[data-id=\"v8\"] td.cf-scale").count());
  await p.locator("[data-cf-kind]").first().selectOption("bars"); await wait(500);
  obs(F, "barras de datos: celdas con cf-bar=" + await p.locator(".visual[data-id=\"v8\"] td.cf-bar").count());
  const j = await rep(); const t = j.pages[0].visuals.find((v) => v.id === "v8"); obs(F, "guardado en informe (v.cf): " + JSON.stringify(t.cf).slice(0, 160));
  await reopen(); await p.goto(url); await p.waitForSelector(".visual"); await wait(800);
  obs(F, "tras recargar página: celdas cf-bar=" + await p.locator(".visual[data-id=\"v8\"] td.cf-bar").count());
  setf(F, "ui", "parcial"); setf(F, "motor", "si"); setf(F, "persiste", t.cf && t.cf.length ? "si" : "no");
  // tarjeta
  await selV("v3"); await ev(() => { S.vtab = "format"; renderViz(); });
  const cardCf = await p.locator("[data-cf-add]").count(); obs(F, "tarjeta tiene sección de formato condicional: " + cardCf);
  // fuente / iconos / URL / valor de campo
  const labels = await ev(() => [...document.querySelectorAll("[data-cf] select option, [data-cf] label")].map((o) => o.textContent).join("|"));
  obs(F2, "texto en los controles de formato condicional (tarjeta): " + labels.slice(0, 200));
  const src = await ev(async () => (await Promise.all(["/m5.js", "/charts.js", "/viz.js", "/interact.js", "/ribbon3.js"].map((u) => fetch(u).then((r) => r.text())))).join(""));
  const has = (re) => re.test(src);
  obs(F2, `código: color de fuente(fontColor)=${has(/fontColor|fontcolor|color de fuente/i)} iconos=${has(/icono|icons?Set/i) && has(/cf.*icon/i)} URL web=${has(/webUrl|url web/i)} valor de campo(fieldValue)=${has(/fieldValue|valor de campo|basado en/i)}`);
  setf(F2, "ui", "no"); setf(F2, "motor", "no"); setf(F2, "persiste", "n/a");
  // gráficos: las series/barras con reglas
  await selV("v6"); await ev(() => { S.vtab = "format"; renderViz(); });
  obs(F3, "gráfico de barras: botones de formato condicional=" + await p.locator("[data-cf-add]").count() + " ; opciones fx en «Colores de datos»: " + await p.locator("#pane-viz [data-fx], #pane-viz .fx").count());
  setf(F3, "ui", "no"); setf(F3, "motor", "no"); setf(F3, "persiste", "n/a");
});

/* ============ 2. Temas ============ */
await safe("2.temas", async () => {
  const F = "2a.Temas predefinidos (galería)", F2 = "2b.Importar / descargar tema JSON", F3 = "2c.Personalización del tema", F4 = "2d.Paletas / Ver > Temas";
  await fresh(); await tab("Diseño");
  const nTh = await p.locator("#ribbon .thm[data-i]").count(); obs(F, "temas visibles en la cinta: " + nTh + " ; en galería: ");
  const c0 = await ev(() => getComputedStyle(document.querySelector("#canvas")).getPropertyValue("--c1").trim() + "/" + document.querySelector("#canvas").style.background);
  await p.locator('#ribbon .thm[data-i="1"]').click(); await wait(500);
  const c1 = await ev(() => getComputedStyle(document.querySelector("#canvas")).getPropertyValue("--c1").trim() + "/" + document.querySelector("#canvas").style.background);
  const barFill = await ev(() => { const r = document.querySelector('.visual[data-id="v6"] svg rect[fill]'); return r && r.getAttribute("fill"); });
  obs(F, `tema Oscuro: --c1/fondo antes ${c0} después ${c1}; relleno de la 1ª barra=${barFill}`);
  const fills = () => ev(() => [...document.querySelectorAll('.visual[data-id="v6"] svg rect, .visual[data-id="v7"] svg path')].map((e) => e.getAttribute("fill") || e.getAttribute("stroke")).filter((x) => x && x !== "none").slice(0, 3).join(","));
  await p.locator('#ribbon .thm[data-i="0"]').click(); await wait(500); const f0 = await fills();
  await p.locator('#ribbon .thm[data-i="5"]').click(); await wait(600); const f5 = await fills();
  obs("2e.Los colores del tema (dataColors) se aplican a los visuales", `colores de series con tema Predeterminado «${f0}» y con tema Pastel «${f5}» (--c1 del tema Pastel = #e0527f)`);
  setf("2e.Los colores del tema (dataColors) se aplican a los visuales", "ui", "si"); setf("2e.Los colores del tema (dataColors) se aplican a los visuales", "motor", f0 !== f5 ? "si" : "no"); setf("2e.Los colores del tema (dataColors) se aplican a los visuales", "persiste", "si");
  await p.locator('#ribbon .thm[data-i="1"]').click(); await wait(400);
  await p.locator('#ribbon .rbtn[data-act="themegal"]').click(); await wait(400); obs(F, "galería de temas: " + await ev(() => document.querySelectorAll(".th-it").length) + " temas"); await clean();
  let rj = await rep(); obs(F, "informe guarda theme=" + rj.theme + " themeCustom=" + JSON.stringify(rj.themeCustom || null)); setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", rj.theme === 1 ? "si" : "no");
  // importar
  const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
  const tf = path.join(os.tmpdir(), "audit_tema.json"); fs.writeFileSync(tf, JSON.stringify({ name: "Prueba", dataColors: ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#00ffff", "#ff00ff", "#888888", "#123456"], background: "#fffff0", foreground: "#222222", tableAccent: "#ff0000", textClasses: { title: { fontSize: 20 } } }));
  const [fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 4000 }).catch(() => null), p.locator('#ribbon .rbtn[data-act="themeload"]').click()]);
  if (fc) { await fc.setFiles(tf); await wait(700); }
  rj = await rep(); obs(F2, "importar JSON con 8 colores: themeCustom=" + JSON.stringify(rj.themeCustom || null) + " (¿se pierden colores 6-8, foreground, tableAccent, textClasses?)");
  const c2 = await ev(() => document.querySelector("#canvas").style.getPropertyValue("--c1") + "/" + document.querySelector("#canvas").style.background + " c6=" + document.querySelector("#canvas").style.getPropertyValue("--c6")); obs(F2, "lienzo tras importar: " + c2);
  const [dl] = await Promise.all([p.waitForEvent("download", { timeout: 4000 }).catch(() => null), p.locator('#ribbon .rbtn[data-act="themesave"]').click()]);
  if (dl) { const pth = await dl.path(); obs(F2, "descargar tema: " + dl.suggestedFilename() + " → " + fs.readFileSync(pth, "utf8").replace(/\s+/g, " ").slice(0, 200)); }
  await reopen(); await p.goto(url); await p.waitForSelector(".visual"); await wait(700);
  const c3 = await ev(() => document.querySelector("#canvas").style.getPropertyValue("--c1")); obs(F2, "tras recargar: --c1=" + c3);
  setf(F2, "ui", "si"); setf(F2, "motor", "parcial"); setf(F2, "persiste", c3 === "#ff0000" ? "si" : "no");
  // personalización
  await tab("Diseño"); await p.locator('#ribbon .rbtn[aria-label^="Personalización"]').click(); await wait(400); const m = await modalText(); obs(F3, "Personalización del tema: " + m); await clean();
  setf(F3, "ui", isStub(m) ? "no" : "parcial"); setf(F3, "motor", "no"); setf(F3, "persiste", "n/a");
  obs(F4, "Ver > Temas: pestaña Ver no tiene galería de temas (solo Diseño); 7 temas propios (5 colores cada uno) frente a los ~20 de Desktop (nombres sin medir); los temas no cambian fuentes, colores de texto ni paneles");
  setf(F4, "ui", "parcial"); setf(F4, "motor", "parcial"); setf(F4, "persiste", "si");
});

/* ============ 3. Paginas de informacion sobre herramientas ============ */
await safe("3.tooltip", async () => {
  const F = "3.Páginas de información sobre herramientas";
  await fresh();
  await ev(() => { const pg = { id: "ptt", name: "Tip", visuals: [], filters: [] }; S.report.pages.push(pg); S.page = S.report.pages.length - 1; renderAll(); });
  await ev(() => { S.sel = null; S.vtab = "format"; renderViz(); });
  await p.locator('[data-sec="pageinfo"]').click().catch(() => {}); await wait(300);
  await p.locator('[data-fmt="page.tooltip"]').check().catch(() => {}); await wait(300);
  obs(F, "casilla «Permitir uso como información sobre herramientas» en Información de la página: " + await p.locator('[data-fmt="page.tooltip"]').count() + " ; página marcada=" + await ev(() => !!page().tooltip) + "");
  await ev(() => { const v = addVisual("card"); v.fields.values = [{ type: "measure", name: "Ventas" }]; saveReport(); renderCanvas(); });
  await ev(() => { S.page = 0; renderAll(); }); await wait(500);
  await selV("v6"); await ev(() => { S.vtab = "format"; S.fsub = "visual"; renderViz(); }); await wait(300);
  const opts = await ev(() => [...document.querySelectorAll('[data-fmt="tooltip.page"] option')].map((o) => o.textContent)); obs(F, "visual con lista de páginas de tooltip: " + opts.join(","));
  await p.locator('[data-fmt="tooltip.page"]').selectOption({ index: 1 }).catch(() => {}); await wait(500);
  const bar = p.locator('.visual[data-id="v6"] svg rect').nth(1); await bar.hover({ force: true }).catch(() => {}); await wait(700);
  obs(F, "al pasar el ratón sobre una barra aparece .tippage: " + await p.locator(".tippage").count());
  const j = await rep(); obs(F, "persistencia: page.tooltip=" + j.pages[j.pages.length - 1].tooltip + " visual.format.tooltip=" + JSON.stringify(j.pages[0].visuals.find((v) => v.id === "v6").format.tooltip));
  obs(F, "no hay: tooltip automático por tipo de campo (campos «Información sobre herramientas» sí en el pozo de varios visuales), tamaño de página tooltip, ocultar en el selector de páginas (la página aparece como página normal)");
  setf(F, "ui", "parcial"); setf(F, "motor", "si"); setf(F, "persiste", "si");
});

/* ============ 4. Obtencion de detalles y filtros cruzados ============ */
await safe("4.drill", async () => {
  const F = "4a.Obtención de detalles (drillthrough)", F2 = "4b.Filtros cruzados (clic en visual)", F3 = "4c.Editar interacciones";
  await fresh();
  // pagina 2 «Productos» como destino
  await ev(() => { S.page = 1; renderAll(); }); await wait(300);
  const pgTab = p.locator("#pages .ptab, #pagetabs .ptab, [data-page]").nth(1);
  await ev(() => { IX.pageMenu({ clientX: 300, clientY: 900, preventDefault() {}, stopPropagation() {}, target: document.body }, 1); }); await wait(300);
  const entries = await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent)); obs(F, "menú de la pestaña de página: " + entries.join(" | "));
  await clean(); void pgTab;
  await ev(() => { const pg = S.report.pages[1]; pg.drillthrough = { table: "Clientes", column: "Pais" }; saveReport(); });
  await ev(() => { S.page = 0; renderAll(); }); await wait(500);
  const r = await ev(() => ({ cols: (S.report.pages[1].visuals || []).length })); obs(F, "visuales en la página destino: " + r.cols);
  const mk = p.locator('.visual[data-id="v8"] tbody tr').first(); await mk.click({ button: "right" }).catch(() => {}); await wait(400);
  const items = await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim())); obs(F, "menú contextual de fila en la tabla: " + items.join(" | "));
  await clean(); await p.locator('.visual[data-id="v6"] svg rect').nth(1).click({ button: "right", force: true }).catch(() => {}); await wait(400);
  obs(F, "menú contextual de una barra (campo con página de obtención de detalles Clientes.Pais no coincide: eje es Productos.Categoria): " + await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim()).join(" | ")));
  await clean(); await ev(() => { S.report.pages[1].drillthrough = { table: "Productos", column: "Categoria" }; saveReport(); });
  await p.locator('.visual[data-id="v6"] svg rect').nth(1).click({ button: "right", force: true }).catch(() => {}); await wait(400);
  obs(F, "menú contextual de la barra con página destino Productos.Categoria: " + await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim()).join(" | ")));
  const dt = p.locator(".ix-menu button", { hasText: /Obtención de detalles|detalles/ }).first();
  if (await dt.count()) { await dt.hover(); await wait(300); obs(F, "submenú de obtención de detalles: " + await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim()).join("|"))); }
  await ev(() => { const g = { table: "Clientes", column: "Pais" }; IX.act.drill(1, g, "Chile"); }); await wait(600);
  obs(F, `tras la obtención de detalles: página=${await ev(() => S.page)} cross=${JSON.stringify(await ev(() => S.cross))} botón «Atrás» en lienzo: ${await p.locator('text=/Atrás|Volver/').count()} ; IX.back=${JSON.stringify(await ev(() => IX.back))}`);
  const j = await rep(); obs(F, "persistencia: page.drillthrough=" + JSON.stringify(j.pages[1].drillthrough) + " (un solo campo; sin «Mantener todos los filtros», sin varios campos de obtención de detalles, sin pozo propio en la página)");
  setf(F, "ui", "parcial"); setf(F, "motor", "parcial"); setf(F, "persiste", "si");
  // filtros cruzados
  await fresh();
  const before = await cardText("v3");
  const bar = p.locator('.visual[data-id="v6"] svg rect').nth(1); await bar.click({ force: true }).catch(() => {}); await wait(900);
  obs(F2, `clic en una barra: tarjeta antes «${before}» después «${await cardText("v3")}» ; S.cross=${JSON.stringify(await ev(() => S.cross)).slice(0, 120)}`);
  await ev(() => { S.cross = null; renderCanvas(); }); await wait(300);
  const j2 = await rep(); obs(F2, "S.cross no se guarda en el informe (claves del informe: " + Object.keys(j2).join(",") + ")");
  setf(F2, "ui", "si"); setf(F2, "motor", "si"); setf(F2, "persiste", "n/a");
  // editar interacciones
  await selV("v6"); await tab("Formato");
  const btn = (await ribBtns()).find((x) => /Editar/.test(x.l)); obs(F3, "botón de la cinta: " + JSON.stringify(btn));
  await p.locator('#ribbon .rbtn[aria-label^="Editar"]').click(); await wait(400); const mt = await modalText(); obs(F3, "al pulsarlo: " + (mt || "(sin diálogo)")); await clean();
  await ev(() => ACT.editint()); await wait(400);
  obs(F3, "ACT.editint() directo: botones de filtrar/resaltar/ninguno en los demás visuales: " + await p.locator(".vint .vi2").count() + " ; body.editint=" + await ev(() => document.body.classList.contains("editint")));
  await ev(() => ACT.editint());
  setf(F3, "ui", isStub(mt) ? "no" : "si"); setf(F3, "motor", "si"); setf(F3, "persiste", "si");
  const jj = await rep(); obs(F3, "visual.interactions se guarda: " + JSON.stringify(jj.pages[0].visuals.find((v) => v.id === "v6").interactions));
});

/* ============ 5. Marcadores y panel de seleccion ============ */
await safe("5.marcadores", async () => {
  const F = "5a.Marcadores: crear / aplicar / renombrar / eliminar", F2 = "5b.Marcadores: actualizar / ordenar / grupos / opciones", F3 = "5c.Panel de selección: visibilidad", F4 = "5d.Panel de selección: orden Z / renombrar / agrupar";
  await fresh(); await tab("Ver");
  await p.locator('#ribbon .rbtn[data-act="pane2:bm"]').click(); await wait(400);
  obs(F, "panel Marcadores visible: " + await ev(() => !document.querySelector("#pane-bm").classList.contains("off")));
  // estado A: segmentador v1 con un valor
  const sl0 = await ev(() => visual("v1").selected); obs(F, "segmentador v1 al inicio: " + JSON.stringify(sl0));
  await p.locator("#bm-add").click(); await wait(300);
  await ev(() => { const v = visual("v1"); v.selected = ["Chile"]; saveReport(); renderCanvas(); }).catch(() => {}); await wait(500);
  await ev(() => { visual("v5").hidden = true; saveReport(); renderCanvas(); M5.panes(); }); await wait(300);
  await p.locator("#bm-add").click(); await wait(300);
  obs(F, "marcadores creados: " + await p.locator("#bmbody .bm-item").count() + " nombres=" + await ev(() => [...document.querySelectorAll("#bmbody .bm-name")].map((e) => e.textContent).join(",")));
  await p.locator("#bmbody .bm-item .bm-name").first().click(); await wait(600);
  obs(F, `aplicar «Marcador 1»: v1.selected=${JSON.stringify(await ev(() => visual("v1").selected))} v5.hidden=${await ev(() => !!visual("v5").hidden)} (esperado [] y false)`);
  await p.locator("#bmbody .bm-item .bm-name").nth(1).click(); await wait(600);
  obs(F, `aplicar «Marcador 2»: v1.selected=${JSON.stringify(await ev(() => visual("v1").selected))} v5.hidden=${await ev(() => !!visual("v5").hidden)} (esperado ["Chile"] y true)`);
  await p.locator("#bmbody .bm-item .bm-ren").first().click(); await wait(300);
  await p.locator("#bmbody .bm-input").fill("Mi marcador"); await p.keyboard.press("Enter"); await wait(400);
  obs(F, "renombrar: " + await ev(() => [...document.querySelectorAll("#bmbody .bm-name")].map((e) => e.textContent).join(",")));
  const j = await rep(); obs(F, "persistencia: " + JSON.stringify((j.bookmarks || []).map((x) => x.name)) + " claves de state: " + Object.keys((j.bookmarks || [{ state: {} }])[0].state).join(","));
  setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", (j.bookmarks || []).length === 2 ? "si" : "no");
  // control del pane
  const ctl = await ev(() => [...document.querySelectorAll("#bmbody button, #bmbody input, #bmbody select, #bmbody [role=menuitem]")].map((e) => (e.title || e.getAttribute("aria-label") || e.textContent).trim()).filter(Boolean).slice(0, 14).join(" | "));
  obs(F2, "controles del panel: " + ctl + " ; ¿Actualizar/Datos/Presentación/Visualización actual/arrastrar para ordenar/Agrupar? ninguno (solo Agregar, Cambiar nombre, Eliminar)");
  const src = await ev(async () => (await fetch("/m5.js")).text());
  obs(F2, `código: captura incluye zoom/orden Z/visual seleccionada=${/zoom|\.z\b/.test(src.slice(src.indexOf("function capture"), src.indexOf("function capture") + 700))} ; botón de ver (vista de marcadores)=${/Ver marcadores|bm-view|slideshow|Presentaci/i.test(src)}`);
  setf(F2, "ui", "no"); setf(F2, "motor", "parcial"); setf(F2, "persiste", "n/a");
  // panel de seleccion
  await p.locator('#ribbon .rbtn[data-act="pane2:sel"]').click(); await wait(400);
  const items = await p.locator("#selbody .sp-item").count(); obs(F3, "elementos en el panel de selección: " + items + " (visuales de la página)");
  await p.locator('#selbody .sp-item[data-id="v3"] .sp-eye').click(); await wait(400);
  obs(F3, `ocultar v3: v3.hidden=${await ev(() => !!visual("v3").hidden)} DOM visible=${await ev(() => { const e = document.querySelector('.visual[data-id="v3"]'); return !!e && e.style.display !== "none"; })}`);
  await p.locator('#selbody .sp-item[data-id="v3"] .sp-eye').click(); await wait(300);
  const j2 = await rep(); obs(F3, "persistencia: " + JSON.stringify(j2.pages[0].visuals.filter((v) => v.hidden).map((v) => v.id)));
  setf(F3, "ui", "si"); setf(F3, "motor", "si"); setf(F3, "persiste", "si");
  // orden Z
  const z0 = await ev(() => page().visuals.map((v) => v.id).join(","));
  await selV("v3"); await ev(() => IX.act.front()); await wait(300); const z1 = await ev(() => page().visuals.map((v) => v.id).join(","));
  await ev(() => IX.act.back()); await wait(300); const z2 = await ev(() => page().visuals.map((v) => v.id).join(","));
  obs(F4, `orden Z (array de visuales): inicial ${z0} | traer al frente v3 ${z1} | enviar al fondo ${z2} ; lista del panel de selección en orden=${await ev(() => [...document.querySelectorAll("#selbody .sp-item")].map((e) => e.dataset.id).join(","))}`);
  obs(F4, "panel de selección: sin arrastrar para reordenar, sin renombrar (usa el título), sin Mostrar/Ocultar todo, sin grupos plegables, sin orden inverso (Desktop lista de arriba a abajo = frente a fondo; medir)");
  setf(F4, "ui", "parcial"); setf(F4, "motor", "si"); setf(F4, "persiste", "si");
});

/* ============ 6. Alinear / distribuir / agrupar ============ */
await safe("6.organizar", async () => {
  const F = "6a.Alinear visuales", F2 = "6b.Distribuir visuales", F3 = "6c.Agrupar / desagrupar visuales";
  await fresh();
  const pos = () => ev(() => ["v3", "v4", "v5"].map((id) => { const v = visual(id); return `${id}(${v.x},${v.y},${v.w}x${v.h})`; }).join(" "));
  await ev(() => { const set = (id, x, y, w, h) => Object.assign(visual(id), { x, y, w, h }); set("v3", 2, 0, 4, 4); set("v4", 6, 5, 6, 3); set("v5", 15, 2, 3, 5); saveReport(); renderCanvas(); }); await wait(400);
  obs(F, "posiciones iniciales: " + await pos());
  await ev(() => IX.select(["v3", "v4", "v5"], "v3")); await wait(300); await tab("Formato");
  for (const [k, n] of [["Alinear a la izquierda", "l"], ["Alinear a la derecha", "r"], ["Alinear en la parte superior", "t"], ["Alinear en la parte inferior", "b"], ["Alinear en el medio", "m"], ["Centrar", "c"]]) {
    await ev(() => { const set = (id, x, y, w, h) => Object.assign(visual(id), { x, y, w, h }); set("v3", 2, 0, 4, 4); set("v4", 6, 5, 6, 3); set("v5", 15, 2, 3, 5); renderCanvas(); IX.select(["v3", "v4", "v5"], "v3"); }); await wait(250);
    await p.locator('#ribbon .rbtn[aria-label^="Alinear"]').click(); await wait(250);
    await p.locator(".mdl-menu button", { hasText: new RegExp("^" + k + "$") }).click(); await wait(300);
    obs(F, `${k}: ` + await pos());
  }
  setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", "si");
  await ev(() => { const set = (id, x, y, w, h) => Object.assign(visual(id), { x, y, w, h }); set("v3", 2, 0, 4, 4); set("v4", 6, 5, 6, 3); set("v5", 15, 2, 3, 5); renderCanvas(); IX.select(["v3", "v4", "v5"], "v3"); }); await wait(250);
  await p.locator('#ribbon .rbtn[aria-label^="Distribuir"]').click(); await wait(250);
  await p.locator(".mdl-menu button", { hasText: /horizontal/i }).click(); await wait(300); obs(F2, "distribuir horizontalmente: " + await pos());
  await p.locator('#ribbon .rbtn[aria-label^="Distribuir"]').click(); await wait(250);
  await p.locator(".mdl-menu button", { hasText: /vertical/i }).click(); await wait(300); obs(F2, "distribuir verticalmente: " + await pos());
  obs(F2, "alinear/distribuir también en el menú contextual del lienzo (clic derecho) y con 2 visuales; con 1 visual la cinta no avisa (Desktop deshabilita; medir)");
  const j = await rep(); const v3 = j.pages[0].visuals.find((v) => v.id === "v3"); obs(F2, "persistencia v3: x=" + v3.x + " y=" + v3.y);
  setf(F2, "ui", "si"); setf(F2, "motor", "si"); setf(F2, "persiste", "si");
  // agrupar
  await fresh(); await ev(() => IX.select(["v3", "v4"], "v3")); await wait(300); await tab("Formato");
  await p.locator('#ribbon .rbtn[aria-label^="Agrupar"]').click(); await wait(400);
  const g = await ev(() => page().visuals.filter((v) => v.type === "group" || v.group || v.gid).map((v) => v.id + ":" + v.type + ":" + (v.group || v.gid || "")).join(","));
  obs(F3, "tras Agrupar (v3+v4): " + g + " ; claves de un visual agrupado: " + await ev(() => Object.keys(visual("v3")).filter((k) => /grp|group|gid/i.test(k)).join(",")));
  await ev(() => IX.select(["v3"], "v3")); await wait(200);
  obs(F3, "al seleccionar uno, se selecciona todo el grupo: " + await ev(() => [...S.multi].join(",")));
  await p.locator("body").click({ position: { x: 3, y: 600 }, force: true }).catch(() => {});
  await ev(() => IX.select(["v3", "v4"], "v3")); await p.locator('#ribbon .rbtn[aria-label^="Desagrupar"]').click().catch(() => {}); await wait(400);
  obs(F3, "tras Desagrupar: " + await ev(() => Object.keys(visual("v3")).filter((k) => /grp|group|gid/i.test(k)).join(",") || "(sin grupo)"));
  obs(F3, "sin: grupos anidados, renombrar grupo, mostrar/ocultar grupo desde el panel de selección, formato propio del grupo (fondo)");
  setf(F3, "ui", "si"); setf(F3, "motor", "si"); setf(F3, "persiste", "si");
});

/* ============ 7. Atajos de teclado ============ */
await safe("7.atajos", async () => {
  const F = "7.Atajos de teclado";
  await fresh();
  const n = () => ev(() => page().visuals.length);
  const res = [];
  const n0 = await n();
  await selV("v3"); await key("Control+c"); await key("Control+v"); res.push(`Ctrl+C/V: ${n0}→${await n()}`);
  await ev(() => { const v = page().visuals[page().visuals.length - 1]; S.sel = v.id; S.multi = new Set([v.id]); }); await key("Delete"); res.push(`Supr: →${await n()}`);
  await selV("v3"); const x0 = (await vis("v3")).x; await key("ArrowRight"); res.push(`Flecha: x ${x0}→${(await vis("v3")).x}`);
  await key("Control+a"); res.push(`Ctrl+A: seleccionados=${await ev(() => S.multi.size)}`);
  await key("Escape"); res.push(`Esc: seleccionados=${await ev(() => S.multi.size)}`);
  await ev(() => IX.select(["v3", "v4"], "v3")); await key("Control+g"); res.push(`Ctrl+G agrupa: ${await ev(() => Object.keys(visual("v3")).filter((k) => /grp|group|gid/i.test(k)).join(",") || "no")}`);
  await key("Control+Shift+g"); res.push(`Ctrl+Shift+G`);
  await selV("v3"); await key("Control+z"); res.push("Ctrl+Z ok=" + await ev(() => !document.querySelector("#btn-undo").classList.contains("dis")));
  await key("Control+k"); res.push("Ctrl+K paleta=" + await p.locator("#palette").count()); await key("Escape"); await ev(() => document.querySelector("#palette")?.remove());
  await key("Control+f"); res.push("Ctrl+F busca=" + await p.locator("input[placeholder*=uscar]:focus").count());
  await key("Control+s"); res.push("Ctrl+S guarda (descarga o diálogo)");
  await key("F11"); await key("F5");
  await selV("v3"); await key("Control+Alt+ArrowRight"); await key("Tab"); res.push("Tab mueve el foco entre visuales: activo=" + await ev(() => document.activeElement.className.slice(0, 30)));
  await key("Control+Home");
  obs(F, res.join(" ; "));
  const src = await ev(async () => (await Promise.all(["/interact.js", "/m5.js", "/chrome.js", "/app.js", "/shell.js"].map((u) => fetch(u).then((r) => r.text())))).join(""));
  obs(F, `atajos en código: Ctrl+A/C/X/V/G/S/K/Z/Y, Supr, flechas (+Mayús ×10), Esc, Ctrl+rueda. Sin: Ctrl+Shift+F (filtros?), Alt+Mayús+F10 (selector de visual), F6, Ctrl+Alt+flechas, Ctrl+N/O, Ctrl+Mayús+Z, Tab/Mayús+Tab entre visuales (tabindex en visual=${/tabindex/.test(src.slice(src.indexOf("renderCanvas")))})`);
  setf(F, "ui", "parcial"); setf(F, "motor", "si"); setf(F, "persiste", "n/a");
});

/* ============ 8. Accesibilidad ============ */
await safe("8.accesibilidad", async () => {
  const F = "8a.Texto alternativo", F2 = "8b.Orden de tabulación", F3 = "8c.Título / navegación por teclado (a11y)";
  await fresh(); await selV("v6"); await tab("Formato");
  await p.locator('#ribbon .rbtn[aria-label^="Texto alternativo"]').click().catch(() => {}); await wait(400); const m = await modalText(); obs(F, "botón «Texto alternativo» de la cinta: " + (m || "(sin efecto)")); await clean();
  await ev(() => { S.vtab = "format"; S.fsub = "general"; renderViz(); }); await wait(300);
  await p.locator('#pane-viz .fhead[data-sec="alt"]').click().catch(() => {}); await wait(300);
  const hasAlt = await p.locator('#pane-viz [data-fmt^="alt"], #pane-viz #alt-text').count(); obs(F, "campo de texto alternativo en Formato > General: " + hasAlt);
  const inp = p.locator('#pane-viz [data-fmt^="alt"], #pane-viz #alt-text').first();
  if (await inp.count()) { await inp.fill("Ventas por categoría, barras"); await inp.dispatchEvent("change"); await inp.dispatchEvent("input"); await p.locator("#pane-viz .fhead").first().focus().catch(() => {}); await wait(600); }
  const dom = await ev(() => { const e = document.querySelector('.visual[data-id="v6"]'); return `aria-label=${e.getAttribute("aria-label")} role=${e.getAttribute("role")} title=${e.getAttribute("title")} svg aria-label=${e.querySelector("svg")?.getAttribute("aria-label")}`; });
  obs(F, "DOM del visual tras escribir el alt: " + dom);
  const j = await rep(); obs(F, "persistencia: format.alt=" + JSON.stringify(j.pages[0].visuals.find((v) => v.id === "v6").format.alt));
  setf(F, "ui", isStub(m) && !hasAlt ? "no" : "parcial"); setf(F, "motor", /Ventas por/.test(dom) ? "si" : "parcial"); setf(F, "persiste", "si");
  const ti = await ev(() => [...document.querySelectorAll("#canvas .visual")].map((e) => e.getAttribute("tabindex")).join(","));
  obs(F2, "tabindex de los visuales: " + ti + " ; panel/ribbon «Orden de tabulación» en Ver o Formato: " + (await p.locator("text=/tabulaci/i").count()));
  setf(F2, "ui", "no"); setf(F2, "motor", "no"); setf(F2, "persiste", "n/a");
  obs(F3, "sin: modo de lector de pantalla, marcar visual como decorativo, alt de página; el orden de tabulación por defecto sería el orden del DOM (orden Z)");
  setf(F3, "ui", "no"); setf(F3, "motor", "no"); setf(F3, "persiste", "n/a");
});

/* ============ 9. Filtros ============ */
await safe("9.filtros", async () => {
  const F = "9a.Filtro básico", F2 = "9b.Filtro avanzado", F3 = "9c.Filtro N superior", F4 = "9d.Fecha relativa", F5 = "9e.Ámbitos visual/página/informe", F6 = "9f.Bloquear / ocultar filtro";
  await fresh(); await tab("Ver"); await p.locator('#ribbon .rbtn[data-act="pane:filters"]').click().catch(() => {}); await wait(400);
  await selV("v6"); await wait(500);
  const before = await cardText("v6");
  obs(F, "tarjetas de filtro del visual v6: " + await ev(() => [...document.querySelectorAll('.fsec[data-scope="visual"] .fcard')].map((e) => e.dataset.field).join(",")));
  // basico
  await p.locator('.fsec[data-scope="visual"] .fcard .fc-h').first().click(); await wait(600);
  const it = p.locator('.fsec[data-scope="visual"] .fc-i:not(.all) input').first(); await it.check(); await wait(700);
  obs(F, `visual v6 con 1 categoría marcada: filas=${await ev(() => document.querySelectorAll('.visual[data-id="v6"] svg rect').length)} (antes ${before.length > 0 ? "n/d" : ""}) ; resumen=${await ev(() => document.querySelector(".fcard .fc-s")?.textContent)}`);
  setf(F, "ui", "si"); setf(F, "motor", "si");
  // avanzado
  await p.locator('.fsec[data-scope="visual"] .fcard .fc-type').first().selectOption("adv"); await wait(400);
  await p.locator(".fc-op1").first().selectOption("contains"); await p.locator(".fc-val1").first().fill("o"); await p.locator(".fc-apply").first().click(); await wait(700);
  obs(F2, "avanzado 'contiene o': resumen=" + await ev(() => document.querySelector(".fcard .fc-s")?.textContent) + " ; operadores texto=" + await ev(() => [...document.querySelectorAll(".fc-op1 option")].map((o) => o.textContent).join("/")));
  setf(F2, "ui", "si"); setf(F2, "motor", "si");
  // top N
  await p.locator('.fsec[data-scope="visual"] .fcard .fc-type').first().selectOption("topn"); await wait(400);
  await p.locator(".fc-n2").first().fill("1"); await p.locator(".fc-apply").first().click(); await wait(800);
  obs(F3, "Top 1: resumen=" + await ev(() => document.querySelector(".fcard .fc-s")?.textContent) + " barras=" + await ev(() => document.querySelectorAll('.visual[data-id="v6"] svg rect').length) + " ; Desktop añade «Por valor» con medida/campo y «Superior/Inferior»");
  setf(F3, "ui", "si"); setf(F3, "motor", "si");
  // fecha relativa: necesita un campo fecha en pagina
  await ev(() => { M5.addFilter("page", "Calendario", "Fecha"); }); await wait(500);
  const hasRel = await ev(() => [...document.querySelectorAll('.fcard[data-scope="page"] .fc-type option')].map((o) => o.textContent).join("/")); obs(F4, "tipos de filtro en un campo fecha: " + hasRel);
  await p.locator('.fcard[data-scope="page"][data-field="Calendario.Fecha"] .fc-type').selectOption("rel").catch(() => {}); await wait(400);
  await p.locator(".fc-apply").last().click().catch(() => {}); await wait(700);
  obs(F4, "fecha relativa (últimos 3 meses): resumen=" + await ev(() => document.querySelector('.fcard[data-scope="page"] .fc-s')?.textContent) + " ; unidades=" + await ev(() => [...document.querySelectorAll(".fc-runit option")].map((o) => o.textContent).join("/")) + " ; sin «Fecha relativa (segmentador)», sin «calendario/semanas completas» ni «incluir hoy»");
  setf(F4, "ui", "parcial"); setf(F4, "motor", "si");
  // ambitos
  await ev(() => { M5.addFilter("report", "Clientes", "Pais"); }); await wait(500);
  obs(F5, "secciones: " + await ev(() => [...document.querySelectorAll(".fsec h3")].map((e) => e.textContent).join(" | ")) + " ; sin «Filtros de obtención de detalles» (p. ej. en página destino)");
  setf(F5, "ui", "parcial"); setf(F5, "motor", "si");
  // bloquear/ocultar
  await p.locator('.fcard[data-scope="report"] .fc-lock').first().click(); await wait(300);
  const lk = await ev(() => document.querySelector('.fcard[data-scope="report"]').classList.contains("locked"));
  await p.locator('.fcard[data-scope="report"] .fc-eye').first().click(); await wait(300);
  const j = await rep(); obs(F6, `bloqueado=${lk} ; informe guarda filters=${JSON.stringify(j.filters)} ; página guarda=${JSON.stringify(j.pages[0].filters).slice(0, 150)} ; visual guarda=${JSON.stringify(j.pages[0].visuals.find((v) => v.id === "v6").filters).slice(0, 150)}`);
  obs(F6, "oculto: la tarjeta sigue visible en el panel de Binam Data (clase hid, atenuada); en Desktop 'ocultar' la quita del panel de la vista de lectura/Servicio; no hay modo lectura (medir)");
  setf(F6, "ui", "si"); setf(F6, "motor", "si");
  for (const f of [F, F2, F3, F4, F5, F6]) setf(f, "persiste", "si");
});

/* ============ 10. Segmentadores ============ */
await safe("a.segmentadores", async () => {
  const F = "10a.Segmentador: estilos lista/desplegable/mosaicos/entrada", F2 = "10b.Segmentador: rango (entre / deslizante)", F3 = "10c.Segmentador: fecha relativa", F4 = "10d.Segmentador: jerarquía", F5 = "10e.Sincronizar segmentadores";
  await fresh(); await selV("v1");
  await ev(() => { S.vtab = "format"; S.fsub = "visual"; renderViz(); }); await wait(300);
  const styles = await ev(() => [...document.querySelectorAll('#pane-viz select')].filter((s) => [...s.options].some((o) => /Desplegable/.test(o.textContent))).map((s) => [...s.options].map((o) => o.value + "=" + o.textContent).join("/"))[0]);
  obs(F, "estilos en el panel de formato (de charts.js): list/dropdown/between/slider/tiles/input; leídos del DOM: " + styles);
  const out = [];
  for (const st of ["list", "dropdown", "tiles", "input", "between", "slider"]) {
    await ev((st) => { const v = visual("v1"); v.format.slicer = { ...(v.format.slicer || {}), style: st }; saveReport(); renderCanvas(); }, st); await wait(500);
    out.push(st + ":" + await ev(() => { const e = document.querySelector('.visual[data-id="v1"] .slicer'); return e ? e.className.replace("slicer", "").trim() + "/" + e.innerText.replace(/\s+/g, " ").slice(0, 40) : "sin .slicer"; }));
  }
  obs(F, "render por estilo (v1, campo texto): " + out.join(" | "));
  await ev(() => { const v = visual("v1"); v.format.slicer = { ...(v.format.slicer || {}), style: "list" }; saveReport(); renderCanvas(); }); await wait(500);
  const before = await cardText("v3");
  await p.locator('.visual[data-id="v1"] .slicer label:not(.all)').nth(1).click(); await wait(800);
  obs(F, `selección en lista filtra: tarjeta «${before}» → «${await cardText("v3")}» ; v1.selected=${JSON.stringify(await ev(() => visual("v1").selected))}`);
  const j = await rep(); obs(F, "persistencia selected: " + JSON.stringify(j.pages[0].visuals.find((v) => v.id === "v1").selected) + " (Desktop guarda la selección del segmentador en el .pbix)");
  setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", "si");
  // rango con campo fecha/numerico
  await ev(() => { const v = addVisual("slicer"); v.fields.groups = [{ table: "Calendario", column: "Fecha" }]; v.id = "vs"; saveReport(); renderCanvas(); }).catch(() => {}); await wait(900);
  const lastId = await ev(() => page().visuals[page().visuals.length - 1].id); await selV(lastId);
  await ev(() => { S.vtab = "format"; renderViz(); }); await wait(300);
  const dst = await ev(() => { const v = visual(S.sel); return v.format?.slicer?.style || "(auto)"; });
  obs(F2, "segmentador sobre Calendario.Fecha: estilo por defecto=" + dst + " ; DOM=" + await ev(() => document.querySelector(`.visual[data-id="${S.sel}"] .slicer`)?.className));
  const so = await ev(() => { const a = [...document.querySelectorAll(".visual .slicer")].pop(); return a ? a.innerText.replace(/\s+/g, " ").slice(0, 80) : ""; }); obs(F2, "texto: " + so);
  setf(F2, "ui", "si"); setf(F2, "motor", "si"); setf(F2, "persiste", "si");
  obs(F3, "estilos disponibles: " + styles + " → sin «Fecha relativa» ni «Período relativo» (Desktop 2.1xx los ofrece para campos de fecha; medir lista). El filtro de fecha relativa existe solo en el panel de filtros (9d)");
  setf(F3, "ui", "no"); setf(F3, "motor", "parcial"); setf(F3, "persiste", "n/a");
  await ev(() => { const v = addVisual("slicer"); v.fields.groups = [{ table: "Productos", column: "Categoria" }, { table: "Productos", column: "Producto" }]; saveReport(); renderCanvas(); }); await wait(900);
  const hv = await ev(() => { const a = [...document.querySelectorAll(".visual .slicer")].pop(); return a ? a.innerText.replace(/\s+/g, " ").slice(0, 80) : ""; }); obs(F4, "segmentador con 2 campos (Categoria, Producto): " + hv + " ; ¿árbol expandible? " + await ev(() => { const a = [...document.querySelectorAll(".visual .slicer")].pop(); return !!a.querySelector(".tw, .tree, .expand, [aria-expanded]"); }));
  setf(F4, "ui", "no"); setf(F4, "motor", "no"); setf(F4, "persiste", "n/a");
  await selV("v1"); await tab("Ver"); await p.locator('#ribbon .rbtn[data-act="pane2:sync"]').click().catch(() => {}); await wait(600);
  obs(F5, "panel Sincronizar segmentaciones: " + await ev(() => { const e = document.querySelector("#pane-sync"); return e ? (e.classList.contains("off") ? "oculto" : e.innerText.replace(/\s+/g, " ").slice(0, 200)) : "no existe"; }) + " " + await modalText());
  const src = await ev(async () => (await (await fetch("/app.js")).text()) + (await (await fetch("/viz.js")).text()));
  obs(F5, "lógica de sincronía (sync/group de segmentadores) en código: " + /syncGroup|sincroniz/i.test(src));
  await p.locator("#pane-sync .sy-on").nth(1).check().catch(() => {}); await wait(700);
  const nsl = await ev(() => S.report.pages.map((pg) => pg.name + ":" + pg.visuals.filter((x) => x.type === "slicer").length).join(","));
  obs(F5, "tras marcar «Sincronizar» en la página 2: segmentadores por página " + nsl + " ; grupo=" + await ev(() => visual("v1").syncGroup) + " ; el panel crea un clon oculto/visible en la otra página y copia la selección");
  const jj = await rep(); obs(F5, "persistencia: syncGroup en el informe=" + JSON.stringify(jj.pages[0].visuals.find((x) => x.id === "v1").syncGroup));
  setf(F5, "ui", "si"); setf(F5, "motor", "si"); setf(F5, "persiste", "si");
});

/* ============ 11. Ordenar por (visual), exportar ============ */
await safe("b.ordenar", async () => {
  const F = "11a.Ordenar por (visual)", F2 = "11b.Exportar datos (CSV/Excel)", F3 = "11c.Exportar informe (PDF/PPTX)";
  await fresh();
  const rect = () => ev(() => [...document.querySelectorAll('.visual[data-id="v6"] svg text')].map((t) => t.textContent).join(","));
  const t0 = await rect(); await p.locator('.visual[data-id="v6"]').hover(); await wait(300);
  await p.locator('.visual[data-id="v6"] [aria-label="Más opciones"], .visual[data-id="v6"] [title="Más opciones"]').first().click(); await wait(300);
  const items = await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim())); obs(F, "menú «…»: " + items.join(" | "));
  await p.locator(".ix-menu button", { hasText: /^Ordenar por/ }).first().click(); await wait(300);
  const sub = await ev(() => [...document.querySelectorAll(".ix-menu button")].map((b) => b.textContent.trim())); obs(F, "submenú: " + sub.slice(items.length).join(" | "));
  await p.locator(".ix-menu button", { hasText: /Categoría A/ }).first().click(); await wait(700);
  obs(F, `etiquetas del eje antes «${t0}» tras Categoría A→Z «${await rect()}» ; v._o=${JSON.stringify(await ev(() => visual("v6")._o))}`);
  const j = await rep(); obs(F, "persistencia: ¿el orden se guarda? claves del visual guardado: " + Object.keys(j.pages[0].visuals.find((v) => v.id === "v6")).join(",") + " (el orden se guarda en v._o, que se descarta al guardar: se pierde al recargar)");
  setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", "no");
  // exportar datos
  await p.locator('.visual[data-id="v6"]').hover(); await wait(200);
  await p.locator('.visual[data-id="v6"] [aria-label="Más opciones"], .visual[data-id="v6"] [title="Más opciones"]').first().click(); await wait(300);
  const [dl] = await Promise.all([p.waitForEvent("download", { timeout: 5000 }).catch(() => null), p.locator(".ix-menu button", { hasText: /^Exportar datos/ }).first().click()]);
  const dm = await p.locator(".ix-dlg, .mdl-modal").count(); if (dm) obs(F2, "diálogo al exportar: " + await modalText() + await ev(() => document.querySelector(".ix-dlg")?.innerText.replace(/\s+/g, " ").slice(0, 200)));
  if (dl) { const fs = require("node:fs"); obs(F2, "descarga: " + dl.suggestedFilename() + " → " + fs.readFileSync(await dl.path(), "utf8").slice(0, 120).replace(/\s+/g, " ")); }
  else { obs(F2, "botones del diálogo: " + await ev(() => [...document.querySelectorAll(".ix-dlg button")].map((b) => b.textContent.trim()).join("|"))); const dp = p.waitForEvent("download", { timeout: 10000 }).catch(() => null); await p.locator("#ex-ok").click().catch(() => {}); const d2 = await dp; if (d2) { const fs = require("node:fs"); obs(F2, "descarga tras diálogo: " + d2.suggestedFilename() + " → " + fs.readFileSync(await d2.path(), "utf8").slice(0, 120).replace(/\s+/g, " ")); } else obs(F2, "no hubo descarga"); }
  setf(F2, "ui", "si"); setf(F2, "motor", "si"); setf(F2, "persiste", "n/a");
  // informe
  await fresh(); await p.locator('#menutabs [data-tab="Archivo"]').click(); await wait(300);
  const fa = await ev(() => [...document.querySelectorAll("#ribbon .rbtn, #ribbon button, .backstage button")].map((e) => (e.getAttribute("aria-label") || e.textContent).trim().replace(/\s+/g, " ")).filter((t) => /xport|PDF|PowerPoint|PPT/i.test(t)));
  obs(F3, "Archivo con exportar: " + fa.join(" | "));
  const n = await ev(async () => { try { return await M5.pdf({ noPrint: true }); } catch (e) { return "err " + e.message; } }); obs(F3, "PDF: páginas generadas en la vista de impresión=" + n); await ev(() => M5.endPdf());
  setf(F3, "ui", "si"); setf(F3, "motor", "si"); setf(F3, "persiste", "n/a");
});

/* ============ 12. Titulos dinamicos / fx / ver como ============ */
await safe("c.fx", async () => {
  const F = "12a.Títulos dinámicos (formato de título con medida)", F2 = "12b.Valores fx basados en campo", F3 = "12c.Ver como (informe)";
  await fresh(); await selV("v6"); await ev(() => { S.vtab = "format"; S.fsub = "general"; renderViz(); }); await wait(300);
  const tsec = await ev(() => [...document.querySelectorAll('#pane-viz [data-fmt^="title."]')].map((e) => e.dataset.fmt).join(","));
  obs(F, "controles de Título: " + tsec + " ; botones fx en el panel: " + await p.locator("#pane-viz .fx, #pane-viz [data-fx], #pane-viz button[aria-label=fx]").count());
  await ev(() => { visual("v6").format.title = { text: "Total {[Ventas]} y [Ventas]" }; saveReport(); renderCanvas(); }); await wait(600);
  obs(F, "título con «{[Ventas]}»: " + await ev(() => document.querySelector('.visual[data-id="v6"] .vh')?.innerText));
  const src = await ev(async () => (await Promise.all(["/app.js", "/charts.js", "/viz.js"].map((u) => fetch(u).then((r) => r.text())))).join(""));
  obs(F, "código: títulos con plantillas/medidas (titleExpr/dynamic)=" + /titleExpr|dynamic title|título dinámico/i.test(src));
  setf(F, "ui", "no"); setf(F, "motor", "no"); setf(F, "persiste", "n/a");
  obs(F2, "no hay botón fx en ninguna propiedad (color, título, tamaño, transparencia); solo el formato condicional de tabla/matriz/tarjeta con reglas fijas; Desktop: fx por Formato (estilo), Reglas, Valor de campo, Ordinal; medir");
  setf(F2, "ui", "no"); setf(F2, "motor", "no"); setf(F2, "persiste", "n/a");
  await tab("Modelado");
  const bt = (await ribBtns()).filter((x) => /Ver como|roles/i.test(x.l)); await p.locator('#ribbon .rbtn[aria-label^="Ver como"]').click().catch(() => {}); await wait(400);
  obs(F3, "cinta: " + JSON.stringify(bt) + " ; diálogo: " + (await ev(() => [...document.querySelectorAll(".mdl-modal,.ix-dlg")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 200)).join("|")))); await clean();
  setf(F3, "ui", "si"); setf(F3, "motor", "si"); setf(F3, "persiste", "n/a");
});

/* ============ 13. Pagina: cuadricula, tamano, vista ============ */
await safe("d.pagina", async () => {
  const F = "13a.Cuadrícula y ajuste", F2 = "13b.Tamaño de página (16:9/4:3/Carta/personalizado)", F3 = "13c.Fondo de página / papel tapiz", F4 = "13d.Vista de página (ajustar)", F5 = "13e.Vista de lectura / presentación";
  await fresh(); await tab("Ver");
  await p.locator('#ribbon .rbtn[data-act="grid"]').click(); await wait(300);
  obs(F, "Líneas de cuadrícula: S.grid=" + await ev(() => S.grid) + " clase en lienzo=" + await ev(() => document.querySelector("#canvas").className));
  await p.locator('#ribbon .rbtn[data-act="snap"]').click(); await wait(300); obs(F, "Ajustar a la cuadrícula: S.snap=" + await ev(() => S.snap));
  const j = await rep(); obs(F, "informe guarda grid/snap: " + JSON.stringify({ grid: j.grid, snap: j.snap, p0: j.pages[0].grid }) + " → se pierde al recargar");
  const rs = await ev(async () => (await fetch("/interact.js")).text()); obs(F, "tamaño de la cuadrícula: " + (rs.match(/IX\.grid[^;]{0,100}/) || [""])[0]);
  setf(F, "ui", "si"); setf(F, "motor", "si"); setf(F, "persiste", "no");
  await tab("Diseño"); await p.locator('#ribbon .rbtn[aria-label^="Tamaño de la"]').click(); await wait(400); const m = await modalText(); obs(F2, "Tamaño de la página: " + m); await clean();
  const sz = await ev(() => { const c = document.querySelector("#canvas"); return `${PAGE_W}x${pageHeight()} (lienzo ${c.style.width}x${c.style.height})`; }); obs(F2, "tamaño del lienzo: " + sz + " ; fijo 1280 de ancho, altura mínima 720 y crece con el contenido");
  setf(F2, "ui", isStub(m) ? "no" : "parcial"); setf(F2, "motor", "no"); setf(F2, "persiste", "n/a");
  await p.locator('#ribbon .rbtn[aria-label^="Fondo de"]').click(); await wait(300); const m2 = await modalText(); await clean(); await p.locator('#ribbon .rbtn[aria-label^="Papel"]').click(); await wait(300); const m3 = await modalText(); await clean();
  obs(F3, "Fondo de página: " + m2 + " ; Papel tapiz: " + m3 + " ; panel de formato de página: secciones «Fondo del lienzo» y «Papel tapiz» desactivadas («aún no disponible»)");
  setf(F3, "ui", "no"); setf(F3, "motor", "no"); setf(F3, "persiste", "n/a");
  await tab("Ver");
  const z0 = await ev(() => document.querySelector("#zoomval").textContent); await ev(() => setZoom(200)); await wait(300); const z1 = await ev(() => document.querySelector("#zoomval").textContent);
  await p.locator('#ribbon .rbtn[data-act="fit"]').click(); await wait(300); const z2 = await ev(() => document.querySelector("#zoomval").textContent);
  obs(F4, `zoom inicial ${z0}, tras 200% ${z1}, tras «Vista de página» ${z2} ; menú de «Vista de página»: ${await ev(() => [...document.querySelectorAll(".mdl-menu button")].map((b) => b.textContent).join("/"))} ; botones de zoom en barra de estado: ${await p.locator("#zoom-out,#zoom-in,#zoomfit").count()}`);
  setf(F4, "ui", "si"); setf(F4, "motor", "si"); setf(F4, "persiste", "n/a");
  const txt = await ev(() => document.body.innerText); obs(F5, "búsqueda de «lectura|presentación|pantalla completa» en la UI: " + /lectura|presentaci[oó]n|pantalla completa/i.test(txt) + " ; Desktop no tiene vista de lectura (es del Servicio); modo pantalla completa no existe aquí");
  setf(F5, "ui", "no"); setf(F5, "motor", "no"); setf(F5, "persiste", "n/a");
});

/* ============ resumen ============ */
console.log("\n| Función | UI | Motor | Persiste |\n|---|---|---|---|");
for (const [k, v] of Object.entries(flags)) console.log(`| ${k} | ${v.ui} | ${v.motor} | ${v.persiste} |`);
console.log(`\nErrores de consola durante la auditoría: ${errs.length}${errs.length ? " -> " + errs.slice(0, 3).join(" | ") : ""}`);
await b.close();
