// Cálculos visuales: botón de Inicio, editor (nombre, fórmula, validación, plantillas fx), campos, ocultar, formato y persistencia: node ui_vcalc.mjs <url> <outdir>
// NO medido contra Desktop: DAX de las plantillas y semántica de las funciones (notes/22-calculo-visual.md).
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 600) => p.waitForTimeout(ms);
const mkv = (type, groups, values, series = []) => p.evaluate(([type, groups, values, series]) => { const v = addVisual(type); v.fields.groups = groups; v.fields.values = values; v.fields.series = series; v.x = 0; v.y = 0; v.w = 12; v.h = 8; saveReport(); renderCanvas(); S.sel = v.id; renderViz(); return v.id; }, [type, groups, values, series]);
const G = (t, c) => ({ table: t, column: c });
const MEAS = { type: "measure", name: "Ventas" };

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(500);
await p.click('#menutabs [data-tab="Inicio"]');

const T = await mkv("table", [G("Productos", "Categoria")], [MEAS]); await settle(900);
const BAR = await mkv("bar", [G("Productos", "Categoria")], [MEAS]); await settle(900);
await p.evaluate((id) => { S.sel = id; renderViz(); }, T); await settle(300);

check(await p.locator('.rbtn[data-act="vcalc"]').count() === 1, "Inicio > Cálculos: «Nuevo cálculo visual» es un botón con acción");
check(await p.locator("#vc-panel").count() === 0 || await p.locator("#vc-panel").isHidden(), "el editor está cerrado al inicio");
await p.click('.rbtn[data-act="vcalc"]'); await p.waitForSelector("#vc-panel #vc-expr", { timeout: 8000 }); await settle(500);
check(await p.locator("#vc-back").innerText() === "← Volver al informe" && await p.locator("#vc-expr").getAttribute("placeholder") === "Cálculo =", "«Volver al informe» y barra de fórmulas «Cálculo =»");
check(await p.locator("#vc-name").inputValue() === "Cálculo", "nombre por defecto medido: «Cálculo» (el siguiente sería «Cálculo 1»)");
check(await p.locator("#vc-ok").isDisabled() && await p.locator("#vc-cancel").count() === 1 && await p.locator("#vc-fx").count() === 1, "✗ ✓ fx; ✓ desactivado sin fórmula");
check((await p.locator(".vc-coach").innerText()).includes("1 de 2"), "guía 1 de 2");
await p.click("#vc-next"); check((await p.locator(".vc-coach").innerText()).includes("2 de 2"), "guía 2 de 2");
await p.click("#vc-got"); check(await p.locator(".vc-coach").count() === 0, "guía cerrada");
const chips = await p.locator(".vc-chip").allInnerTexts();
check(chips.length === 2 && chips[0].includes("Categoria") && chips[1].includes("Ventas"), "campos del visual: " + chips.join("|").replace(/\n/g, ""));
check(await p.locator('.vc-chip[data-col="Categoria"] .vc-eye').count() === 0 && await p.locator('.vc-chip[data-col="Ventas"] .vc-eye').count() === 1, "solo los valores se pueden ocultar");

// plantillas fx
await p.click("#vc-fx");
const tpl = await p.locator(".vc-fxm button").allInnerTexts();
check(tpl.length === 12 && tpl[1] === "Suma en ejecución" && tpl[11] === "Buscar un valor con totales", "menú fx: 12 entradas (Personalizado + 11)");
await p.click('.vc-fxm [data-tpl="Suma en ejecución"]'); await settle(700);
check(await p.locator("#vc-expr").inputValue() === "RUNNINGSUM([Ventas])" && await p.locator("#vc-name").inputValue() === "Suma en ejecución", "plantilla: fórmula y nombre propuestos");
check(await p.locator("#vc-msg.good").count() === 1 && (await p.locator("#vc-msg").innerText()).startsWith("Expresión válida:") && !(await p.locator("#vc-ok").isDisabled()), "validada por el motor, con vista previa");

// validación
await p.fill("#vc-expr", "RUNNINGSUM([Nada])"); await settle(700);
check(await p.locator("#vc-msg.bad").count() === 1 && (await p.locator("#vc-msg").innerText()).includes("[Nada]") && await p.locator("#vc-ok").isDisabled(), "referencia a un campo que no está en el visual: error y ✓ desactivado");
await p.fill("#vc-expr", "FOO([Ventas])"); await settle(700);
check(await p.locator("#vc-msg.bad").count() === 1 && await p.locator("#vc-ok").isDisabled(), "función desconocida: error");
await p.fill("#vc-expr", "RUNNINGSUM("); await settle(700);
check(await p.locator("#vc-msg.bad").count() === 1, "DAX incompleto: error");
await p.fill("#vc-name", "Categoria"); await p.fill("#vc-expr", "[Ventas] * 2"); await settle(700);
check(await p.locator("#vc-msg.bad").count() === 1 && (await p.locator("#vc-msg").innerText()).includes("nombre"), "nombre repetido: error");

