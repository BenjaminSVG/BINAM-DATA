// Grupos de cálculo en la UI (notes/17-grupos-calculo-medido.md): botón de la Vista de modelo, aviso de medidas implícitas, editor (elementos, DAX,
// reorden, precedencia, formato dinámico), panel Datos, segmentador/matriz, eliminación y persistencia: node ui_calcgroup.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { if (/\/(hier|meta)\.js/.test(e.stack || "")) return; /* script ajeno en curso */ errors.push(String(e)); console.log("PAGEERR", e.stack); });
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const model = async () => (await p.request.get(url + "/api/model")).json();
const dax = async (q) => (await (await p.request.post(url + "/api/dax", { data: { query: q } })).json()).results?.[0];

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });

/* ---- Vista de modelo: el botón ya no es stub ---- */
await p.locator('#leftnav [data-view="model"]').click(); await settle(1000);
const btn = p.locator('#ribbon [data-act="newcalcgroup"]');
check((await btn.count()) === 1 && /Grupo de\s*cálculo/.test(await btn.innerText()), "Vista de modelo > Inicio > Cálculos: «Grupo de cálculo» con acción propia (ya no es stub)");
check((await p.locator('#ribbon [data-act="na:Grupo de cálculo"]').count()) === 0, "no queda el botón deshabilitado");

/* ---- aviso de medidas implícitas (texto medido en Desktop 2.159) ---- */
await btn.click();
await p.waitForSelector('.mdl-modal[aria-label="Este cambio desaconsejará las medidas implícitas"]');
const t0 = await p.locator(".cg-confirm").innerText();
check(/Este cambio desaconsejará las medidas implícitas/.test(t0) && /Al agregar un grupo de cálculo, se desaconsejarán las medidas implícitas en este modelo\. Esto significa que tendrás que crear medidas explícitas para agregar columnas de datos\./.test(t0), "aviso con el texto de Desktop");
check((await p.locator("#cg-yes").innerText()) === "Sí" && (await p.locator("#cg-no").innerText()) === "Cancelar", "botones «Sí» y «Cancelar»");
await p.click("#cg-no"); await settle(300);
check((await model()).calcgroups.length === 0 && (await p.locator(".cg-confirm").count()) === 0, "Cancelar no crea nada");

/* ---- crear: nombres y elemento por defecto de Desktop ---- */
await btn.click(); await p.click("#cg-yes");
await p.waitForSelector(".cg-dlg"); await settle(400);
let m = await model();
const g0 = m.calcgroups[0];
check(m.calcgroups.length === 1 && g0.table === "Grupo de cálculo" && g0.column === "Columna de grupo de cálculo" && g0.precedence === 0, "grupo «Grupo de cálculo», columna «Columna de grupo de cálculo», precedencia 0");
check(g0.items.length === 1 && g0.items[0].name === "Elemento de cálculo" && g0.items[0].expr === "SELECTEDMEASURE()", "elemento «Elemento de cálculo» = SELECTEDMEASURE()");
check(m.meta.discourageImplicit === true, "el primer grupo marca «desaconsejar medidas implícitas»");
const tb = m.tables.find((x) => x.name === "Grupo de cálculo");
check(!!tb && tb.rows === 1 && tb.columns.map((c) => c.name).join("|") === "Columna de grupo de cálculo|Ordinal" && m.meta.cols["Grupo de cálculo[Ordinal]"].hidden === true, "tabla con la columna del grupo y «Ordinal» oculta");
check(/Grupo de cálculo/.test(await p.locator(".cg-dlg .md-h").innerText()) && (await p.inputValue("#cg-name")) === "Grupo de cálculo" && (await p.inputValue("#cg-col")) === "Columna de grupo de cálculo" && (await p.inputValue("#cg-prec")) === "0", "el editor se abre con nombre, columna y precedencia");
check((await p.inputValue("#cg-iname")) === "Elemento de cálculo" && (await p.inputValue("#cg-expr")) === "SELECTEDMEASURE()" && !(await p.locator("#cg-dyn").isChecked()) && (await p.locator("#cg-dynl").innerText()) === "No", "elemento seleccionado: expresión y «Cadena de formato dinámico: No»");

