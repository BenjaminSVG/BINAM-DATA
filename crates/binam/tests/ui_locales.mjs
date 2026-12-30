// Controles que antes solo avisaban y ahora hacen algo en local, y ratchet de los que aún no. node ui_locales.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true, permissions: ["clipboard-read", "clipboard-write"] });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const tab = (t) => p.click(`#menutabs [data-tab="${t}"]`);
const ribbon = (act) => p.click(`#ribbon [data-act="${act}"]`);
const view = async (v) => { await p.click(`#leftnav [data-view="${v}"]`); await settle(); };
const menu = (text) => p.locator(".mdl-menu button", { hasText: text }).first().click();
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await tab("Archivo"); await ribbon("sample");
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle();

/* ---- ratchet: botones de cinta que solo avisan («na:»). Esta lista solo puede encoger ---- */
const PENDIENTES = ["Informe paginado", "Power Apps", "Power Automate",
  "Orígenes recientes"]; // este último sí funciona: ACT.na abre su menú;
const dead = await p.evaluate(() => {
  const out = new Set();
  for (const ctx of Object.keys(MENU)) {
    if (ctx === "pq") continue; // Binam Queries pinta su propia cinta
    for (const t of Object.keys(MENU[ctx].panels)) for (const g of MENU[ctx].panels[t]()) for (const it of g.items.flat()) {
      if (typeof it !== "function" && it.label && !it.act && !/^Bot[oó]n Aplicar/.test(it.label)) out.add(it.label.replace(/\n/g, " "));
    }
  }
  return [...out];
});
const nuevos = dead.filter((x) => !PENDIENTES.includes(x));
check(nuevos.length === 0, "ningún botón nuevo que solo avise de que no está disponible " + nuevos.join("|"));
const sinAccion = await p.evaluate(() => {
  const out = new Set();
  for (const ctx of Object.keys(MENU)) { if (ctx === "pq") continue; for (const t of Object.keys(MENU[ctx].panels)) for (const g of MENU[ctx].panels[t]()) for (const it of g.items.flat()) if (typeof it !== "function" && it.act && !ACT[it.act.split(":")[0]]) out.add(it.act); }
  return [...out];
});
check(sinAccion.length === 0, "todo botón con acción la tiene definida " + sinAccion.join("|"));

/* ---- perfil local ---- */
// el menú lateral de Inicio muestra la misma cuenta que la barra de título
await p.route("**/api/sitio/github/estado", (r) => r.fulfill({ json: { disponible: true, usuario: "ana-prueba", red: true } }));
const cerrarCuenta = () => p.getByRole("button", { name: "Cerrar", exact: true }).last().click();
await p.click("#btn-signin"); await p.locator("#gh-perfil").waitFor(); await cerrarCuenta();
await p.evaluate(() => START.show());
check((await p.locator("#st-n-signin").innerText()).trim() === "ana-prueba", "sesión: el menú de Inicio muestra la cuenta");
await p.unroute("**/api/sitio/github/estado");
await p.click("#st-n-signin"); await p.locator("#gh-perfil").waitFor(); await cerrarCuenta();
check((await p.locator("#st-n-signin").innerText()).trim() === "Iniciar sesión", "sesión: al salir, el menú de Inicio se actualiza");
await p.evaluate(() => START.hide());
await p.click("#btn-signin"); await p.click("#gh-perfil"); await p.fill("#perfil-nombre", "Ana Prueba"); await p.click("#perfil-ok");
check((await p.locator("#btn-signin").innerText()) === "Iniciar sesión" && (await p.evaluate(() => localProfile())) === "Ana Prueba", "perfil local: se guarda el nombre y el botón sigue siendo el de la sesión de GitHub");
await p.click("#btn-signin"); await p.click("#gh-perfil"); await p.click("#perfil-salir");
check((await p.locator("#btn-signin").innerText()) === "Iniciar sesión", "perfil local: cerrar sesión");

