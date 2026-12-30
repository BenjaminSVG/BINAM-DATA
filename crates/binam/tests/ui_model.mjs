// Vista Modelo (paridad con Desktop 2.158): node ui_model.mjs <url> <outdir>
// cinta, panel Propiedades de relación, interruptores de Tarjetas, línea al pasar el ratón.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
// los 400 de /api/query al dejar la relación inactiva (visuales sin ruta de filtro) son legítimos
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", e.stack); });
p.on("response", (r) => r.status() >= 400 && console.log("HTTP", r.status(), r.request().method(), r.url()));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 600) => p.waitForTimeout(ms);

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
await p.locator('#leftnav [data-view="model"]').click(); await settle(1200);

/* ---- (2) cinta ---- */
check(JSON.stringify(await p.locator("#menutabs .mt").allInnerTexts()) === JSON.stringify(["Archivo", "Inicio", "Ayuda"]), "cinta de Modelo: pestañas Archivo, Inicio, Ayuda");
const groups = await p.locator("#ribbon .rgroup .rg-name").allInnerTexts();
check(JSON.stringify(groups) === JSON.stringify(["Portapapeles", "Datos", "Consultas", "Relaciones", "Cálculos", "Parámetros", "Seguridad", "Preguntas y respuestas"]), "grupos de la cinta Inicio: " + groups.join(", "));
const labs = (await p.locator("#ribbon .rbtn").evaluateAll((e) => e.map((x) => x.getAttribute("aria-label")))).join("|");
for (const l of ["Obtener datos", "Transformar datos", "Actualizar", "Administrar relaciones", "Nueva medida", "Nueva columna", "Nueva tabla", "Grupo de cálculo", "Parámetro nuevo", "Administrar roles", "Ver como", "Configuración de Preguntas y respuestas", "Lenguaje", "Esquema lingüístico"])
  check(labs.includes(l), "cinta: botón «" + l + "»");