/* ---- elementos: nuevo (nombres «… 2», «… 3»), renombrar, DAX, formato dinámico ---- */
await p.click("#cg-add"); await p.click("#cg-add");
check(JSON.stringify(await p.locator("#cg-items .cg-pick").allInnerTexts()) === JSON.stringify(["Elemento de cálculo", "Elemento de cálculo 2", "Elemento de cálculo 3"]), "«+ Nuevo elemento de cálculo» nombra «Elemento de cálculo 2», «… 3» (como Desktop)");
await p.locator("#cg-items .cg-pick").nth(1).click();
await p.fill("#cg-iname", "Doble"); await p.fill("#cg-expr", "SELECTEDMEASURE() * 2");
await p.check("#cg-dyn");
check((await p.inputValue("#cg-fmt")) === '""' && (await p.locator("#cg-dynl").innerText()) === "Sí", "al activar el formato dinámico la cadena empieza en \"\" (como Desktop)");
await p.fill("#cg-fmt", 'IF(ISSELECTEDMEASURE([Unidades]), "#,0 ""u""", SELECTEDMEASUREFORMATSTRING())');
await p.locator("#cg-items .cg-pick").nth(2).click();
await p.fill("#cg-iname", "Nombrado");
await p.fill("#cg-expr", 'IF(SELECTEDMEASURENAME() = "Unidades", SELECTEDMEASURE() * 10, IF(ISSELECTEDMEASURE([Margen], [Margen %]), -SELECTEDMEASURE(), SELECTEDMEASURE()))');
check(JSON.stringify(await p.locator("#cg-items .cg-pick").allInnerTexts()) === JSON.stringify(["Elemento de cálculo", "Doble", "Nombrado"]), "renombrar actualiza la lista");

/* reordenar (Nombrado antes que Doble) y precedencia */
await p.locator('#cg-items .cg-it[data-item="Nombrado"]').first().locator(".cg-up").click();
check(JSON.stringify(await p.locator("#cg-items .cg-pick").allInnerTexts()) === JSON.stringify(["Elemento de cálculo", "Nombrado", "Doble"]), "↑ reordena los elementos");
await p.fill("#cg-prec", "3");
await p.click("#cg-apply"); await settle(600);
m = await model();
const g1 = m.calcgroups[0];
check(g1.precedence === 3 && g1.items.map((i) => i.name).join("|") === "Elemento de cálculo|Nombrado|Doble", "Aplicar guarda precedencia y orden");
check(g1.items[2].fmt === 'IF(ISSELECTEDMEASURE([Unidades]), "#,0 ""u""", SELECTEDMEASUREFORMATSTRING())' && g1.items[1].fmt === null && g1.items[2].expr === "SELECTEDMEASURE() * 2", "expresión DAX y cadena de formato dinámico guardadas");
check((await dax('EVALUATE ROW("a", CALCULATE([Unidades], \'Grupo de cálculo\'[Columna de grupo de cálculo] = "Doble"), "b", [Unidades], "c", CALCULATE([Unidades], \'Grupo de cálculo\'[Columna de grupo de cálculo] = "Nombrado"))')).rows[0].join("|") ===
  await (async () => { const u = (await dax('EVALUATE ROW("u", [Unidades])')).rows[0][0]; return [2 * u, u, 10 * u].join("|"); })(), "los elementos evalúan: Doble = 2x, Nombrado = 10x (SELECTEDMEASURENAME dentro del elemento)");
const ev = await dax('EVALUATE ROW("m", CALCULATE([Margen], \'Grupo de cálculo\'[Columna de grupo de cálculo] = "Nombrado"), "n", [Margen])');
check(ev.rows[0][0] === -ev.rows[0][1], "ISSELECTEDMEASURE([Margen], …) dentro del elemento: Margen sale negado");
const info = await dax('EVALUATE SELECTCOLUMNS(INFO.CALCULATIONITEMS(), "n", [Name], "f", [FormatStringDefinitionID], "o", [Ordinal])');
check(info.rows.map((r) => r[0]).join("|") === "Elemento de cálculo|Nombrado|Doble" && info.rows[0][1] === null && info.rows[2][1] !== null && info.rows[2][2] === 2, "INFO.CALCULATIONITEMS: orden y FormatStringDefinitionID");