// referencia a campo por clic e inserción
await p.fill("#vc-name", "Doble"); await p.fill("#vc-expr", "2 * "); await p.click('.vc-chip[data-col="Ventas"] .vc-ref'); await settle(700);
check(await p.locator("#vc-expr").inputValue() === "2 * [Ventas]" && await p.locator("#vc-msg.good").count() === 1, "clic en un campo inserta [Ventas]");
await p.fill("#vc-fmt", "#,0"); await p.click("#vc-ok"); await settle(1200);
let vc = await p.evaluate((id) => visual(id).vcalcs, T);
check(JSON.stringify(vc) === JSON.stringify([{ label: "Doble", expr: "2 * [Ventas]", fmt: "#,0" }]), "el visual guarda el cálculo: " + JSON.stringify(vc));
const heads = await p.evaluate((id) => [...document.querySelectorAll(`.visual[data-id="${id}"] th`)].map((x) => x.textContent), T);
check(heads.includes("Doble"), "la tabla muestra la columna «Doble»: " + heads.join("|"));
const cell = await p.evaluate((id) => { const tr = document.querySelector(`.visual[data-id="${id}"] tbody tr`); return tr ? [...tr.cells].map((c) => c.textContent) : null; }, T);
check(cell && cell.length === 3 && /\d/.test(cell[2]) && !/[.,]\d{2}$/.test(cell[2]), "formato propio aplicado a la celda: " + JSON.stringify(cell));

// segundo cálculo que usa el primero
await p.fill("#vc-name", "Delta"); await p.fill("#vc-expr", "[Doble] - PREVIOUS([Doble])"); await settle(700);
check(await p.locator("#vc-msg.good").count() === 1, "un cálculo puede usar los anteriores");
await p.click("#vc-ok"); await settle(1000);
check(await p.evaluate((id) => visual(id).vcalcs.length, T) === 2 && await p.locator(".vc-item").count() === 2, "dos cálculos en la lista");

// ocultar / mostrar
await p.click('.vc-chip[data-col="Ventas"] .vc-eye'); await settle(1000);
check(JSON.stringify(await p.evaluate((id) => visual(id).vcalcHide, T)) === '["Ventas"]', "ocultar Ventas se guarda en el visual");
const r = await p.evaluate(async (id) => (await api("POST", "/api/query", queryFor(visual(id)))).columns, T);
check(JSON.stringify(r) === JSON.stringify(["Categoria", "Doble", "Delta"]), "el motor quita Ventas pero los cálculos siguen funcionando: " + r.join("|"));
check(await p.locator('.vc-chip[data-col="Ventas"].off').count() === 1, "el campo oculto se marca");
await p.click('.vc-chip[data-col="Ventas"] .vc-eye'); await settle(900);
check(await p.evaluate((id) => visual(id).vcalcHide === undefined, T), "mostrar Ventas lo quita de la lista");

// editar, renombrar y quitar
await p.click('.vc-item[data-i="0"] .vc-edit'); await settle(800);
check(await p.locator("#vc-name").inputValue() === "Doble" && await p.locator("#vc-fmt").inputValue() === "#,0", "editar carga nombre, fórmula y formato");
await p.fill("#vc-name", "Doble2"); await settle(700); await p.click("#vc-ok"); await settle(1000);
vc = await p.evaluate((id) => visual(id).vcalcs, T);
check(vc[0].label === "Doble2" && vc[1].expr === "[Doble2] - PREVIOUS([Doble2])", "renombrar actualiza las referencias de los posteriores");
await p.click('.vc-item[data-i="1"] .vc-del'); await settle(800);
check(await p.evaluate((id) => visual(id).vcalcs.length, T) === 1, "quitar un cálculo");

// persistencia en el informe guardado
await settle(1200);
const saved = await p.evaluate(async () => { const r = await api("GET", "/api/report"); return r.pages.flatMap((pg) => pg.visuals).find((v) => v.vcalcs) || null; });
check(saved && saved.vcalcs[0].label === "Doble2", "persistido con el informe (GET /api/report)");

// cerrar y gráfico
await p.click("#vc-back"); await settle(300);
check(await p.locator("#vc-panel").isHidden(), "«Volver al informe» cierra el editor");
await p.evaluate((id) => { S.sel = id; renderViz(); }, BAR); await settle(300);
await p.click('.rbtn[data-act="vcalc"]'); await p.waitForSelector("#vc-expr"); await settle(400);
await p.click("#vc-fx"); await p.click('.vc-fxm [data-tpl="Promedio móvil"]'); await settle(700);
check(await p.locator("#vc-expr").inputValue() === "MOVINGAVERAGE([Ventas], 2)", "gráfico de barras: plantilla de promedio móvil");
await p.click("#vc-ok"); await settle(1200);
check(await p.evaluate((id) => (visual(id).vcalcs || []).length, BAR) === 1 && await p.locator("#vc-panel .vc-item").count() === 1, "el gráfico guarda su cálculo");
await p.click("#vc-back");

