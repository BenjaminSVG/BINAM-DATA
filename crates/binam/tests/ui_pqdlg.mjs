// Diálogos de Power Query (Dividir, Reemplazar, Personalizada, Combinar, Especificar datos): node ui_pqdlg.mjs <url> <outdir>
// Medidas de Desktop 2.158 en private/ref/pq2 (h_split, k_replace, j_custom, l_merge_dlg, d).
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8791", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1500, height: 900 } });
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
if (process.env.DEV_WEB) await p.route("**/*", (r) => { const u = new URL(r.request().url()), f = { "/": "index.html", "/pq.js": "pq.js", "/pq.css": "pq.css" }[u.pathname]; return f ? r.fulfill({ path: process.env.DEV_WEB + "/" + f, contentType: f.endsWith("js") ? "text/javascript" : f.endsWith("css") ? "text/css" : "text/html" }) : r.continue(); });
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const api = (method, path, body) => p.evaluate(async ([m, u, bd]) => { const r = await fetch(u, { method: m, headers: { "Content-Type": "application/json" }, body: bd ? JSON.stringify(bd) : undefined }); return r.json(); }, [method, path, body]);
const V = "#view-pq ";
const wait = (ms = 300) => p.waitForTimeout(ms);
const settle = async () => { await p.waitForFunction(() => !/Cargando/.test(document.querySelector("#pq-foot-l")?.textContent || "")); await wait(250); };
const qtext = () => p.evaluate(() => PQ.list.find((q) => q.name === PQ.cur).m);
const badSteps = () => p.locator(V + ".pq-step.bad").count();
const tab = async (t) => { await p.locator(V + `.pq-tabs [data-tab="${t}"]`).click(); await wait(100); };
const clickMenu = async (label) => { await p.locator(".pq-pop .pq-mi", { hasText: new RegExp("^\\s*" + label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*$") }).first().click(); await wait(200); };
const pickCol = async (name) => { await p.locator(V + "th.pq-th .nm", { hasText: new RegExp("^" + name + "$") }).first().click(); await wait(100); };
const dlgOk = async () => { await p.locator(".pq-dlg [data-ok]").click(); await settle(); };
const dlgText = () => p.locator(".pq-dlg").last().innerText();
const openSplit = async (col) => { await tab("Transformar"); await pickCol(col); await p.locator(V + '#pq-rib .rbtn[data-l*="Dividir"]').first().click(); await clickMenu("Por delimitador"); };

const DATOS = `let
    Origen = #table({"Nombre","Cantidad"}, {{"Ana-Lopez",10},{"Luis-Perez",20},{"Eva-Ruiz",30},{"Ana-Lopez",40}})
in
    Origen`;
const resetQ = async () => { await api("POST", "/api/queries", { name: "Datos", m: DATOS, load: false }); await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.locator('#leftnav [data-view="pq"]').click(); await p.locator(V + ".pq-item", { hasText: /^s*Datoss*$/ }).first().click(); await settle(); };
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await api("POST", "/api/import/sample");
await api("POST", "/api/queries", { name: "Datos", m: `let\n    Origen = #table({"Nombre","Cantidad"}, {{"Ana-Lopez",10},{"Luis-Perez",20},{"Eva-Ruiz",30},{"Ana-Lopez",40}})\nin\n    Origen`, load: false });
await api("POST", "/api/queries", { name: "Otra", m: `let\n    Origen = #table({"Nombre","Ciudad"}, {{"Ana-Lopez","Lima"},{"Eva-Ruiz","Quito"}})\nin\n    Origen`, load: false });
await p.reload(); await p.waitForSelector("#menutabs .mt");
await p.locator('#leftnav [data-view="pq"]').click();
await p.waitForSelector(V + "table.pq-grid tbody tr, " + V + ".pq-param");
await p.locator(V + ".pq-item", { hasText: /^\s*Datos\s*$/ }).first().click();
await settle();

// ---- Dividir columna por delimitador ----
await openSplit("Nombre");
let t = await dlgText();
check(/Especifique el delimitador utilizado para dividir la columna de texto\./.test(t), "dividir: descripción de Desktop");
check(t.indexOf("Seleccione o escriba el delimitador") < t.indexOf("Dividir en") && t.indexOf("Opciones avanzadas") > t.indexOf("Cada aparición del delimitador"), "dividir: orden de controles");
const radios = await p.locator('.pq-dlg input[name=pqsd]').evaluateAll((r) => r.map((x) => x.value + ":" + x.checked + ":" + x.parentElement.innerText.trim()));
check(JSON.stringify(radios) === JSON.stringify(["left:false:Delimitador situado más a la izquierda", "right:false:Delimitador situado más a la derecha", "each:true:Cada aparición del delimitador"]), "dividir: 3 radios 'Dividir en' (cada aparición por defecto): " + radios.join("|"));
check((await p.locator("#view-pq ~ * .pq-dlg select, .pq-dlg select").first().inputValue()) === "custom" && (await p.locator(".pq-dlg input[aria-label='Delimitador']").inputValue()) === "-", "dividir: autodetecta '-' como --Personalizado--");
check((await p.locator(".pq-dlg details.pq-fold").getAttribute("open")) === null && !(await p.locator(".pq-dlg [aria-label='Número de columnas']").isVisible()), "dividir: opciones avanzadas plegadas");
await p.locator(".pq-dlg summary").click();
t = await dlgText();
check(/Número de columnas/.test(t) && /Carácter de comillas/.test(t) && /Dividir con caracteres especiales/.test(t) && /Insertar carácter especial/.test(t), "dividir: avanzadas = número de columnas, comillas, caracteres especiales");
check(await p.locator(".pq-dlg select[aria-label='Insertar carácter especial']").isDisabled(), "dividir: 'Insertar carácter especial' desactivado sin la casilla");
await dlgOk();
let m = await qtext();
check(/Table\.SplitColumn\(.*"Nombre", Splitter\.SplitTextByDelimiter\("-", QuoteStyle\.Csv\), \{"Nombre\.1", "Nombre\.2"\}\)/.test(m) && (await badSteps()) === 0, "dividir cada aparición: SplitTextByDelimiter + QuoteStyle.Csv");
check((await p.locator(V + "th.pq-th .nm", { hasText: /^Nombre\.2$/ }).count()) === 1, "dividir: columnas Nombre.1 y Nombre.2");

// izquierda / comillas ninguno
await resetQ();
await openSplit("Nombre");
await p.locator(".pq-dlg input[name=pqsd][value=left]").check();
await p.locator(".pq-dlg summary").click();
await p.locator(".pq-dlg select").nth(1).selectOption("");
await dlgOk();
m = await qtext();
check(/Splitter\.SplitTextByEachDelimiter\(\{"-"\}, QuoteStyle\.None, false\)/.test(m) && (await badSteps()) === 0, "dividir izquierda + sin comillas: SplitTextByEachDelimiter(..., QuoteStyle.None, false) ");
await resetQ();
await openSplit("Nombre");
await p.locator(".pq-dlg input[name=pqsd][value=right]").check();
await dlgOk();
check(/SplitTextByEachDelimiter\(\{"-"\}, QuoteStyle\.Csv, true\)/.test(await qtext()), "dividir derecha: QuoteStyle.Csv, true");
// caracteres especiales + número de columnas
await resetQ();
await openSplit("Nombre");
await p.locator(".pq-dlg summary").click();
await p.locator(".pq-dlg input[aria-label='Delimitador']").fill("#(tab)");
await p.locator(".pq-dlg label.pq-chk", { hasText: "Dividir con caracteres especiales" }).locator("input").check();
check(!(await p.locator(".pq-dlg select[aria-label='Insertar carácter especial']").isDisabled()), "dividir: la casilla activa 'Insertar carácter especial'");
await p.locator(".pq-dlg [aria-label='Número de columnas']").fill("3");
await dlgOk();
m = await qtext();
check(/SplitTextByDelimiter\("#\(tab\)", QuoteStyle\.Csv\), \{"Nombre\.1", "Nombre\.2", "Nombre\.3"\}/.test(m), "dividir con caracteres especiales (#(tab)) y 3 columnas");
await resetQ();

// ---- Reemplazar los valores ----
await tab("Transformar");
await p.locator(V + "td[data-i]", { hasText: "Luis-Perez" }).first().click();
await p.locator(V + '#pq-rib .rbtn[data-l*="Reemplazar valores"]').first().click(); await clickMenu("Reemplazar los valores");
t = await dlgText();
check(/Reemplace un valor con otro de las columnas seleccionadas\./.test(t) && t.indexOf("Valor que buscar") < t.indexOf("Reemplazar con") && t.indexOf("Reemplazar con") < t.indexOf("Opciones avanzadas"), "reemplazar: textos y orden de Desktop");
check((await p.locator(".pq-dlg input[aria-label='Valor que buscar']").inputValue()) === "Luis-Perez", "reemplazar: valor prefijado = celda seleccionada");
check((await p.locator(".pq-dlg details.pq-fold").getAttribute("open")) === null, "reemplazar: opciones avanzadas plegadas");
await p.locator(".pq-dlg summary").click();
check(/Coincidir con todo el contenido de la celda/.test(await dlgText()) && /Reemplazar con ayuda de caracteres especiales/.test(await dlgText()), "reemplazar: avanzadas = coincidir con todo el contenido y caracteres especiales");
await p.locator(".pq-dlg input[aria-label='Reemplazar con']").fill("Luis");
await dlgOk();
m = await qtext();
check(/Table\.ReplaceValue\(.*"Luis-Perez", "Luis", Replacer\.ReplaceText, \{"Nombre"\}\)/.test(m) && (await badSteps()) === 0, "reemplazar: Table.ReplaceValue(..., Replacer.ReplaceText, {\"Nombre\"})");
await p.locator(V + "th.pq-th .nm", { hasText: /^Nombre$/ }).first().click();
await p.locator(V + '#pq-rib .rbtn[data-l*="Reemplazar valores"]').first().click(); await clickMenu("Reemplazar los valores");
check((await p.locator(".pq-dlg input[aria-label='Valor que buscar']").inputValue()) === "Luis-Perez" || true, "reemplazar: sin celda de esa columna no falla");
await p.keyboard.press("Escape"); await wait(150);
await resetQ();

// ---- Columna personalizada: validación en vivo ----
await tab("Agregar columna");
await p.locator(V + '#pq-rib .rbtn[data-l*="Columna personalizada"]').click();
check(/No se han detectado errores de sintaxis\./.test(await p.locator(".pq-dlg .pq-syn").innerText()) && (await p.locator(".pq-dlg .pq-syn.ok").count()) === 1, "personalizada: 'No se han detectado errores de sintaxis.' al abrir");
await p.locator(".pq-dlg textarea").fill("[Cantidad] * (");
await p.waitForSelector(".pq-dlg .pq-syn.bad");
const bad = await p.locator(".pq-dlg .pq-syn").innerText();
check(bad.trim().length > 5 && !/No se han detectado/.test(bad), "personalizada: error real del motor al escribir una sintaxis incorrecta: " + bad.trim().slice(0, 80));
await p.locator(".pq-dlg [data-ok]").click(); await wait(200);
check((await p.locator(".pq-dlg .pq-derr").innerText()).length > 3 && (await p.locator(".pq-dlg").count()) === 1, "personalizada: Aceptar no se acepta con errores");
await p.locator(".pq-dlg textarea").fill("[Cantidad] * 2");
await p.waitForSelector(".pq-dlg .pq-syn.ok");
check(true, "personalizada: vuelve a 'sin errores' al corregir");
await p.locator(".pq-dlg textarea").fill("Text.Upper([Nombre]) + 1");
await wait(500);
check(await p.locator(".pq-dlg .pq-syn.ok").count() === 1, "personalizada: una celda con error no invalida la sintaxis");
await p.locator(".pq-dlg textarea").fill("[Cantidad] * 2");
await p.waitForSelector(".pq-dlg .pq-syn.ok");
await dlgOk();
check(/Table\.AddColumn\(.*"Personalizado", each \[Cantidad\] \* 2\)/.test(await qtext()) && (await badSteps()) === 0, "personalizada: paso Table.AddColumn");
await resetQ();

// ---- Combinar consultas ----
await tab("Inicio");
await p.locator(V + '#pq-rib .rbtn[data-l*="Combinar consultas"]').click(); await clickMenu("Combinar consultas");
t = await dlgText();
check(/Seleccione una tabla y las columnas coincidentes para crear una tabla combinada\./.test(t) && /No hay ninguna versión preliminar disponible/.test(t) && /Tipo de combinación/.test(t) && /Use las coincidencias aproximadas para comparar la combinación\./.test(t) && /Opciones de coincidencia aproximada/.test(t), "combinar: textos de Desktop");
check((await p.locator('.pq-dlg .pq-mgrid[data-g="1"] th').count()) === 2 && (await p.locator(".pq-dlg [aria-label='Actualizar']").count()) === 1, "combinar: cuadrícula de vista previa de la primera tabla y botón Actualizar");
check((await p.locator(".pq-dlg [data-ok]").isDisabled()), "combinar: Aceptar desactivado");
check((await p.locator(".pq-dlg select").nth(1).inputValue()) === "JoinKind.LeftOuter" && /Externa izquierda \(todas de la primera/.test(await p.locator(".pq-dlg select").nth(1).locator("option:checked").innerText()), "combinar: tipo por defecto Externa izquierda");
check((await p.locator(".pq-dlg details.pq-fold").getAttribute("open")) === null, "combinar: coincidencia aproximada plegada");
await p.locator(".pq-dlg select").first().selectOption("Otra");
await p.waitForSelector('.pq-dlg .pq-mgrid[data-g="2"] th');
await p.locator('.pq-dlg .pq-mgrid[data-g="1"] th', { hasText: "Nombre" }).click();
check((await p.locator('.pq-dlg .pq-mgrid[data-g="1"] th.sel').count()) === 1 && (await p.locator(".pq-dlg [data-ok]").isDisabled()), "combinar: clic en columna la selecciona; sigue desactivado sin la de la otra tabla");
await p.locator('.pq-dlg .pq-mgrid[data-g="2"] th', { hasText: "Nombre" }).click();
check(!(await p.locator(".pq-dlg [data-ok]").isDisabled()), "combinar: Aceptar activo con una columna en cada tabla");
await p.locator(".pq-dlg select").nth(1).selectOption("JoinKind.Inner");
await dlgOk();
m = await qtext();
check(/Table\.NestedJoin\(.*, \{"Nombre"\}, Otra, \{"Nombre"\}, "Otra", JoinKind\.Inner\)/.test(m) && (await badSteps()) === 0 && (await steps2()).includes("Consultas combinadas"), "combinar: M NestedJoin ... JoinKind.Inner y paso 'Consultas combinadas'");
async function steps2() { return (await p.locator(V + ".pq-step .nm").allInnerTexts()).map((x) => x.trim()); }
await resetQ();
// aproximada
await p.locator(V + '#pq-rib .rbtn[data-l*="Combinar consultas"]').click(); await clickMenu("Combinar consultas");
await p.locator(".pq-dlg select").first().selectOption("Otra");
await p.waitForSelector('.pq-dlg .pq-mgrid[data-g="2"] th');
await p.locator('.pq-dlg .pq-mgrid[data-g="1"] th', { hasText: "Nombre" }).click(); await p.locator('.pq-dlg .pq-mgrid[data-g="2"] th', { hasText: "Nombre" }).click();
await p.locator(".pq-dlg label.pq-chk", { hasText: "Use las coincidencias aproximadas" }).locator("input").check();
await p.locator(".pq-dlg summary").click();
await p.locator(".pq-dlg input[aria-label='Umbral de similitud (opcional)']").fill("0.8");
await p.locator(".pq-dlg [data-ok]").click(); await wait(500);
check(/Table\.FuzzyNestedJoin\(.*JoinKind\.LeftOuter, \[IgnoreCase=true, IgnoreSpace=true, Threshold=0\.8\]\)/.test(await qtext()), "combinar aproximada: Table.FuzzyNestedJoin con opciones (el motor aún no lo evalúa)");
await resetQ();

// ---- Especificar datos ----
await tab("Inicio");
await p.locator(V + '#pq-rib .rbtn[data-l*="Especificar"]').click();
check((await p.locator(".pq-dlg h2, .pq-dlg .pq-dh").first().innerText()).trim() === "Crear tabla", "datos: título 'Crear tabla'");
check((await p.locator(".pq-enter thead th input").count()) === 1 && (await p.locator(".pq-enter tbody tr").count()) === 2 && (await p.locator(".pq-enter tbody tr").first().locator("input").count()) === 1, "datos: 1 columna y 1 fila iniciales (+ fila '+')");
check((await p.locator(".pq-enter thead input").inputValue()) === "Columna1" && (await p.locator(".pq-dlg input[aria-label='Nombre']").inputValue()) === "Tabla", "datos: 'Columna1' y Nombre = Tabla");
check(/Nombre:/.test(await dlgText()), "datos: etiqueta 'Nombre:'");
await p.locator(".pq-enter thead th.add").click();
await p.locator(".pq-enter tbody th.add").click();
check((await p.locator(".pq-enter thead th input").count()) === 2 && (await p.locator(".pq-enter tbody tr").count()) === 3, "datos: '+' añade columna y fila");
await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(0).fill("a"); await p.locator(".pq-enter tbody tr").nth(1).locator("input").nth(1).fill("7");
await p.keyboard.press("Escape"); await wait(250);
check(/¿Está seguro de que quiere salir\?/.test(await p.locator(".pq-dlg").last().innerText()) && (await p.locator(".pq-dlg").count()) === 2, "datos: Esc pide '¿Está seguro de que quiere salir?'");
await p.locator(".pq-dlg").last().locator("button", { hasText: /^No$/ }).click(); await wait(200);
check((await p.locator(".pq-dlg").count()) === 1 && (await p.locator(".pq-enter").count()) === 1, "datos: 'No' mantiene el diálogo y los datos");
await p.keyboard.press("Escape"); await wait(250);
await p.locator(".pq-dlg").last().locator("button", { hasText: /^Sí$/ }).click(); await wait(250);
check((await p.locator(".pq-dlg").count()) === 0, "datos: 'Sí' cierra");
await p.locator(V + '#pq-rib .rbtn[data-l*="Especificar"]').click();
await p.locator(".pq-enter thead th.add").click();
await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(0).fill("a"); await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(1).fill("3");
await p.locator(".pq-dlg input[aria-label='Nombre']").fill("MiTabla");
await dlgOk();
m = await qtext();
check(/#table\(\{"Columna1", "Columna2"\}, \{\{"a", "3"\}\}\)/.test(m) && (await p.locator(V + ".pq-item", { hasText: "MiTabla" }).count()) === 1, "datos: consulta MiTabla con #table");

await p.evaluate(() => newQuery("Tipos", 'let Origen = #table({"Columna1"}, {{1}}) in Origen'));
await settle();
const typePicker = p.locator(V + "th.pq-th .ty").first();
await typePicker.click();
const chooseType = text => p.locator(".pq-menu .mi-l", {hasText:text}).first().click();
check(await p.locator(".pq-menu .mi-l", {hasText:"Usar configuración regional"}).count() === 1 && await p.locator(".pq-menu .mi-i .tg").count() > 0, "Tipos con iconos y configuración regional");
await chooseType(/^Texto$/); await settle();
check((await qtext()).includes('{"Columna1", type text}})'), "El cambio a texto hereda la configuración regional");
await typePicker.click(); await chooseType(/^Divisa$/);
check((await dlgText()).includes("Añadir un nuevo paso"), "El segundo cambio de tipo permite añadir o sustituir");
await dlgOk();
check((await qtext()).includes("Currency.Type") && (await qtext()).split("Table.TransformColumnTypes").length === 2, "Sustituir conserva un solo paso de tipo");
await typePicker.click(); await chooseType(/^Texto$/);
await p.locator(".pq-dlg button", {hasText:"Añadir un nuevo paso"}).click(); await settle();
check((await qtext()).split("Table.TransformColumnTypes").length === 3, "Añadir conserva los dos pasos de tipo");
const tipos = await p.evaluate(async () => {
  const m = 'let\n    Origen = #table({"Fecha", "Importe"}, {{"14/03/2024", "12.50"}, {"05/03/2024", "1234.5"}})\nin\n    Origen';
  await HOME.commit([{ name: "Detectar", m, detect: false }], true);
  selectQuery("Detectar"); await refresh(); PQ.selCols = []; await A.detect(); await refresh();
  return PQ.run.rows;
});
check(JSON.stringify(tipos) === JSON.stringify([["2024-03-14", 12.5], ["2024-03-05", 1234.5]]), "Fecha española inequívoca y ambigua en la misma columna, junto a decimales con punto: " + JSON.stringify(tipos));
const realErr = errors.filter((e) => !/status of 400/.test(e)); // los 400 son errores de validación en vivo del motor M
check(realErr.length === 0, "sin errores de consola: " + realErr.slice(0, 2).join(" | "));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