/* ---- validaciones ---- */
await p.locator("#cg-items .cg-pick").nth(2).click();
await p.fill("#cg-iname", "nombrado");
await p.click("#cg-apply"); await settle(300);
check(/ya existe un elemento de cálculo/.test(await p.locator("#cg-err").innerText()), "nombre de elemento repetido: error en el editor");
await p.fill("#cg-iname", "Doble"); await p.fill("#cg-expr", "SELECTEDMEASURE( +");
await p.click("#cg-apply"); await settle(300);
check(/DAX inválido/.test(await p.locator("#cg-err").innerText()), "DAX inválido: error en el editor");
await p.fill("#cg-expr", "SELECTEDMEASURE() * 2");
await p.fill("#cg-fmt", "IF(");
await p.click("#cg-apply"); await settle(300);
check(/Cadena de formato dinámico inválida/.test(await p.locator("#cg-err").innerText()), "formato dinámico inválido: error en el editor");
await p.fill("#cg-fmt", 'IF(ISSELECTEDMEASURE([Unidades]), "#,0 ""u""", SELECTEDMEASUREFORMATSTRING())');
await p.click("#cg-apply"); await settle(400);
check((await p.locator("#cg-err").isHidden()), "corregido, se aplica sin error");
await p.click("#cg-close"); await settle(300);

/* ---- panel Datos: icono y lápiz, Ordinal oculta ---- */
await p.locator('#leftnav [data-view="report"]').click(); await settle(800);
const tbl = p.locator("#fieldtree .tbl.calcgroup", { hasText: "Grupo de cálculo" });
check((await tbl.count()) === 1 && (await tbl.locator(".cg-edit").count()) === 1, "panel Datos: la tabla del grupo se marca y lleva «Editar grupo de cálculo»");
await tbl.locator(".thead").click(); await settle(200);
check((await tbl.locator(".field .fname").allInnerTexts()).join("|") === "Columna de grupo de cálculo", "el panel Datos solo muestra la columna del grupo (Ordinal oculta)");

/* ---- segmentador y tarjeta: elegir un elemento cambia la medida; matriz con el grupo en columnas y formato dinámico ---- */
const base = (await dax('EVALUATE ROW("u", [Unidades])')).rows[0][0];
const ids = await p.evaluate(() => {
  const col = { table: "Grupo de cálculo", column: "Columna de grupo de cálculo" };
  const sl = addVisual("slicer"); addField({ kind: "column", ...col, type: "text" }, sl); sl.format = { ...sl.format, slicer: { ...(sl.format.slicer || {}), style: "list" } };
  const cd = addVisual("card"); addField({ kind: "measure", name: "Unidades" }, cd);
  cd.format.numbers = { ...cd.format.numbers, units: "none" };
  const mx = addVisual("matrix");
  addField({ kind: "column", table: "Productos", column: "Categoria", type: "text" }, mx);
  mx.fields.series = [{ ...col }];
  addField({ kind: "measure", name: "Unidades" }, mx);
  saveReport(); renderCanvas(); renderViz();
  return { sl: sl.id, cd: cd.id, mx: mx.id };
});
await settle(1500);
await p.waitForSelector(`.visual[data-id="${ids.sl}"] .sl-items label`, { timeout: 15000 });
const slItems = await p.locator(`.visual[data-id="${ids.sl}"] .sl-items label`).allInnerTexts();
check(JSON.stringify(slItems.map((x) => x.trim())) === JSON.stringify(["Elemento de cálculo", "Nombrado", "Doble"]), "segmentador sobre la columna del grupo: lista los elementos en su orden " + JSON.stringify(slItems));
const cardTxt = async () => (await p.locator(`.visual[data-id="${ids.cd}"] .card-val`).innerText()).replace(/\s/g, "");
const c0 = await cardTxt();
await p.evaluate((id) => { const v = visual(id); v.selected = ["Nombrado"]; saveReport(); refreshOthers(v); }, ids.sl);
await settle(1500);
const c1 = await cardTxt();
check(c0.replace(/\D/g, "") === String(base) && c1.replace(/\D/g, "") === String(10 * base), `la tarjeta cambia al elegir «Nombrado» (${c0} → ${c1})`);
await p.evaluate((id) => { const v = visual(id); v.selected = []; saveReport(); refreshOthers(v); }, ids.sl);
await settle(800);
const mtx = await p.locator(`.visual[data-id="${ids.mx}"] table`).innerText();
const heads = await p.locator(`.visual[data-id="${ids.mx}"] thead th`).allInnerTexts();
check(heads.includes("Elemento de cálculo") && heads.includes("Nombrado") && heads.includes("Doble") && heads.indexOf("Nombrado") < heads.indexOf("Doble"), "matriz con el grupo en columnas: un encabezado por elemento, en su orden");
const cells = await p.locator(`.visual[data-id="${ids.mx}"] tbody tr`).first().locator("td").allInnerTexts();
const di = heads.indexOf("Doble");
check(cells.length >= 4 && /\su$/.test(cells[di].trim()) && !/\su$/.test(cells[di - 1].trim()) && !/\su$/.test((cells[di + 1] || "").trim()), `formato dinámico en la celda de «Doble» («${cells[di]}») y no en las demás («${cells[di - 1]}», «${cells[di + 1] || ""}»)`);
await p.screenshot({ path: out + "/calcgroup.png" });