// menú «…»: entrada «Nuevo cálculo visual» activa con las 12 plantillas, que abren el editor con la fórmula
const mi = await p.evaluate((id) => { const it = IX.moreItems(visual(id)).find((x) => x.t === "Nuevo cálculo visual"); return { dis: !!it.dis, n: it.sub.length, fns: it.sub.every((x) => typeof x.fn === "function") }; }, T);
check(!mi.dis && mi.n === 12 && mi.fns, "menú «…»: Nuevo cálculo visual activo con 12 plantillas");
await p.evaluate((id) => { S.sel = id; IX.moreItems(visual(id)).find((x) => x.t === "Nuevo cálculo visual").sub[6].fn(); }, T); await settle(1200);
check(await p.locator("#vc-panel #vc-expr").isVisible() && await p.locator("#vc-expr").inputValue() === "[Doble2] - PREVIOUS([Doble2])".replace("[Doble2]", "[Ventas]").replace("[Doble2]", "[Ventas]"), "plantilla «Frente a la anterior» desde el menú");
await p.click("#vc-back");
// matriz (notes/25): cálculo por celda con eje COLUMNS y totales evaluados por el motor
const MX = await mkv("matrix", [G("Productos", "Categoria")], [MEAS], [G("Calendario", "Año")]); await settle(900);
await p.evaluate((id) => { S.sel = id; renderViz(); }, MX); await settle(300);
await p.click('.rbtn[data-act="vcalc"]'); await p.waitForSelector("#vc-panel #vc-expr", { timeout: 8000 }); await settle(500);
check(await p.locator("#vc-panel").isVisible(), "la matriz admite cálculos visuales (antes: aviso)");
await p.fill("#vc-name", "AcumCol"); await p.fill("#vc-expr", "RUNNINGSUM([Ventas], COLUMNS)"); await settle(900);
await p.click("#vc-ok"); await settle(1500);
const mq = await p.evaluate((id) => { const q = queryFor(visual(id)); return api("POST", "/api/query", q).then((r) => ({ matrix: q.matrix, cols: r.columns, mt: !!r.mtot, rows: r.rows.length })); }, MX);
check(mq.matrix === 1 && mq.mt && mq.cols[mq.cols.length - 1] === "AcumCol", "la consulta de la matriz lleva `matrix` y devuelve los totales con el cálculo");
const mt = await p.evaluate((id) => { const el = document.querySelector('.visual[data-id="' + id + '"] table.matrix') || document.querySelector("table.matrix"); return el ? { th: [...el.querySelectorAll("thead th")].map((x) => x.innerText).join("|"), body: el.querySelectorAll("tbody tr").length, foot: el.querySelectorAll("tfoot td").length } : null; }, MX);
check(mt && mt.th.includes("AcumCol") && mt.body > 0 && mt.foot > 1, "la matriz pinta la columna de cálculo y la fila de total");
await p.click("#vc-back");
// minigráficos (notes/25): Insertar > Agregar un minigráfico con la matriz seleccionada
await p.evaluate((id) => { S.sel = id; renderViz(); }, MX); await settle(300);
await p.click('#menutabs [data-tab="Insertar"]');
check(await p.locator('.rbtn[data-act="spark"]').count() === 1, "Insertar > Minigráficos: «Agregar un minigráfico» es un botón con acción");
await p.click('.rbtn[data-act="spark"]'); await p.waitForSelector("#sp-y", { timeout: 5000 });
check((await p.locator(".md-h").innerText()).includes("Agregar un minigráfico") && await p.locator("#sp-agg").isDisabled() && (await p.locator("#sp-apply option").allInnerTexts()).join("|") === "Valores individuales|Minigráfico completo", "diálogo medido: Eje Y, Resumen (desactivado), Eje X, Aplicar grupo de cálculo a");
await p.selectOption("#sp-y", "m|Ventas"); await p.selectOption("#sp-x", "c|Calendario|Año"); await p.click("#sp-ok"); await settle(1800);
const spk = await p.evaluate((id) => ({ sparks: visual(id).sparks, th: [...document.querySelectorAll("table.matrix thead th")].map((x) => x.innerText), lines: document.querySelectorAll("table.matrix td.spk svg").length }), MX);
check(spk.sparks.length === 1 && spk.sparks[0].y.name === "Ventas" && spk.th.includes("Ventas por Año") && spk.lines >= 2, "«Crear» añade la columna «Ventas por Año» con una línea por fila y por el total");
check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 2).join(" | "));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