/* ---- (3) interruptores de Tarjetas ---- */
const cardsTxt = await p.locator("#propbody").innerText();
check(/Tarjetas/.test(cardsTxt) && /Mostrar base de datos en el encabezado/.test(cardsTxt), "panel sin selección: sección Tarjetas");
const swi = p.locator("#propbody .pr-sw input");
check((await swi.count()) === 3, "tres interruptores de Tarjetas");
const keyRows = (t) => p.evaluate((t) => document.querySelectorAll(`#mdl-diagram .mcard[data-t="${t}"] .mc-r.key`).length, t);
const rowNames = (t) => p.evaluate((t) => [...document.querySelectorAll(`#mdl-diagram .mcard[data-t="${t}"] .mc-r`)].map((x) => x.dataset.c), t);
// db en el encabezado
check((await p.locator("#mdl-diagram .mc-db").count()) === 0, "base de datos oculta por defecto");
await swi.nth(0).evaluate((e) => e.click()); await settle(300);
check((await p.locator("#mdl-diagram .mc-db").count()) > 0, "interruptor 1: muestra la base de datos en el encabezado");
await p.locator("#propbody .pr-sw input").nth(0).evaluate((e) => e.click()); await settle(300);
check((await p.locator("#mdl-diagram .mc-db").count()) === 0, "interruptor 1 apagado: la oculta");
// anclar campos relacionados
const T = await p.evaluate(() => { const r = S.model.relationships[0]; return { t: r.from[0], c: r.from[1] }; });
const before = await rowNames(T.t);
await p.locator("#propbody .pr-sw input").nth(2).evaluate((e) => e.click()); await settle(300);
const after = await rowNames(T.t), nk = await keyRows(T.t);
check(JSON.stringify(after.slice(0, nk)) === JSON.stringify(after.filter((n) => (before.indexOf(n) >= 0)).slice(0, nk)) && after.slice(0, nk).includes(T.c) && (before.indexOf(T.c) < nk || JSON.stringify(before) !== JSON.stringify(after) || nk === 1), "interruptor 3: los campos relacionados suben a la parte superior");
check(await p.evaluate(([t, n]) => [...document.querySelectorAll(`#mdl-diagram .mcard[data-t="${t}"] .mc-r`)].slice(0, n).every((x) => x.classList.contains("key")), [T.t, nk]), "interruptor 3: las primeras filas son campos clave");
await p.locator("#propbody .pr-sw input").nth(2).evaluate((e) => e.click()); await settle(300);
check(JSON.stringify(await rowNames(T.t)) === JSON.stringify(before), "interruptor 3 apagado: orden original");
// contraer con y sin campos relacionados
await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-c`).click(); await settle(400);
const nCol = await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-r`).count();
check(nCol === nk && nk > 0, "interruptor 2 activo: tarjeta contraída conserva solo los campos relacionados (" + nCol + ")");
await p.locator("#propbody .pr-sw input").nth(1).evaluate((e) => e.click()); await settle(400);
check((await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-r`).count()) === 0, "interruptor 2 apagado: tarjeta contraída sin campos");
await p.locator("#propbody .pr-sw input").nth(1).evaluate((e) => e.click()); await settle(300);
await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-c`).click(); await settle(400);
check((await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-r`).count()) > nk, "expandir restaura todas las filas");
const mb = await p.locator(`#mdl-diagram .mcard[data-t="${T.t}"] .mc-m`).boundingBox();
await p.mouse.click(mb.x + 4, mb.y + 4); await settle(300);
await p.locator(".mdl-menu button", { hasText: "Contraer todo" }).click(); await settle(400);
const ncol = await p.locator("#mdl-diagram .mcard .mc-c[title='Expandir']").count();
check(ncol === (await p.locator("#mdl-diagram .mcard").count()), "Contraer todo contrae todas las tarjetas");
await p.locator("#mdl-diagram .mcard .mc-m").first().click(); await settle(300);
await p.locator(".mdl-menu button", { hasText: "Expandir todo" }).click(); await settle(400);
check((await p.locator("#mdl-diagram .mcard .mc-c[title='Expandir']").count()) === 0, "Expandir todo las expande");

/* ---- (4) línea al pasar el ratón ---- */
const mid = (i) => p.evaluate((i) => { const el = document.querySelector(`#mdl-diagram .rhit[data-i="${i}"]`), l = el.getTotalLength(), pt = el.getPointAtLength(l * 0.5), m = el.getScreenCTM(); return [pt.x * m.a + pt.y * m.c + m.e, pt.x * m.b + pt.y * m.d + m.f]; }, i);
const [hx, hy] = await mid(0);
await p.mouse.move(hx, hy); await settle(200);
const lineCol = await p.evaluate(() => getComputedStyle(document.querySelector("#mdl-diagram .rel.hov path.rline")).stroke);
check(/rgb\(16, 124, 16\)/.test(lineCol), "al pasar el ratón la línea se pinta en verde (" + lineCol + ")");
check((await p.locator("#mdl-diagram .mc-r.hov").count()) === 2, "resalta las 2 columnas clave de la relación");
await p.screenshot({ path: `${out}/model_hover.png` });
await p.mouse.move(5, 500); await settle(200);
check((await p.locator("#mdl-diagram .rel.hov, #mdl-diagram .mc-r.hov").count()) === 0, "al salir se quita el resalte");

/* ---- (1) panel Propiedades de relación ---- */
await p.mouse.click(hx, hy); await settle(500);
const pt = await p.locator("#propbody").innerText();
check(/Relación/.test(pt) && /Cardinality/.test(pt) && /Activar esta relación/.test(pt) && /Dirección de filtro cruzado/.test(pt) && /Aplicar filtro de seguridad en ambas direcciones/.test(pt) && (await p.locator("#pr-rel-apply").count()) === 1, "panel de relación: campos y botón Aplicar cambios");
const order = await p.locator("#propbody .pr-l, #propbody .pr-apply").allInnerTexts();
console.log(JSON.stringify(order));
check(order.join("|") === "Tabla|Columna|Cardinality|Tabla|Columna|Activar esta relación|Dirección de filtro cruzado|Aplicar filtro de seguridad en ambas direcciones|Aplicar cambios", "orden de los campos igual que Desktop");
check(await p.locator("#pr-rel-apply").isDisabled(), "Aplicar cambios desactivado sin cambios");
check((await p.locator("#pr-rel-sec").isDisabled()), "filtro de seguridad desactivado con dirección Único");
const n0 = await p.evaluate(() => S.model.relationships.length);
// cardinalidad 1:1 => dirección Ambos fija
await p.selectOption("#pr-rel-card", "one-one"); await settle(200);
check(!(await p.locator("#pr-rel-apply").isDisabled()) && (await p.locator("#pr-rel-dir").isDisabled()) && (await p.locator("#pr-rel-dir").inputValue()) === "both", "1:1 activa Aplicar cambios y fija dirección en Ambos");
await p.locator("#pr-rel-sec").evaluate((e) => e.click()); await settle(100);
await p.locator("#pr-rel-act").evaluate((e) => e.click()); await settle(100);
await p.click("#pr-rel-apply"); await settle(900);
let r = await p.evaluate(() => { const r = S.model.relationships[S.model.relationships.length - 1]; const x = S.model.relationships.find((q) => q.i === MDL.sel.i) || r; return { n: S.model.relationships.length, both: x.both, active: x.active, card: S.model.meta.rels[`${x.from[0]}[${x.from[1]}]>${x.to[0]}[${x.to[1]}]`], sel: MDL.sel }; });
check(r.n === n0 && r.both === true && r.active === false && r.card && r.card.card === "one-one" && r.card.sec === true, "Aplicar: 1:1, bidireccional, inactiva y filtro de seguridad guardados " + JSON.stringify(r.card));
check(await p.locator(".mlines .rel.off").count() >= 1, "la línea inactiva se dibuja discontinua");
// volver a varios a uno, activa, dirección Ambos
await p.selectOption("#pr-rel-card", "many-one"); await settle(100);
await p.selectOption("#pr-rel-dir", "single"); await p.locator("#pr-rel-act").evaluate((e) => e.click());
await p.click("#pr-rel-apply"); await settle(900);
r = await p.evaluate(() => { const x = S.model.relationships[MDL.sel.i]; return { both: x.both, active: x.active, card: S.model.meta.rels[`${x.from[0]}[${x.from[1]}]>${x.to[0]}[${x.to[1]}]`] }; });
check(r.both === false && r.active === true && r.card.card === "many-one" && !r.card.sec, "Aplicar: vuelve a varios a uno, única y activa");
// cambiar de columna
const cols = await p.locator("#pr-rel-c0 option").allInnerTexts();
await p.selectOption("#pr-rel-c0", cols[cols.length - 1]); await p.click("#pr-rel-apply"); await settle(900);
check(await p.evaluate((c) => S.model.relationships[MDL.sel.i].from[1] === c, cols[cols.length - 1]) || cols.length === 1, "cambiar la columna de origen se aplica al motor");

await p.screenshot({ path: `${out}/model_rel_panel.png` });
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await ctx.close(); await b.close();