/* ---- segundo grupo: sin aviso, precedencia = máxima + 1, nombre «Grupo de cálculo 2» ---- */
await p.locator('#leftnav [data-view="model"]').click(); await settle(500);
await p.locator('#ribbon [data-act="newcalcgroup"]').click();
await p.waitForSelector(".cg-dlg"); await settle(400);
check((await p.locator(".cg-confirm").count()) === 0, "con un grupo ya creado no vuelve el aviso");
m = await model();
check(m.calcgroups.length === 2 && m.calcgroups[0].table === "Grupo de cálculo 2" && m.calcgroups[1].table === "Grupo de cálculo" && m.calcgroups[0].precedence === 4, "segundo grupo «Grupo de cálculo 2» con precedencia = máxima + 1 (4); el modelo lista primero el de mayor precedencia");
await p.fill("#cg-prec", "9"); await p.fill("#cg-iname", "Mas"); await p.fill("#cg-expr", "SELECTEDMEASURE() + 1");
await p.fill("#cg-name", "Ajuste");
await p.click("#cg-apply"); await settle(500);
m = await model();
check(m.calcgroups[0].table === "Ajuste" && m.calcgroups[0].precedence === 9 && !m.tables.some((t) => t.name === "Grupo de cálculo 2"), "renombrar el grupo y cambiar su precedencia (la tabla se renombra)");
const nest = await dax('EVALUATE ROW("x", CALCULATE([Unidades], \'Grupo de cálculo\'[Columna de grupo de cálculo] = "Doble", Ajuste[Columna de grupo de cálculo] = "Mas"))');
check(nest.rows[0][0] === 2 * base + 1, "precedencia: el grupo de mayor precedencia va por fuera (2m + 1)");
await p.click("#cg-close");

/* ---- persistencia en el proyecto ---- */
const prj = await (await p.request.get(url + "/api/project")).json();
check(prj.calc_groups["Grupo de cálculo"].prec === 3 && prj.calc_groups["Grupo de cálculo"].items.Doble.fmt.includes("#,0") && prj.calc_groups.Ajuste.prec === 9, "GET /api/project conserva calc_groups con precedencia y formato dinámico");
await p.request.post(url + "/api/project", { data: prj });
m = await model();
check(m.calcgroups.length === 2 && m.calcgroups[1].items.find((i) => i.name === "Doble").fmt.includes("SELECTEDMEASUREFORMATSTRING"), "al reabrir el proyecto los grupos y sus formatos siguen");

/* ---- lápiz del panel Datos y eliminación (dos pasos) ---- */
await p.reload(); await p.waitForSelector("#menutabs .mt"); await settle(1500);
await p.locator('#leftnav [data-view="report"]').click(); await settle(500);
await p.locator('#fieldtree .tbl.calcgroup:has-text("Ajuste") .cg-edit').click();
await p.waitForSelector(".cg-dlg");
check((await p.inputValue("#cg-name")) === "Ajuste" && (await p.inputValue("#cg-prec")) === "9", "el lápiz del panel Datos abre el editor del grupo");
await p.click("#cg-del");
check((await model()).calcgroups.length === 2 && /Confirmar/.test(await p.locator("#cg-del").innerText()), "Eliminar pide confirmación antes de borrar");
await p.click("#cg-del"); await settle(600);
m = await model();
check(m.calcgroups.length === 1 && !m.tables.some((t) => t.name === "Ajuste") && (await p.locator(".cg-dlg").count()) === 0, "Eliminar quita el grupo y su tabla");
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} pass, ${fail} fail`);
await b.close();
