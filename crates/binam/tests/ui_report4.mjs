// Informe (medido en Desktop 2.159, notes/33 parte B): segmentador de fecha (9 estilos, fecha relativa con motor real) y de jerarquía,
// panel de selección (capas + orden de tabulación + tabindex), texto alternativo como área de texto, menú de marcadores con su efecto, fx del título.
// node ui_report4.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
void out;
process.on("unhandledRejection", (e) => { if (!/TargetClosedError/.test(String(e))) { console.log("FAIL rechazo no controlado: " + e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", e.stack); });
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 500) => p.waitForTimeout(ms);
const ev = (f, a) => p.evaluate(f, a);
const fresh = async () => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(700);
};
const savedReport = async () => { await wait(800); return (await (await p.request.get(url + "/api/project")).json()).report; };
const selV = async (id) => { await ev((id) => { S.sel = id; S.multi = new Set([id]); renderCanvas(); renderViz(); }, id); await wait(500); };
const tab = async (t) => { await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300); };

await fresh();
const dateCol = await ev(() => { for (const t of S.model.tables) for (const c of t.columns) if (c.type === "date") return [t.name, c.name]; return null; });
check(!!dateCol, "el modelo de ejemplo tiene una columna de fecha: " + JSON.stringify(dateCol));
const mkSlicer = (groups) => ev((groups) => { const v = addVisual("slicer"); v.fields.groups = groups; v.x = 0; v.y = 30; v.w = 6; v.h = 6; v.format.title = { text: "seg" }; saveReport(); renderCanvas(); return v.id; }, groups);
const fmtOpts = async (id) => { await selV(id); await ev(() => { S.vtab = "format"; S.fsub = "visual"; S.fopen.add("visual:slicer"); S.fopen.add("visual:slhier"); renderViz(); }); await wait(400); return ev(() => { const s = document.querySelector('#pane-viz [data-fmt="slicer.style"]'); return s ? [...s.options].map((o) => o.value + "=" + o.textContent) : null; }); };

/* ---- 1. Segmentador de fecha ---- */
const sid = await mkSlicer([{ table: dateCol[0], column: dateCol[1], type: "column" }]);
await wait(800);
check((await ev((id) => visual(id).format.slicer.style, sid)) === "datepicker", "un campo de fecha nace como «Selector de fecha»");
check((await p.locator(`.visual[data-id="${sid}"] .slicer.datepicker input[type=date]`).count()) === 2, "Selector de fecha = Entre con dos calendarios (Desde/Hasta)");
let o = await fmtOpts(sid);
check(o && o.length === 9 && o.map((x) => x.split("=")[1]).join("|") === "Lista vertical|Mosaico|Entre|Anterior a|Posterior a|Menú desplegable|Fecha relativa|Hora relativa|Selector de fecha", "la fecha ofrece los 9 estilos medidos: " + JSON.stringify(o && o.map((x) => x.split("=")[1])));
const dates = await ev(([t, c]) => api("POST", "/api/query", { groups: [[t, c]], measures: [], filters: [], limit: 5000 }).then((r) => r.rows.map((x) => String(x[0]).slice(0, 10)).sort()), dateCol);
const pickRange = async (a, bnd) => { const ins = p.locator(`.visual[data-id="${sid}"] input[type=date]`); await ins.nth(0).fill(a); await ins.nth(0).dispatchEvent("change"); await wait(700); const i2 = p.locator(`.visual[data-id="${sid}"] input[type=date]`); await i2.nth(1).fill(bnd); await i2.nth(1).dispatchEvent("change"); await wait(900); };
const mid = dates[Math.floor(dates.length / 2)];
await pickRange(dates[0], mid);
let sel = await ev((id) => visual(id).selected, sid);
check(sel.length > 0 && sel.every((x) => String(x).slice(0, 10) <= mid), `Selector de fecha filtra el intervalo (${sel.length} de ${dates.length} valores)`);
/* anterior a / posterior a */
await ev((id) => { visual(id).range = null; visual(id).selected = []; visual(id).format.slicer.style = "before"; saveReport(); renderCanvas(); }, sid); await wait(700);
let inp = p.locator(`.visual[data-id="${sid}"] input[type=date]`);
await inp.fill(mid); await inp.dispatchEvent("change"); await wait(800);
sel = await ev((id) => visual(id).selected, sid);
check(sel.length > 0 && sel.every((x) => String(x).slice(0, 10) <= mid) && sel.length < dates.length, "Anterior a filtra los valores hasta la fecha");
await ev((id) => { visual(id).range = null; visual(id).selected = []; visual(id).format.slicer.style = "after"; saveReport(); renderCanvas(); }, sid); await wait(700);
inp = p.locator(`.visual[data-id="${sid}"] input[type=date]`);
await inp.fill(mid); await inp.dispatchEvent("change"); await wait(800);
sel = await ev((id) => visual(id).selected, sid);
check(sel.length > 0 && sel.every((x) => String(x).slice(0, 10) >= mid), "Posterior a filtra los valores desde la fecha");
/* motor de ventanas relativas */
const win = await ev(() => { const f = (rel, now) => slRelWin(rel, now).map((x) => new Date(x).toISOString().slice(0, 10)); const n = new Date(2024, 4, 15, 10, 30); // miércoles 15 de mayo de 2024
  return { d7: f({ mode: "last", n: 7, unit: "day" }, n), dn: f({ mode: "next", n: 2, unit: "day" }, n), dt: f({ mode: "this", unit: "day" }, n), w1: f({ mode: "last", n: 1, unit: "week" }, n), wt: f({ mode: "this", unit: "week" }, n),
    m3: f({ mode: "last", n: 3, unit: "month" }, n), mt: f({ mode: "this", unit: "month" }, n), mn: f({ mode: "next", n: 1, unit: "month" }, n), y1: f({ mode: "last", n: 1, unit: "year" }, n), yt: f({ mode: "this", unit: "year" }, n),
    h: slRelWin({ mode: "last", n: 2, unit: "hour" }, n).map((x) => (x / 36e5) % 24), m: slRelWin({ mode: "this", unit: "minute" }, n).map((x) => (x / 6e4) % 60) }; });
check(win.d7.join() === "2024-05-08,2024-05-15", "últimos 7 días calendarios = 8..14 de mayo (excluye hoy): " + win.d7);
check(win.dn.join() === "2024-05-16,2024-05-18" && win.dt.join() === "2024-05-15,2024-05-16", "siguientes 2 días / este día");
check(win.w1.join() === "2024-05-06,2024-05-13" && win.wt.join() === "2024-05-13,2024-05-20", "última semana calendario / esta semana (lunes a domingo): " + win.w1 + " | " + win.wt);
check(win.m3.join() === "2024-02-01,2024-05-01" && win.mt.join() === "2024-05-01,2024-06-01" && win.mn.join() === "2024-06-01,2024-07-01", "meses calendario: últimos 3, este y siguiente");
check(win.y1.join() === "2023-01-01,2024-01-01" && win.yt.join() === "2024-01-01,2025-01-01", "años calendario");
check(win.h.join() === "8,10" && win.m.join() === "30,31", "Hora relativa: horas y minutos calendarios: " + win.h + " | " + win.m);
/* fecha relativa filtra de verdad: «Este año» con la fecha fijada a un año de los datos */
const yr = dates[Math.floor(dates.length / 2)].slice(0, 4);
await ev(([id, yr]) => { window.BINAM_NOW = new Date(+yr, 5, 15).getTime(); const v = visual(id); v.range = null; v.selected = []; v.format.slicer.style = "relDate"; saveReport(); renderCanvas(); }, [sid, yr]); await wait(800);
check((await p.locator(`.visual[data-id="${sid}"] .sl-date.relDate select`).count()) === 2, "Fecha relativa: modo (Últimos/Siguientes/Este) y unidad (días/semanas/meses/años)");
await p.locator(`.visual[data-id="${sid}"] .sl-date select`).nth(0).selectOption("this"); await wait(700);
await p.locator(`.visual[data-id="${sid}"] .sl-date select`).nth(1).selectOption("year"); await wait(900);
sel = await ev((id) => visual(id).selected, sid);
const inYear = dates.filter((d) => d.startsWith(yr)).length;
check(sel.length === inYear && sel.every((x) => String(x).startsWith(yr)), `«Este año» filtra ${sel.length} valores del año ${yr} (esperado ${inYear})`);
check(((await ev((id) => visual(id).range, sid)) || {}).rel?.unit === "year", "la regla relativa se guarda en el informe (range.rel)");
await ev(() => { window.BINAM_NOW = new Date(1990, 0, 1).getTime(); }); await p.locator(`.visual[data-id="${sid}"] .sl-date select`).nth(0).selectOption("last"); await wait(900);
check(await ev((id) => visual(id).selected[0] === SL_NONE[0], sid), "una ventana vacía filtra todo (no se confunde con «sin filtro»)");
await ev((id) => { delete window.BINAM_NOW; const v = visual(id); v.selected = []; v.range = null; saveReport(); renderCanvas(); }, sid);

/* ---- 2. Segmentador de 2+ campos (jerarquía) ---- */
const hv = await ev(() => { const v = addVisual("slicer"); window.__hs = v.id; const t = S.model.tables.find((t) => t.columns.filter((c) => c.type === "text").length >= 2) || S.model.tables[0]; const cs = t.columns.filter((c) => c.type === "text").slice(0, 2); v.fields.groups = cs.map((c) => ({ table: t.name, column: c.name, type: "column" })); v.x = 7; v.y = 30; v.w = 6; v.h = 8; saveReport(); renderCanvas(); return [t.name, cs.map((c) => c.name)]; });
const HS = await ev(() => window.__hs);
await wait(900);
check((await p.locator(`.visual[data-id="${HS}"] .slicer.hier .slh-row`).count()) > 1, "con 2 campos el segmentador es una lista jerárquica: " + JSON.stringify(hv));
o = await fmtOpts(HS);
check(o && o.length === 2 && o[0].endsWith("Lista vertical") && o[1].endsWith("Menú desplegable"), "con 2+ campos solo Lista vertical y Menú desplegable: " + JSON.stringify(o));
check((await p.locator('#pane-viz [data-sec="slhier"]').count()) === 1 && (await p.locator('#pane-viz [data-fmt="slhier.indent"]').count()) === 1 && (await p.locator('#pane-viz [data-fmt="slhier.indent"]').inputValue()) === "15", "sección Jerarquía con sangría de diseño escalonado = 15 px");
await p.locator(`.visual[data-id="${HS}"] .slh-car`).first().click(); await wait(500);
const pads = await ev((HS) => [...document.querySelectorAll(`.visual[data-id="${HS}"] .slh-row`)].map((r) => [r.dataset.lv, r.style.paddingLeft]), HS);
check(pads.some((x) => x[0] === "1" && x[1] === "15px") && pads.some((x) => x[0] === "0" && x[1] === "0px"), "los hijos se sangran 15 px: " + JSON.stringify(pads.slice(0, 4)));
await p.locator(`.visual[data-id="${HS}"] .slh-row[data-lv="0"] input`).first().check(); await wait(900);
const fl = await ev((HS) => slicerFilters(visual(HS)), HS);
check(fl.length === 2 && fl[0].values.length === 1, "elegir un nodo filtra por los niveles de la jerarquía: " + JSON.stringify(fl.map((f) => f.column + ":" + f.values.length)));
await ev((HS) => { visual(HS).format.slicer = { ...visual(HS).format.slicer, style: "dropdown" }; saveReport(); renderCanvas(); }, HS); await wait(700);
check((await p.locator(`.visual[data-id="${HS}"] .slicer.dd .sl-dd`).count()) === 1, "Menú desplegable de jerarquía");
await ev((HS) => { visual(HS).range = null; visual(HS).selected = []; saveReport(); renderCanvas(); }, HS); await wait(300);

/* ---- 3. Texto alternativo: área de texto, sin casilla «decorativo» ---- */
await selV("v6"); await ev(() => { S.vtab = "format"; S.fsub = "general"; S.fopen.add("general:alt"); renderViz(); }); await wait(500);
check((await p.locator('#pane-viz textarea[data-fmt="alt.text"]').count()) === 1 && /Escriba la descripción/.test((await p.locator('#pane-viz textarea[data-fmt="alt.text"]').getAttribute("placeholder")) || ""), "Texto alternativo es un área de texto con marcador");
check((await p.locator('#pane-viz [data-sec="alt"] ~ .fbody input[type=checkbox], #pane-viz [data-fmt^="alt."][type=checkbox]').count()) === 0, "sin casilla «decorativo»");

/* ---- 4. Panel de selección: capas y orden de tabulación ---- */
await tab("Ver"); await p.click('#ribbon [data-act="pane2:sel"]'); await wait(500);
check((await p.locator("#selbody .sp-tabs button").allInnerTexts()).join("|") === "Orden de las capas|Orden de tabulación", "pestañas «Orden de las capas» y «Orden de tabulación»");
const layerIds = await p.locator("#selbody .sp-item").evaluateAll((l) => l.map((e) => e.dataset.id));
const arr = await ev(() => page().visuals.map((v) => v.id));
check(layerIds.join() === [...arr].reverse().join(), "la lista de capas va de delante hacia atrás");
await selV(arr[0]); await p.click("#selbody .sp-up"); await wait(500);
check((await ev(() => page().visuals.map((v) => v.id))).indexOf(arr[0]) === 1, "▲ «Traer hacia delante» sube el objeto una capa (orden Z real)");
await p.click("#selbody .sp-dn"); await wait(400);
check((await ev(() => page().visuals.map((v) => v.id))).indexOf(arr[0]) === 0, "▼ envía hacia atrás");
await p.click('#selbody [data-seltab="tab"]'); await wait(400);
const tl = await p.locator("#selbody .tb-item:not(.off)").evaluateAll((l) => l.map((e) => e.dataset.id + ":" + e.dataset.n));
check(tl.length > 3 && tl[0].endsWith(":1") && tl[1].endsWith(":2"), "orden de tabulación: lista numerada (" + tl.slice(0, 3) + ")");
const tabs0 = await ev(() => [...document.querySelectorAll("#canvas .visual")].map((e) => e.dataset.id + ":" + e.getAttribute("tabindex")));
check(tabs0.every((x) => /:\d+$/.test(x)), "cada objeto del lienzo tiene tabindex");
const second = tl[1].split(":")[0];
await p.locator(`#selbody .tb-item[data-id="${second}"] .tb-up`).click(); await wait(500);
const tabs1 = await ev(() => Object.fromEntries([...document.querySelectorAll("#canvas .visual")].map((e) => [e.dataset.id, +e.getAttribute("tabindex")])));
check(tabs1[second] === 1, "subir un elemento en el orden de tabulación cambia su tabindex a 1");
check((await savedReport()).pages[0].tabOrder?.[0] === second, "el orden de tabulación se guarda en la página");
await ev(() => { document.querySelector('#canvas .visual[data-id="' + page().tabOrder[0] + '"]').focus(); });
check((await ev(() => document.activeElement.dataset.id)) === second, "el elemento con tabindex 1 recibe el foco");
await p.click("#selbody .sp-match"); await wait(500);
const rd = await ev(() => [...page().visuals].sort((a, b) => a.y - b.y || a.x - b.x)[0].id);
check((await ev(() => page().tabOrder[0])) === rd, "«Hacer que el orden de tabulación coincida con el orden visual» ordena por posición");
await ev(() => { page().visuals[0].hidden = true; saveReport(); renderCanvas(); M5.panes(); }); await wait(500);
check((await p.locator("#selbody .tb-item.off").count()) === 1, "los ocultos quedan sin número y atenuados al final");
await ev(() => { page().visuals[0].hidden = false; saveReport(); renderCanvas(); M5.panes(); }); await wait(300);

/* ---- 5. Marcadores: menú y efecto de cada opción ---- */
await tab("Ver"); await p.click('#ribbon [data-act="pane2:bm"]'); await wait(400);
await ev(() => { S.sel = null; S.multi = new Set(); renderCanvas(); M5.panes(); });
await p.click("#bm-add"); await wait(300);
await p.click("#bmbody .bm-item .bm-more"); await wait(200);
const items = await p.locator("#bm-menu .bm-mi").allInnerTexts();
check(items.join("|") === "Actualizar|Cambiar nombre|Eliminar|Agrupar|Datos|Mostrar|Página actual|Todos los objetos visuales|Objetos visuales seleccionados", "menú del marcador: " + items.join("|"));
check((await p.locator('#bm-menu .bm-grp[disabled]').count()) === 1, "Agrupar desactivado con un solo marcador");
const ck = await ev(() => ({ data: document.querySelector('#bm-menu [data-opt="data"] input').checked, display: document.querySelector('#bm-menu [data-opt="display"] input').checked, page: document.querySelector('#bm-menu [data-opt="page"] input').checked, all: document.querySelector('#bm-menu [data-scope="all"] input').checked }));
check(ck.data && ck.display && ck.page && ck.all, "valores por defecto de Desktop 2.161 (notes/68 R107): Datos, Mostrar, Página actual, Todos: " + JSON.stringify(ck));
await p.mouse.click(5, 5); await wait(100);
/* Mostrar: oculta y captura / aplica; Datos desmarcado no restaura segmentaciones */
const slid = await ev(() => page().visuals.find((v) => v.type === "slicer").id);
await ev((id) => { visual(id).selected = ["__x__"]; visual("v5").hidden = true; saveReport(); }, slid);
await p.click("#bmbody .bm-item .bm-more"); await p.locator('#bm-menu [data-opt="data"] input').uncheck(); await p.click("#bm-menu .bm-upd"); await wait(500);
await ev((id) => { visual(id).selected = []; visual("v5").hidden = false; saveReport(); renderCanvas(); }, slid); await wait(400);
await p.click("#bmbody .bm-item .bm-name"); await wait(800);
check(await ev(() => !!visual("v5").hidden), "Mostrar: aplicar restaura la visibilidad");
check((await ev((id) => visual(id).selected.length, slid)) === 0, "con Datos desmarcado no se restauran las segmentaciones");
await p.click("#bmbody .bm-item .bm-more"); await p.locator('#bm-menu [data-opt="data"] input').check(); await p.locator('#bm-menu [data-scope="all"] input').check(); await p.click("#bm-menu .bm-upd"); await wait(300);
check((await ev(() => S.report.bookmarks[0].opts)).data === true && (await ev(() => S.report.bookmarks[0].opts)).scope === "all", "las casillas se guardan en el marcador");
await ev((id) => { visual(id).selected = ["__x__"]; saveReport(); }, slid);
await p.click("#bmbody .bm-item .bm-more"); await p.click("#bm-menu .bm-upd"); await wait(500);
await ev((id) => { visual(id).selected = []; saveReport(); }, slid);
await p.click("#bmbody .bm-item .bm-name"); await wait(800);
check((await ev((id) => visual(id).selected[0], slid)) === "__x__", "Datos: aplicar restaura la segmentación capturada");
/* Página actual desmarcada: no cambia de página */
await p.click("#bmbody .bm-item .bm-more"); await p.locator('#bm-menu [data-opt="page"] input').uncheck(); await p.mouse.click(5, 5); await wait(200);
await ev(() => { S.page = 1; renderAll(); }); await wait(500);
await p.click("#bmbody .bm-item .bm-name"); await wait(600);
check((await ev(() => S.page)) === 1, "con «Página actual» desmarcado el marcador no cambia de página");
await ev(() => { S.page = 0; renderAll(); }); await wait(400);
/* Objetos visuales seleccionados: solo captura los seleccionados */
await p.click("#bm-add"); await wait(300);
await selV("v6");
await p.locator("#bmbody .bm-item").nth(1).locator(".bm-more").click(); await p.locator('#bm-menu [data-scope="selected"] input').check(); await p.click("#bm-menu .bm-upd"); await wait(400);
check(JSON.stringify(await ev(() => S.report.bookmarks[1].state.vis)) === '["v6"]', "Objetos visuales seleccionados: el estado solo incluye el visual seleccionado");
/* Agrupar */
await p.locator("#bmbody .bm-item").nth(1).locator(".bm-more").click(); await p.click("#bm-menu .bm-grp"); await wait(400);
check((await p.locator("#bmbody .bm-grp .bm-item").count()) === 1 && (await ev(() => S.report.bookmarks[1].group)) === "Grupo 1", "Agrupar crea un grupo con el marcador");
/* Eliminar */
await p.locator("#bmbody .bm-item").first().locator(".bm-more").click(); await p.click("#bm-menu .bm-del"); await wait(400);
check((await ev(() => S.report.bookmarks.length)) === 1, "Eliminar quita el marcador");

/* ---- 6. fx de propiedades del título ---- */
await ev(() => { page().visuals.forEach((v) => { if (v.type === "slicer") { v.selected = []; v.range = null; } }); saveReport(); renderCanvas(); }); await wait(600);
await selV("v6"); await ev(() => { S.vtab = "format"; S.fsub = "general"; S.fopen.add("general:title"); renderViz(); }); await wait(500);
check((await p.locator('#pane-viz [data-fx]').evaluateAll((l) => l.map((e) => e.dataset.fx)).then((a) => a.join())) === "text,color,bg", "fx junto a Texto, Color y Color de fondo del título (no en tamaño/alineación)");
await p.click('#pane-viz [data-fx="text"]'); await wait(300);
const dlg = await ev(() => [...document.querySelectorAll(".ix-dlg h3, .ix-dlg label")].map((e) => e.textContent));
check(dlg[0] === "Texto del título - Título - Título" && dlg.includes("Estilo de formato") && dlg.includes("¿En qué campo debemos basar esto?"), "cuadro «Texto del título - Título - Título»: " + JSON.stringify(dlg));
check((await p.locator('.ix-dlg select[data-k="style"] option').allInnerTexts()).join() === "Valor de campo", "el texto solo admite el estilo «Valor de campo»");
const measure = await ev(() => S.model.measures[0].name);
await p.locator('.ix-dlg select[data-k="field"]').selectOption("m:" + measure); await p.click(".ix-dlg [data-ok]"); await wait(1200);
const ttl = await ev(() => document.querySelector('.visual[data-id="v6"] .vh').textContent);
const expect = await ev((m) => api("POST", "/api/query", { groups: [], measures: [{ name: m }], filters: [], limit: 1 }).then((r) => r.rows[0][0]), measure);
check(ttl !== "" && ttl.replace(/\D/g, "").length > 0 && (typeof expect !== "number" || ttl.replace(/[^\d]/g, "").startsWith(String(Math.round(expect)).slice(0, 2))), `título dinámico = valor de la medida (${measure} = ${expect}) → «${ttl}»`);
check((await savedReport()).pages[0].visuals.find((v) => v.id === "v6").format.title.fx.text.name === measure, "el título dinámico se guarda");
await p.click('#pane-viz [data-fx="color"]'); await wait(300);
check((await p.locator('.ix-dlg select[data-k="style"] option').allInnerTexts()).join() === "Degradado,Reglas,Valor de campo", "color: Estilo = Degradado | Reglas | Valor de campo");
await p.locator('.ix-dlg select[data-k="style"]').selectOption("rules"); await p.locator('.ix-dlg select[data-k="field"]').selectOption("m:" + measure);
await p.locator('.ix-dlg [data-k="op"]').selectOption(">="); await p.locator('.ix-dlg [data-k="rv"]').fill("0"); await p.locator('.ix-dlg [data-k="rc"]').fill("#aa0000"); await p.click(".ix-dlg [data-ok]"); await wait(1200);
check((await ev(() => getComputedStyle(document.querySelector('.visual[data-id="v6"] .vh')).color)) === "rgb(170, 0, 0)", "color por Reglas aplicado al título");
check((await ev(() => visual("v6").cf.filter((c) => c.fx === "color").length)) === 1, "el fx de color reutiliza visual.cf");
await p.click('#pane-viz [data-fx="bg"]'); await wait(300);
await p.locator('.ix-dlg select[data-k="style"]').selectOption("scale"); await p.locator('.ix-dlg select[data-k="field"]').selectOption("m:" + measure);
await p.locator('.ix-dlg [data-k="min"]').fill("0"); await p.locator('.ix-dlg [data-k="max"]').fill("1"); await p.locator('.ix-dlg [data-k="c1"]').fill("#ffffff"); await p.locator('.ix-dlg [data-k="c2"]').fill("#00aa00"); await p.click(".ix-dlg [data-ok]"); await wait(1200);
check((await ev(() => getComputedStyle(document.querySelector('.visual[data-id="v6"] .vh')).backgroundColor)) === "rgb(0, 170, 0)", "color de fondo por Degradado (valor sobre el máximo) aplicado al título");

check(errors.length === 0, "0 errores de consola" + (errors.length ? ": " + errors.join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await wait(500); await ctx.close().catch(() => {}); await b.close();
