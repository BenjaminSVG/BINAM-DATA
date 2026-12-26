// Power Query UI test: node ui_pq.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge)
// DEV_WEB=<dir> serves pq.js/pq.css/index.html from disk instead of the server (fast iteration).
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8791", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1500, height: 900 } });
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
if (process.env.DEV_WEB) await p.route("**/*", (r) => {
  const u = new URL(r.request().url()), f = { "/": "index.html", "/pq.js": "pq.js", "/pq.css": "pq.css" }[u.pathname];
  return f ? r.fulfill({ path: process.env.DEV_WEB + "/" + f, contentType: f.endsWith("js") ? "text/javascript" : f.endsWith("css") ? "text/css" : "text/html" }) : r.continue();
});
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const api = (method, path, body) => p.evaluate(async ([m, u, bd]) => { const r = await fetch(u, { method: m, headers: { "Content-Type": "application/json" }, body: bd ? JSON.stringify(bd) : undefined }); return r.json(); }, [method, path, body]);
const V = "#view-pq ";
const steps = async () => (await p.locator(V + ".pq-step .nm").allInnerTexts()).map((t) => t.trim());
const wait = (ms = 500) => p.waitForTimeout(ms);
const settle = async () => { await p.waitForFunction(() => !/Cargando/.test(document.querySelector("#pq-foot-l")?.textContent || "")); await wait(250); };
const qtext = () => p.evaluate(() => PQ.list.find((q) => q.name === PQ.cur).m);
const badSteps = () => p.locator(V + ".pq-step.bad").count();
const tab = async (t) => { await p.locator(V + `.pq-tabs [data-tab="${t}"]`).click(); await wait(100); };
const rb = (name) => p.locator(V + `#pq-rib .rbtn[data-l="${name}"]`).first();
const clickMenu = async (label, exact = true) => { await p.locator(".pq-pop .pq-mi", { hasText: exact ? new RegExp("^\\s*" + label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*$") : label }).first().click(); await wait(200); };
const pickCol = async (name) => { await p.locator(V + `th.pq-th .nm`, { hasText: new RegExp("^" + name + "$") }).first().click(); await wait(100); };
const dlgOk = async () => { await p.locator(".pq-dlg [data-ok]").click(); await settle(); };

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await api("POST", "/api/import/sample");
const csv = "Producto,Cantidad,Precio,Fecha\nBici,3,100.5,2024-01-05\nCasco,5,20,2024-01-06\nBici,2,100.5,2024-02-01\nLuz,,15,2024-02-02\nCasco,7,20,2024-03-09";
await api("POST", "/api/queries", { name: "Ventas", m: `let\n    Origen = Csv.Document(Text.ToBinary(${JSON.stringify(csv.replace(/\n/g, "#(lf)"))}), [Delimiter=","]),\n    #"Encabezados promovidos" = Table.PromoteHeaders(Origen, [PromoteAllScalars=true])\nin\n    #"Encabezados promovidos"`, load: false });
await api("POST", "/api/queries", { name: "Catalogo", m: `let\n    Origen = #table({"Producto","Categoria"}, {{"Bici","Transporte"},{"Casco","Seguridad"},{"Luz","Accesorios"}})\nin\n    Origen`, load: false, group: "Dimensiones" });
await api("POST", "/api/queries", { name: "Anio", m: `2025 meta [IsParameterQuery=true, Type="Number", IsParameterQueryRequired=true]`, load: false, group: "Parámetros" });
await p.reload(); await p.waitForSelector("#menutabs .mt");
await p.locator('#leftnav [data-view="pq"]').click();
await p.waitForSelector(V + "table.pq-grid tbody tr, " + V + ".pq-param");
await settle();

// shell
const tabsTxt = (await p.locator(V + ".pq-tabs .mt").allInnerTexts()).map((t) => t.trim());
check(JSON.stringify(tabsTxt) === JSON.stringify(["Archivo", "Inicio", "Transformar", "Agregar columna", "Vista", "Herramientas", "Ayuda"]), "pestañas como Desktop");
const groups = (await p.locator(V + "#pq-rib .rg-name").allInnerTexts()).map((t) => t.trim());
check(["Cerrar", "Nueva consulta", "Orígenes de datos", "Parámetros", "Datos de salida", "Consulta", "Administrar columnas", "Reducir filas", "Ordenar", "Transformar", "Combinar"].every((g) => groups.includes(g)), "grupos de la cinta Inicio");
check(/Consultas \[3\]/.test(await p.locator(V + "#pq-qhead").innerText()), "panel Consultas [3]");
check((await p.locator(V + ".pq-grp").count()) >= 2, "consultas agrupadas");
check((await p.locator(V + ".pq-item.param .nm").innerText()).includes("(2025)"), "parámetro muestra su valor");
await p.locator(V + '.pq-item[data-name="Ventas"]').click(); await settle();
check((await steps()).length === 2, "Ventas tiene 2 pasos: " + (await steps()).join(" | "));
check((await p.locator(V + "th.pq-th").count()) === 4, "4 columnas");
check((await p.locator(V + ".pq-q").count()) === 4 && (await p.locator(V + ".pq-dist").count()) === 4, "calidad y distribución por columna");
check(/5 filas/i.test(await p.locator(V + "#pq-foot-l").innerText()) && /PREPARADA/i.test(await p.locator(V + "#pq-foot-l").innerText()), "pie: filas y PREPARADA");
await p.screenshot({ path: `${out}/pq-1-inicio.png` });

// step preview + formula bar
await p.locator(V + ".pq-step", { hasText: "Origen" }).click(); await settle();
check((await p.locator(V + "th.pq-th .nm").first().innerText()) === "Column1", "vista previa del paso Origen (Column1)");
check((await p.inputValue(V + "#pq-formula")).startsWith("Csv.Document"), "barra de fórmulas muestra la expresión del paso");
await p.locator(V + ".pq-step", { hasText: "Encabezados" }).click(); await settle();

// ribbon: detect types, change type, sort, remove, filter
await rb("Detectar tipo de datos").click().catch(() => {});
await tab("Transformar");
await rb("Detectar tipo de datos").click(); await settle();
check((await steps()).includes("Tipo cambiado") && (await badSteps()) === 0, "Detectar tipo añade «Tipo cambiado» sin errores");
check((await p.locator(V + "th.pq-th .ty-int").count()) >= 1 && (await p.locator(V + "th.pq-th .ty-date").count()) === 1, "iconos de tipo: entero y fecha");
await pickCol("Cantidad");
await tab("Inicio");
await rb("Orden ascendente").click(); await settle();
check((await qtext()).includes('Table.Sort(#"Tipo cambiado", {{"Cantidad", Order.Ascending}})'), "ordenar añade Table.Sort");
await pickCol("Precio");
await rb("Quitar filas").click();
await p.keyboard.press("ArrowDown");
check(await p.evaluate(() => document.activeElement.matches(".pq-mi:not(.dis)")), "La flecha selecciona una opción tras abrir con el ratón");
await clickMenu("Quitar duplicados"); await settle();
check((await qtext()).includes("Table.Distinct("), "quitar duplicados");
// filter dropdown with value list
await p.locator(V + 'th.pq-th:has(.nm:text-is("Producto")) .fl').click();
await p.locator(".pq-filter .pq-chk", { hasText: "Luz" }).locator("input").uncheck();
await p.locator(".pq-filter .primary").click(); await settle();
check((await qtext()).includes('Table.SelectRows(') && (await qtext()).includes('[Producto] <>') || (await qtext()).includes('[Producto] = "Bici"'), "filtro por lista de valores añade Table.SelectRows");
check((await badSteps()) === 0, "sin pasos con error tras los pasos de la cinta");

// agregar columna
await tab("Agregar columna");
await p.locator(V + '#pq-rib .rbtn[data-l*="Columna personalizada"]').click();
await p.locator(".pq-dlg textarea").fill("[Cantidad] * [Precio]");
await p.locator(".pq-dlg input").first().fill("Total");
await dlgOk();
check((await qtext()).includes('Table.AddColumn(') && (await qtext()).includes('"Total"') && (await badSteps()) === 0, "columna personalizada " + (await p.locator(".pq-derr").allInnerTexts()).join("") + " :: " + (await qtext()).slice(-160));
await pickCol("Fecha");
await p.locator(V + '#pq-rib .rbtn[data-l*="Fecha"]').first().click(); await clickMenu("Año"); await p.locator(".pq-pop .pq-mi", { hasText: /^\s*Año\s*$/ }).nth(1).click(); await wait(200);
check((await badSteps()) === 0 && (await qtext()).includes("Date.Year"), "columna de año desde fecha");
await pickCol("Producto");
await p.locator(V + '#pq-rib .rbtn[data-l*="Formato"]').first().click(); await clickMenu("MAYÚSCULAS");
check((await badSteps()) === 0 && (await qtext()).includes("Text.Upper"), "formato MAYÚSCULAS");
await p.locator(V + '#pq-rib .rbtn[data-l*="Columna de índice"]').click(); await clickMenu("Desde 1");
check((await badSteps()) === 0 && (await qtext()).includes("Table.AddIndexColumn"), "columna de índice");
await p.locator(V + '#pq-rib .rbtn[data-l*="Columna condicional"]').click();
await p.locator(".pq-dlg .pq-grow.cond input").nth(0).fill("5");
await p.locator(".pq-dlg .pq-grow.cond input").nth(1).fill("Alto");
await p.locator(".pq-dlg .pq-frow input").nth(1).fill("Bajo");
await p.locator(".pq-dlg .pq-grow.cond select").nth(0).selectOption("Cantidad");
await p.locator(".pq-dlg .pq-grow.cond select").nth(1).selectOption(">=");
await dlgOk();
check((await badSteps()) === 0 && (await qtext()).includes("if [Cantidad] >= 5"), "columna condicional " + (await p.locator(".pq-derr").allInnerTexts()).join(""));
await p.screenshot({ path: `${out}/pq-2-transformado.png` });

// transformar tab
await tab("Transformar");
await pickCol("Producto");
await p.locator(V + '#pq-rib .rbtn[data-l*="Reemplazar valores"]').first().click(); await clickMenu("Reemplazar los valores");
await p.locator(".pq-dlg .pq-frow input").nth(0).fill("BICI"); await p.locator(".pq-dlg .pq-frow input").nth(1).fill("BICICLETA");
await dlgOk();
check((await badSteps()) === 0 && (await qtext()).includes("Table.ReplaceValue"), "reemplazar valores");
await p.locator(V + '#pq-rib .rbtn[data-l*="Rellenar"]').first().click(); await clickMenu("Hacia abajo");
check((await badSteps()) === 0 && (await qtext()).includes("Table.FillDown"), "rellenar hacia abajo");
await pickCol("Cantidad");
await p.locator(V + '#pq-rib .rbtn[data-l*="Tipo de datos"]').first().click(); await clickMenu("Texto"); await settle();
check((await badSteps()) === 0, "cambiar tipo a texto");
await p.locator(V + '#pq-rib .rbtn[data-l*="Transponer"]').click(); await settle();
check((await badSteps()) === 0 && (await qtext()).includes("Table.Transpose"), "transponer");
await p.locator(V + '#pq-rib .rbtn[data-l*="Invertir filas"]').click(); await settle();
check((await badSteps()) === 0 && (await qtext()).includes("Table.ReverseRows"), "invertir filas");

// steps pane: rename, move, delete, insert
const n0 = (await steps()).length;
await p.locator(V + ".pq-step", { hasText: "Filas invertidas" }).dblclick();
await p.locator(V + ".pq-step input.pq-ren").fill("Invertido"); await p.keyboard.press("Enter"); await settle();
check((await steps()).includes("Invertido") && (await qtext()).includes("Invertido") && !(await qtext()).includes("Filas invertidas"), "renombrar paso reescribe la M");
await p.locator(V + ".pq-step", { hasText: "Invertido" }).click({ button: "right" });
await clickMenu("Mover hacia arriba"); await settle();
const order = await steps();
check(order.indexOf("Invertido") === order.length - 2 && (await badSteps()) === 0, "mover paso hacia arriba");
await p.locator(V + ".pq-step", { hasText: "Invertido" }).hover();
await p.locator(V + ".pq-step", { hasText: "Invertido" }).locator(".del").click(); await settle();
check((await steps()).length === n0 - 1 && !(await steps()).includes("Invertido") && (await badSteps()) === 0, "eliminar paso reconecta los siguientes");
await p.locator(V + ".pq-step", { hasText: "Tipo cambiado" }).first().click({ button: "right" });
await clickMenu("Insertar paso después"); await settle();
check((await steps()).includes("Paso insertado"), "insertar paso después");
await p.locator(V + ".pq-step", { hasText: "Paso insertado" }).locator(".del").click({ force: true }); await settle();

// formula bar edit
await p.locator(V + ".pq-step", { hasText: "Encabezados" }).click(); await settle();
await p.fill(V + "#pq-formula", "Table.FirstN(Origen, 2)"); await p.keyboard.press("Enter"); await settle();
check((await p.locator(V + "tbody tr").count()) === 2, "editar la barra de fórmulas cambia el paso (2 filas)");

// error step in red
await p.locator(V + ".pq-step", { hasText: "Encabezados" }).click(); await settle();
await p.fill(V + "#pq-formula", 'Table.RemoveColumns(Origen, {"NoExiste"})'); await p.keyboard.press("Enter"); await settle();
check((await badSteps()) >= 1 && (await p.locator(V + ".pq-step.bad .msg").first().innerText()).includes("NoExiste") && (await p.locator(V + ".pq-error").count()) === 1, "paso con error en rojo con mensaje");
await p.screenshot({ path: `${out}/pq-3-error.png` });
await p.locator(V + ".pq-step", { hasText: "Encabezados" }).click();
await p.fill(V + "#pq-formula", "Table.PromoteHeaders(Origen, [PromoteAllScalars=true])"); await p.keyboard.press("Enter"); await settle();
check((await badSteps()) === 0, "corregir la fórmula quita el error");

// advanced editor
await tab("Inicio");
await p.locator(V + '#pq-rib .rbtn[data-l*="Editor avanzado"]').click();
check((await p.locator(".pq-dlg textarea").inputValue()).startsWith("let"), "Editor avanzado muestra el M completo");
await p.waitForSelector(".pq-syn.ok");
await p.locator(".pq-dlg .pq-dh .x").click();

// view tab: profile
await tab("Vista");
await p.locator(V + '#pq-rib .rbtn[data-l*="Perfil de columna"]').click(); await wait(200);
check((await p.locator(V + "#pq-prof").isVisible()) && (await p.locator(V + ".pq-ps tr").count()) >= 7, "Perfil de columna (estadísticas)");
await p.screenshot({ path: `${out}/pq-4-perfil.png` });
await p.locator(V + '#pq-rib .rbtn[data-l*="Perfil de columna"]').click();
await p.locator(V + '#pq-rib .rbtn[data-l*="Calidad de columnas"]').click(); await wait(200);
check((await p.locator(V + ".pq-q").count()) === 0, "ocultar calidad de columnas");
await p.locator(V + '#pq-rib .rbtn[data-l*="Calidad de columnas"]').click();
await tab("Inicio");

await p.locator(V + ".pq-step").last().click(); await settle();
// merge + append
await p.locator(V + '#pq-rib .rbtn[data-l*="Combinar consultas"]').click(); await clickMenu("Combinar consultas");
check(await p.locator(".pq-dlg [data-ok]").isDisabled(), "combinar: Aceptar desactivado hasta elegir tabla y columnas");
const originalCatalog = await p.evaluate(() => {
  const q = PQ.list.find(q => q.name === "Catalogo"), before = q.m;
  q.m = 'Table.Combine({#table({"Producto","Categoria"}, List.Repeat({{"Sin coincidencia","Otro"}}, 4997)), (' + before + ')})';
  return before;
});
await p.locator(".pq-dlg select").first().selectOption("Catalogo");
await p.waitForSelector('.pq-dlg .pq-mgrid[data-g="2"] th');
await p.locator('.pq-dlg .pq-mgrid[data-g="1"] th').first().click(); await p.locator('.pq-dlg .pq-mgrid[data-g="2"] th').first().click();
await p.waitForFunction(() => document.querySelector(".pq-matches")?.textContent.includes("filas de la primera tabla"));
check((await p.locator(".pq-matches").innerText()).includes("filas de la primera tabla"), "Combinar cuenta filas con 5000 filas a la derecha");
const joinKind = p.locator(".pq-merge select").nth(1);
const count = async () => (await p.locator(".pq-matches").innerText()).match(/(\d+) de (\d+)/)?.slice(1).map(Number);
const [hits, total] = await count();
await joinKind.selectOption("JoinKind.LeftAnti");
await p.waitForFunction(() => document.querySelector(".pq-matches")?.textContent.includes("devuelve"));
check((await count())[0] === total - hits, "Anti izquierda cuenta las filas sin coincidencia");
await joinKind.selectOption("JoinKind.LeftOuter");
await p.evaluate(m => { PQ.list.find(q => q.name === "Catalogo").m = m; }, originalCatalog);
await dlgOk();
check((await qtext()).includes("Table.NestedJoin(") && (await badSteps()) === 0, "combinar consultas: NestedJoin por selección en cuadrículas");
check((await p.locator(V + "th.pq-th .nm", { hasText: /^Catalogo$/ }).count()) === 1, "columna combinada (tabla anidada) sin expandir, como Desktop");
check(await p.locator('th.pq-th button[aria-label="Expandir Catalogo"]').count() === 1, "La columna anidada permite expandir desde el encabezado");
await p.screenshot({ path: `${out}/pq-5-combinar.png` });
await p.locator(V + '#pq-rib .rbtn[data-l*="Anexar consultas"]').click(); await clickMenu("Anexar consultas");
await p.locator(".pq-dlg input[value=many]").check();
await p.locator(".pq-dlg .pq-clist input").nth(1).check(); await dlgOk();
check((await qtext()).includes("Table.Combine({") && (await badSteps()) === 0, "anexar consultas");

// group by
await p.locator(V + '#pq-rib .rbtn[data-l*="Agrupar"]').first().click();
await p.locator(".pq-dlg .pq-grows").nth(1).locator("select").nth(0).selectOption("count");
await dlgOk();
check((await qtext()).includes("Table.Group(") && (await badSteps()) === 0, "agrupar por");
await p.screenshot({ path: `${out}/pq-6-agrupar.png` });

// new queries: enter data, blank, parameter
await p.locator(V + '#pq-rib .rbtn[data-l*="Especificar"]').click();
await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(0).fill("x");
await p.locator(".pq-enter thead th.add").click(); await p.locator(".pq-enter tbody tr").nth(0).locator("input").nth(1).fill("12");
await dlgOk();
check(/#table\(/.test(await qtext()) && (await p.locator(V + ".pq-item").count()) === 4, "Especificar datos crea una consulta con #table");
await p.locator(V + '#pq-rib .rbtn[data-l*="Nuevo"]').first().click(); await p.locator(".pq-pop .pq-mi", { hasText: "Más..." }).click();
check((await p.locator(".pq-tile").count()) >= 10 && (await p.locator(".pq-tile.dis").count()) >= 3, "Obtener datos lista conectores (algunos deshabilitados: SQL Server, PostgreSQL y MySQL; ODBC, SQLite, XML, PDF y Parquet ya se pueden elegir)");
await p.screenshot({ path: `${out}/pq-7-origen.png` });
await p.locator(".pq-tile", { hasText: "Consulta en blanco" }).click(); await dlgOk();
check((await p.locator(V + ".pq-item").count()) === 5, "Consulta en blanco");
// parameters manager
await p.locator(V + '#pq-rib .rbtn[data-l*="Administrar parámetros"]').click(); await clickMenu("Parámetro nuevo");
await p.locator(".pq-pm .pq-form input").nth(0).fill("Limite");
await p.locator(".pq-pm .pq-form select").first().selectOption("Number");
await p.locator(".pq-pm .pq-form input[aria-label=\"Valor actual\"]").fill("10");
await dlgOk();
check((await p.locator(V + ".pq-item.param", { hasText: "Limite (10)" }).count()) === 1, "Administrar parámetros crea parámetro");
// a query that uses the parameter
await p.locator(V + '.pq-item[data-name="Catalogo"]').click(); await settle();

// query ops
await p.locator(V + '.pq-item[data-name="Catalogo"]').click({ button: "right" }); await clickMenu("Duplicar"); await settle();
check((await p.locator(V + '.pq-item[data-name="Catalogo (2)"]').count()) === 1, "duplicar consulta");
await p.locator(V + '.pq-item[data-name="Catalogo (2)"]').click({ button: "right" }); await clickMenu("Referencia"); await settle();
check((await p.locator(V + '.pq-item[data-name="Catalogo (2) (2)"]').count()) === 1, "consulta de referencia");
await p.locator(V + '.pq-item[data-name="Catalogo (2) (2)"]').dblclick();
await p.locator(V + "input.pq-ren").fill("Ref"); await p.keyboard.press("Enter"); await settle();
check((await p.locator(V + '.pq-item[data-name="Ref"]').count()) === 1, "renombrar consulta");
await p.locator(V + '.pq-item[data-name="Ref"]').click({ button: "right" }); await clickMenu("Eliminar"); await dlgOk();
await p.locator(V + '.pq-item[data-name="Catalogo (2)"]').click({ button: "right" }); await clickMenu("Eliminar"); await dlgOk();
check((await p.locator(V + ".pq-item").count()) === 6, "eliminar consultas");

// motor: operaciones que generan M compleja sobre «Catalogo» (se deshace cada paso)
await p.locator(V + '.pq-item[data-name="Catalogo"]').click(); await settle();
const tryOp = async (name, needle, fn) => {
  const n0 = (await steps()).length;
  await fn(); await settle();
  const ok = (await badSteps()) === 0 && (await qtext()).includes(needle);
  const msg = ok ? "" : " :: " + (await p.locator(V + ".pq-step.bad .msg").allInnerTexts()).join("|") + (await p.locator(".pq-derr").allInnerTexts()).join("");
  check(ok, "motor: " + name + msg);
  if (await p.locator(".pq-back").count()) await p.keyboard.press("Escape");
  while ((await steps()).length > n0 && (await steps()).length > 1) { const last = p.locator(V + ".pq-step").last(); await last.hover(); await last.locator(".del").click({ force: true }); await settle(); }
};
await tab("Transformar");
await pickCol("Categoria");
await tryOp("dinamizar", "Table.Pivot(", async () => { await p.locator(V + '#pq-rib .rbtn[data-l*="Dinamizar"]').click(); await p.locator(".pq-dlg select").nth(1).selectOption("List.Count"); await dlgOk(); });
await tryOp("anular dinamización", "Table.Unpivot(", async () => { await pickCol("Producto"); await p.locator(V + '#pq-rib .rbtn[data-l*="Anular"]').click(); await clickMenu("Anular dinamización de columnas"); });
await tryOp("dividir por delimitador", "Table.SplitColumn(", async () => { await pickCol("Categoria"); await p.locator(V + '#pq-rib .rbtn[data-l*="Dividir"]').first().click(); await clickMenu("Por delimitador"); await p.locator(".pq-dlg select").first().selectOption("custom"); await p.locator(".pq-dlg input[aria-label='Delimitador']").fill("e"); await dlgOk(); });
await tryOp("combinar columnas", "Table.CombineColumns(", async () => { await pickCol("Producto"); await p.locator(V + "th.pq-th .nm", { hasText: /^Categoria$/ }).click({ modifiers: ["Control"] }); await p.locator(V + '#pq-rib .rbtn[data-l*="Combinar columnas"]').click(); await dlgOk(); });
await tryOp("extraer longitud", "Text.Length", async () => { await pickCol("Producto"); await p.locator(V + '#pq-rib .rbtn[data-l*="Extraer"]').first().click(); await clickMenu("Longitud"); });
await tryOp("rellenar hacia arriba", "Table.FillUp", async () => { await pickCol("Producto"); await p.locator(V + '#pq-rib .rbtn[data-l*="Rellenar"]').first().click(); await clickMenu("Hacia arriba"); });
await tryOp("tipo fecha", "type date", async () => { await pickCol("Producto"); await p.locator(V + '#pq-rib .rbtn[data-l*="Tipo de datos"]').first().click(); await clickMenu("Fecha"); });
await tab("Inicio");
for (const [op, needle] of [["Mín.", "List.Min"], ["Todas las filas", "each _"], ["Contar filas distintas", "Table.Distinct(_)"]]) {
  await tryOp("agrupar " + op, needle, async () => { await pickCol("Categoria"); await p.locator(V + '#pq-rib .rbtn[data-l*="Agrupar"]').first().click(); await p.locator(".pq-dlg input[value=a]").check(); await p.locator(".pq-dlg .pq-grows").nth(1).locator("select").nth(0).selectOption({ label: op }); await dlgOk(); });
}
// ===== paridad con Power BI Desktop: cinta por pestaña, menús, operaciones y diálogos =====
const groupsOf = async () => (await p.locator(V + "#pq-rib .rgroup:visible .rg-name").allInnerTexts()).map((t) => t.trim());
const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b);
for (const [t, g] of [["Transformar", ["Tabla", "Cualquier columna", "Columna de texto", "Columna de número", "Columna de fecha y hora", "Scripts"]], ["Agregar columna", ["General", "De texto", "De número", "De fecha y hora"]],
  ["Vista", ["Diseño", "Vista previa de datos", "Columnas", "Parámetros", "Uso avanzado", "Dependencias"]], ["Herramientas", ["Diagnóstico del paso", "Diagnósticos de la sesión", "Opciones de diagnóstico"]], ["Ayuda", ["Ayuda", "Comunidad"]]]) {
  await tab(t); const got = await groupsOf(); check(eq(got, g), `grupos de ${t} como Desktop (${got.join(" | ")})`);
}
await tab("Ayuda");
// Texto visible actualizado por el cambio de marca.
check(eq((await p.locator(V + "#pq-rib .rbtn .lb").allInnerTexts()).map((x) => x.replace(/\s+/g, " ").trim()), ["Aprendizaje guiado", "Documentación", "Vídeos de aprendizaje", "Soporte técnico", "Acerca de", "Blog de Microsoft Fabric", "Comunidad", "Guía para desarrolladores", "Ejemplos", "Galerías de la comunidad", "Enviar una idea"]), "botones de Ayuda como Desktop");
await tab("Vista");
check(eq((await p.locator(V + "#pq-rib .rbtn .lb").allInnerTexts()).map((x) => x.replace(/\s+/g, " ").trim()), ["Configuración de la consulta", "Barra de fórmulas", "Monoespaciada", "Mostrar espacio en blanco", "Calidad de columnas", "Distribución de columnas", "Perfil de columna", "Ir a columna", "Permitir siempre", "Editor avanzado", "Dependencias de la consulta"]), "botones de Vista como Desktop");
await tab("Herramientas");
check(eq((await p.locator(V + "#pq-rib .rbtn .lb").allInnerTexts()).map((x) => x.replace(/\s+/g, " ").trim()), ["Paso del diagnóstico", "Iniciar diagnósticos", "Detener diagnósticos", "Opciones de diagnóstico"]), "botones de Herramientas como Desktop");
check((await rb("Detener diagnósticos").getAttribute("class")).includes("dis"), "Detener diagnósticos deshabilitado sin sesión");
await tab("Inicio");
await rb("Nuevo origen").click();
check(eq((await p.locator(".pq-pop .pq-mi .mi-l, .pq-pop .pq-mh").allInnerTexts()).map((x) => x.trim()), ["Más comunes", "Libro de Excel", "SQL Server", "Analysis Services", "Texto o CSV", "Web", "Fuente OData", "Consulta en blanco", "Más..."]), "menú Nuevo origen como Desktop");
await p.keyboard.press("Escape"); await p.mouse.click(700, 500);
await rb("Administrar parámetros").click();
check(eq((await p.locator(".pq-pop .pq-mi").allInnerTexts()).map((x) => x.trim()), ["Administrar parámetros", "Editar parámetros", "Parámetro nuevo"]), "menú Administrar parámetros como Desktop");
await p.mouse.click(700, 500);
await rb("Administrar").click();
check(eq((await p.locator(".pq-pop .pq-mi").allInnerTexts()).map((x) => x.trim()), ["Eliminar", "Duplicar", "Referencia"]), "menú Administrar como Desktop");
await p.mouse.click(700, 500);
await p.locator(V + '#pq-rib .rbtn[data-l*="Elegir"]').first().waitFor();
check(eq((await p.locator(V + "#pq-rib .rgroup:visible .rg-name").allInnerTexts()).slice(6, 9).map((x) => x.trim()), ["Administrar columnas", "Reducir filas", "Ordenar"]), "Inicio: Administrar columnas, Reducir filas, Ordenar");
// Archivo
await p.locator(V + '.pq-tabs [data-tab="Archivo"]').click();
check(eq((await p.locator(".pq-file .pq-fl .pq-fi").allInnerTexts()).map((x) => x.trim()), ["Cerrar y aplicar", "Aplicar", "Cerrar", "Guardar", "Guardar como", "Opciones y configuración", "Ayuda"]), "menú Archivo como Desktop");
await p.locator(".pq-fi", { hasText: "Opciones y configuración" }).click();
check(eq((await p.locator(".pq-fr .pq-fs").allInnerTexts()).map((x) => x.trim()), ["Opciones", "Configuración de origen de datos"]), "Archivo ▸ Opciones y configuración");
await p.locator(".pq-fs", { hasText: "Opciones" }).first().click();
check((await p.locator(".pq-dlg .pq-opl button").count()) === 3, "diálogo Opciones con secciones");
await p.locator(".pq-dlg .x").click();
// consulta con columnas tipadas para las operaciones nuevas
await p.evaluate(() => { PQ.list.push({ name: "Rica", m: 'let\n    Origen = Table.FromRecords({[A="Bici", N=3.5, D=#date(2024,1,5), S="a-b-c", J="{""x"":1}", X="abc1De2"], [A="Casco", N=-2, D=#date(2024,3,9), S="d-e", J="[1,2]", X="zz9"]})\nin\n    Origen', group: null, noload: true }); selectQuery("Rica"); });
await settle();
const menu = async (btn, ...labels) => { await p.locator(V + `#pq-rib .rbtn[data-l^="${btn}"]`).first().click(); for (const l of labels) await p.locator(".pq-pop .pq-mi", { hasText: new RegExp("^\\s*" + l.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*$") }).last().click(); await wait(150); };
await tab("Transformar");
await tryOp("estadística suma (columna)", "List.Sum(", async () => { await pickCol("N"); await menu("Estadísticas", "Suma"); });
for (const [lab, path, needle] of [["científico: raíz", ["Científico", "Raíz cuadrada"], "Number.Sqrt"], ["científico: logaritmo natural", ["Científico", "Logaritmo natural"], "Number.Ln"], ["trigonometría: seno", ["Trigonometría", "Seno"], "Number.Sin"],
  ["redondeo hacia arriba", ["Redondeo", "Redondear hacia arriba"], "Number.RoundUp"], ["información: signo", ["Información", "Signo"], "Number.Sign"], ["estándar: módulo", ["Estándar", "Módulo..."], "Number.Mod"]]) {
  await tryOp(lab, needle, async () => { await pickCol("N"); await menu(path[0], path[1]); if (await p.locator(".pq-dlg").count()) await dlgOk(); });
}
for (const [lab, sub2, item, needle] of [["fecha: inicio del año", "Año", "Inicio del año", "Date.StartOfYear"], ["fecha: nombre del mes", "Mes", "Nombre del mes", "Date.MonthName"], ["fecha: semana del mes", "Semana", "Semana del mes", "Date.WeekOfMonth"], ["fecha: día del año", "Día", "Día del año", "Date.DayOfYear"]]) {
  await tryOp(lab, needle, async () => { await pickCol("D"); await menu("Fecha", sub2, item); });
}
await tryOp("dividir por posiciones", "Splitter.SplitTextByPositions", async () => { await pickCol("S"); await menu("Dividir columna", "Por posiciones"); await p.locator(".pq-dlg input").first().fill("0,2"); await dlgOk(); });
await tryOp("dividir por transición minúscula→mayúscula", "SplitTextByCharacterTransition", async () => { await pickCol("X"); await menu("Dividir columna", "Por: de minúsculas a mayúsculas"); });
await tryOp("dividir por dígito a no dígito", "SplitTextByCharacterTransition", async () => { await pickCol("X"); await menu("Dividir columna", "Por: de dígito a no dígito"); });
await tryOp("dividir por la derecha", "SplitTextByEachDelimiter", async () => { await pickCol("S"); await menu("Dividir columna", "Por delimitador"); await p.locator(".pq-dlg select").first().selectOption("custom"); await p.locator(".pq-dlg input[aria-label='Delimitador']").fill("-"); await p.locator(".pq-dlg input[name=pqsd][value=right]").check(); await dlgOk(); });
await tryOp("dividir en filas", "Table.ExpandListColumn", async () => { await pickCol("S"); await menu("Dividir columna", "Por delimitador"); await p.locator(".pq-dlg select").first().selectOption("custom"); await p.locator(".pq-dlg input[aria-label='Delimitador']").fill("-"); await p.locator(".pq-dlg summary").click(); await p.locator(".pq-dlg input[name=pqsa][value=rows]").check(); await dlgOk(); });
await tryOp("analizar JSON", "Json.Document", async () => { await pickCol("J"); await menu("Analizar", "JSON"); });
await tryOp("contar filas", "Table.RowCount", async () => { await rb("Contar filas").click(); });
await tryOp("convertir en lista", "Table.Column(", async () => { await pickCol("A"); await rb("Convertir en lista").click(); });
await tab("Inicio");
await tryOp("quitar filas alternas", "Table.AlternateRows", async () => { await menu("Quitar filas", "Quitar filas alternas..."); await dlgOk(); });
await tryOp("quitar errores", "Table.RemoveRowsWithErrors", async () => { await menu("Quitar filas", "Quitar errores"); });
await tryOp("conservar errores", "Table.SelectRowsWithErrors", async () => { await menu("Conservar filas", "Conservar errores"); });
await tab("Transformar");
await tryOp("tipo con configuración regional", "\"es-ES\"", async () => { await pickCol("D"); await menu("Tipo de datos", "Usar configuración regional..."); await dlgOk(); });
// Columna a partir de ejemplos: inferencia
await tab("Agregar columna");
await pickCol("A");
await rb("Columna a partir de los ejemplos").click(); await p.locator(".pq-pop .pq-mi", { hasText: "A partir de la selección" }).click();
await p.locator(".pq-exg tbody tr").nth(0).locator("input").fill("Bic");
check(/Text\.Start\(\[A\], 3\)/.test(await p.locator(".pq-dlg .pq-syn").innerText()), "ejemplos: deduce Text.Start");
check((await p.locator(".pq-exg tbody tr").nth(1).locator("input").inputValue()) === "Cas", "ejemplos: rellena las demás filas");
await dlgOk();
check((await qtext()).includes("Table.AddColumn(") && (await qtext()).includes("Text.Start([A], 3)") && (await badSteps()) === 0, "ejemplos: añade la columna con la M deducida");
await p.locator(V + ".pq-step").last().hover(); await p.locator(V + ".pq-step").last().locator(".del").click({ force: true }); await settle();
await rb("Columna a partir de los ejemplos").click(); await p.locator(".pq-pop .pq-mi", { hasText: "De todas las columnas" }).click();
await p.locator(".pq-exg tbody tr").nth(0).locator("input").fill("Bici-3,5");
check(/&/.test(await p.locator(".pq-dlg .pq-syn").innerText()), "ejemplos: deduce concatenación de columnas");
await p.keyboard.press("Escape");
// Editor avanzado: color + IntelliSense
await tab("Inicio");
await rb("Editor avanzado").click();
check((await p.locator(".pq-adh h2").innerText()) === "Rica", "Editor avanzado muestra el nombre de la consulta");
check((await p.locator(".pq-hlp .mk").count()) >= 2 && (await p.locator(".pq-hlp .mf").count()) >= 1, "Editor avanzado colorea palabras clave y funciones");
await p.locator(".pq-hlt").click(); await p.keyboard.press("Control+End"); await p.keyboard.type(" & Table.Gro");
await p.waitForSelector(".pq-ac .pq-aci");
check((await p.locator(".pq-ac .pq-aci .l", { hasText: "Table.Group" }).count()) === 1, "IntelliSense sugiere funciones del catálogo");
await p.keyboard.press("Enter");
check((await p.locator(".pq-hlt").inputValue()).endsWith("Table.Group"), "IntelliSense inserta con Enter");
await p.keyboard.type("(");
await p.waitForSelector(".pq-sigtip:not([hidden])");
check(/table, key, aggregatedColumns/.test(await p.locator(".pq-sigtip").innerText()), "ayuda de parámetros de la función");
await p.locator(".pq-dlg").getByText("Cancelar").click();
// engranajes solo donde hay diálogo
await p.locator(V + '.pq-item[data-name="Ventas"]').click(); await settle();
const gears = await p.locator(V + ".pq-step").evaluateAll((els) => els.map((e) => [e.querySelector(".nm").textContent, !!e.querySelector(".gear")]));
check(gears.length >= 2 && gears[0][1] === true && gears.some(([n, g]) => n === "Encabezados promovidos" && !g), "engranaje solo en pasos con diálogo: " + JSON.stringify(gears));
check((await p.locator(V + ".pq-step").first().getAttribute("title")).includes("Csv.Document"), "tooltip del paso muestra la M");
// menú contextual de consultas
await p.locator(V + '.pq-item[data-name="Ventas"]').click({ button: "right" });
const qm = (await p.locator(".pq-pop .pq-mi .mi-l").allInnerTexts()).map((x) => x.trim());
check(["Copiar", "Pegar", "Eliminar", "Cambiar nombre", "Habilitar carga", "Duplicar", "Referencia", "Mover al grupo", "Mover hacia arriba", "Mover hacia abajo", "Editor avanzado", "Propiedades..."].every((x) => qm.includes(x)), "menú contextual de consultas: " + qm.join(" | "));
await p.keyboard.press("Escape");
// dependencias y esquema
await tab("Vista");
await rb("Dependencias de la consulta").click();
check((await p.locator(".pq-dep .dn").count()) >= 5 && (await p.locator(".pq-dep path[marker-end]").count()) >= 1, "Dependencias de la consulta: nodos y flechas");
await p.locator(".pq-dlg .pq-chk", { hasText: "Vista de esquema" }).locator("input").check();
await p.waitForSelector(".pq-schema .pq-sch");
check((await p.locator(".pq-schema .pq-sch li").count()) >= 4, "vista de esquema lista columnas");
await p.locator(".pq-dlg .x").click();
// administrar parámetros: lista de valores y descripción
await tab("Inicio");
await rb("Administrar parámetros").click(); await clickMenu("Administrar parámetros");
await p.locator(".pq-pm .pq-pitem", { hasText: "Anio" }).click();
await p.locator(".pq-pm textarea").first().fill("Año de análisis");
await p.locator(".pq-pm select").nth(1).selectOption("list");
await p.locator(".pq-pm textarea").nth(1).fill("2024\n2025\n2026");
await p.locator(".pq-pm textarea").nth(1).blur();
await dlgOk();
check(/Description="Año de análisis"/.test(await p.evaluate(() => PQ.list.find((q) => q.name === "Anio").m)) && /List=\{2024, 2025, 2026\}/.test(await p.evaluate(() => PQ.list.find((q) => q.name === "Anio").m)), "parámetro con descripción y lista de valores sugeridos");
// diagnósticos
await tab("Herramientas");
await rb("Iniciar diagnósticos").click();
check(!(await rb("Detener diagnósticos").getAttribute("class")).includes("dis"), "Iniciar habilita Detener");
await p.locator(V + '.pq-item[data-name="Catalogo"]').click(); await settle();
await rb("Detener diagnósticos").click();
check((await p.locator(".pq-dlg tbody tr").count()) >= 1, "diagnósticos de la sesión registran evaluaciones");
await p.locator(".pq-dlg .x").click();
// panel de detalle de error en celdas
await p.evaluate(() => { PQ.list.push({ name: "ConError", m: 'let\n    Origen = Table.FromRecords({[a="1"], [a="x"]}),\n    T = Table.TransformColumnTypes(Origen, {{"a", Int64.Type}})\nin\n    T', group: null, noload: true }); selectQuery("ConError"); });
await settle();
await p.locator(V + "td.er").first().click();
check((await p.locator("#pq-errp").isVisible()) && /Error:/.test(await p.locator("#pq-errp .em").innerText()), "clic en celda Error muestra el detalle");
await p.screenshot({ path: `${out}/pq-8-error.png` });
// error de paso: banner como Desktop
await p.evaluate(() => { PQ.list.push({ name: "Roto", m: 'let\n    Origen = Table.FromRecords({[a=1]}),\n    T = Table.RemoveColumns(Origen, {"zzz"})\nin\n    T', group: null, noload: true }); selectQuery("Roto"); });
await settle();
check(/Error:/.test(await p.locator(V + ".pq-error .tt").innerText()) && (await p.locator(V + ".pq-step.bad").count()) === 1, "banner de error de paso con prefijo Error:");
await p.evaluate(() => { PQ.list = PQ.list.filter((q) => !["Rica", "ConError", "Roto"].includes(q.name)); PQ.cur = "Ventas"; PQ.sel = 1e9; refresh(); });
await settle();
// apply
await tab("Inicio");
await p.locator(V + '#pq-rib .rbtn[data-l*="Cerrar y"]').first().click();
await p.waitForFunction(() => document.body.className.includes("v-report"));
const model = await api("GET", "/api/model");
check(model.tables.some((t) => t.name === "Ventas") && model.tables.some((t) => t.name === "Catalogo") && !model.tables.some((t) => t.name === "Anio" || t.name === "Limite"), "Cerrar y aplicar carga las consultas al modelo (no los parámetros)");
check(model.queries.find((q) => q.name === "Catalogo").group === "Dimensiones", "el grupo persiste");
const run = await api("POST", "/api/m/run", { m: model.queries.find((q) => q.name === "Ventas").m, limit: 50 });
check(run.rows.length >= 1 && !run.error, "la M aplicada es válida y se evalúa");
await p.screenshot({ path: `${out}/pq-8-reporte.png` });

const real = errors.filter((e) => !/status of 400/.test(e));
check(real.length === 0, "sin errores de consola" + (real.length ? ": " + real.slice(0, 4).join(" | ") : ""));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