/* ---- idioma: cinta y Opciones > General ---- */
await tab("Modelado"); await ribbon("langmenu"); await menu("English");
check((await p.evaluate(() => I18N.preference)) === "en", "Lenguaje guarda el idioma elegido");
await p.keyboard.press("Escape"); await p.evaluate(() => { I18N.set("es"); document.querySelectorAll(".mdl-modal").forEach((e) => e.remove()); ACT.options("General"); });
check((await p.locator("#op-lang").count()) === 1, "Opciones > General permite elegir el idioma");
for (const dismiss of ["Cancelar", "Escape", "Cerrar"]) {
  await p.locator("#op-lang").selectOption("en");
  if (dismiss === "Escape") await p.keyboard.press(dismiss);
  else await p.locator(".opbox").getByRole("button", { name: dismiss, exact: true }).click();
  check(await p.evaluate(() => I18N.preference === "es" && localStorage.getItem("binam.lang") === "es"),
    `Opciones descarta el idioma con ${dismiss}`);
  await p.evaluate(() => ACT.options("General"));
}
await p.locator("#op-lang").selectOption("en");
await p.locator("#op-ok").click();
check(await p.evaluate(() => I18N.preference === "en"), "Aceptar guarda el idioma");
await p.evaluate(() => I18N.set("es"));

/* ---- confidencialidad ---- */
await tab("Inicio"); await ribbon("sensitivity"); await menu("Altamente confidencial"); await settle();
check((await p.locator("#st-sens").innerText()) === "Confidencialidad: Altamente confidencial", "confidencialidad visible en la barra de estado");
const saved = await p.evaluate(async () => (await api("GET", "/api/report")).sensitivity);
check(saved === "Altamente confidencial", "confidencialidad guardada en el informe");
await p.evaluate(() => { const o = XMLSerializer.prototype.serializeToString; window.__xml = ""; XMLSerializer.prototype.serializeToString = function (n) { const s = o.call(this, n); window.__xml += s; return s; }; });
const [dl] = await Promise.all([p.waitForEvent("download"), p.evaluate(() => ACT.pdf())]);
check(!!dl && (await p.evaluate(() => window.__xml.includes("Confidencialidad: Altamente confidencial"))), "confidencialidad dibujada en las páginas del PDF");

/* ---- actualización automática y pausa ---- */
await tab("Modelado"); await ribbon("pagerefresh"); await p.fill("#pr-secs", "2"); await p.click("#pr-ok");
const req = await p.waitForRequest((r) => /\/api\/query$/.test(r.url()), { timeout: 10000 }).then(() => true, () => false);
check(req, "actualización automática de página vuelve a consultar");
await p.evaluate(() => { delete page().autoRefresh; });
await tab("Optimizar"); await ribbon("pausevis"); await settle();
let q = 0; const count = (r) => /\/api\/query$/.test(r.url()) && q++; p.on("request", count);
await p.evaluate(() => renderCanvas()); await settle(800);
check(q === 0, "en pausa no se consulta");
await ribbon("pausevis"); await settle(1200); p.off("request", count);
check(q > 0, "al reanudar se vuelve a consultar");

/* ---- formato de medida ---- */
const name = await p.evaluate(() => { const m = S.model.measures[0].name; S.reportField = { kind: "measure", name: m }; setView("report"); mountMenu("report", $("#menutabs"), $("#ribbon"), MST); return m; });
await tab("Herramientas de medida"); await ribbon("meafmt"); await menu("Porcentaje"); await settle();
check((await p.evaluate((n) => S.model.meta.measures[n].fmt.t, name)) === "pct", "formato de medida aplicado");

/* ---- consultas DAX: paleta, buscar, portapapeles, actualizar modelo ---- */
await view("dax");
await p.fill("#dax-editor", "DEFINE\n  MEASURE 'Ventas'[Prueba DAX] = COUNTROWS(Ventas)\nEVALUATE ROW(\"x\", [Prueba DAX])");
check(/\(1\)/.test(await p.locator(".dax-upd").innerText()), "«Actualizar modelo con cambios» cuenta la medida nueva");
await p.click(".dax-upd"); await settle(800);
check(await p.evaluate(() => S.model.measures.some((m) => m.name === "Prueba DAX" && m.expression === "COUNTROWS(Ventas)")), "la medida de DEFINE queda en el modelo");
check(await p.locator(".dax-upd").isDisabled(), "sin cambios pendientes después");
await ribbon("daxfind"); await p.fill("#fd-q", "Prueba"); await p.fill("#fd-r", "Otra"); await p.click("#fd-all"); await p.keyboard.press("Escape");
check((await p.inputValue("#dax-editor")).includes("[Otra DAX]"), "reemplazar en la consulta DAX");
await p.evaluate(() => { const t = $("#dax-editor"); t.focus(); t.setSelectionRange(0, 6); });
await ribbon("daxcut"); await settle(200);
check(!(await p.inputValue("#dax-editor")).startsWith("DEFINE"), "cortar");
await p.evaluate(() => $("#dax-editor").setSelectionRange(0, 0)); await ribbon("daxpaste"); await settle(300);
check((await p.inputValue("#dax-editor")).startsWith("DEFINE"), "pegar");
await ribbon("cmdpal"); await p.fill("#pal-q", "Reemplazar"); await p.press("#pal-q", "Enter");
check((await p.locator("#fd-r").count()) === 1, "paleta de comandos ejecuta la orden elegida");
await p.keyboard.press("Escape");

/* ---- Ayuda > Ejemplos ---- */
await view("report"); await tab("Ayuda");
check((await p.locator('#ribbon [data-act="sample"]').count()) === 1, "Ejemplos carga los datos de muestra");

/* ---- menú de campo ---- */
await p.locator("#fieldtree [data-f]").first().evaluate((e) => e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 900, clientY: 300 })));
if (!(await p.locator(".ix-menu").count())) { await p.locator("#fieldtree .tname, #fieldtree summary, #fieldtree button").first().click(); await p.locator("#fieldtree [data-f]").first().click({ button: "right" }); }
check((await p.locator(".ix-menu button", { hasText: /^Nueva medida$/ }).isEnabled()) && (await p.locator(".ix-menu button", { hasText: /^Nueva columna$/ }).isEnabled()), "menú de campo: Nueva medida y Nueva columna activas");
await p.keyboard.press("Escape");

/* ---- Binam Queries ---- */
await view("pq"); await settle(1500);
await p.evaluate(async () => { await newQuery("Prueba", 'let\n    Origen = #table({"a"}, {{1}, {1}, {2}})\nin\n    Origen'); });
await settle(1500);
await p.evaluate(async () => { PQ.selCols = [colNames()[0]]; await A.keepDups(); }); await settle(1500);
const dup = await p.evaluate(() => ({ cols: PQ.run?.columns.length || 0, n: PQ.run?.rows.length, err: PQ.err || "", step: PQ.steps[PQ.steps.length - 1]?.name }));
check(dup.n === 2 && !dup.err && /Duplicados/.test(dup.step), "Conservar duplicados se ejecuta en el motor M " + JSON.stringify(dup));
await p.evaluate(async () => { await A.sort(true, [colNames()[0]]); }); await settle(800);
const n0 = await p.evaluate(() => PQ.steps.length);
await p.evaluate(() => deleteStep(colStep("Table.Sort", colNames()[0]))); await settle(800);
check((await p.evaluate(() => PQ.steps.length)) === n0 - 1 && (await p.evaluate(() => colStep("Table.Sort", colNames()[0]))) < 0, "Borrar orden quita el paso de ordenación");

/* ---- orígenes que estaban deshabilitados ---- */
const newSrc = async (text) => { await p.locator('#view-pq #pq-rib .rbtn[data-l*="Nuevo"]').first().click(); await p.locator(".pq-pop .pq-mi", { hasText: text }).first().click(); await settle(); };
await newSrc("Fuente OData");
check((await p.locator(".pq-back", { hasText: "OData" }).count()) === 1, "Binam Queries > Nuevo origen > Fuente OData abre su cuadro");
await p.keyboard.press("Escape"); await p.evaluate(() => document.querySelectorAll(".pq-back").forEach((x) => x.remove()));
await newSrc("SQL Server");
check((await p.locator("#gdf-srv").isEnabled()), "Binam Queries > Nuevo origen > SQL Server abre su ficha");
await p.evaluate(() => { document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()); setView("report"); ACT.getdata("API web"); });
check((await p.locator("#gdf-path").isEnabled()) && !(await p.locator("#gd-note").isVisible()), "Obtener datos > API web usa el conector Web");
await p.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()));

check(errors.length === 0, "sin errores de página " + errors.slice(0, 3).join(" | "));
await b.close();
