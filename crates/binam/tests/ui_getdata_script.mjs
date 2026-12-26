// Obtener datos > Otro > «Script de Python» / «Script de R» (textos medidos en Desktop 2.160, notes/46 §2).
// Parte 1: servidor falso por page.route para /api/scripting/* y /api/m/run (estados: sin interprete, desactivado, activado; escape del literal M; confirmacion; cancelar).
// Parte 2: servidor real con el venv de Python de D: (la suite se ejecuta con APPDATA aislado, ver oracle/verify_native.ps1); la politica se activa por la API real
// con confirm_script_exec y se apaga al final.     node ui_getdata_script.mjs <url> <outdir>
// Contrato nuevo del servidor (notes/45, commit 8b2ea15): /api/m/run responde 403 script_confirmation_required sin confirm_run:true; el aviso de ejecucion ya no es del cuadro
// (#gds-confirm) sino del envoltorio central script_confirm.js (#script-confirm, #sc-warn, #sc-confirm, #sc-cancel), que reintenta con confirm_run:true.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url0 = "http://localhost:8787", out = "."] = process.argv.slice(2);
const url = new URL(url0).origin;
fs.mkdirSync(out, { recursive: true });
const VENV = process.env.BINAM_TEST_PYTHON_HOME || "D:\\obi-build\\script\\venv";
const b = await chromium.launch({ channel: "msedge", headless: true });
const errors = [];
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const WARN = "AVISO-PRUEBA: un script ejecuta código arbitrario con tus permisos, sin sandbox de red.";
const MARK = "MARCA_SECRETA_42";
const SCRIPT = `import pandas as pd\n# ${MARK} "comillas" #(no) \ttab\ndf = pd.DataFrame({"a": [1, 2], "b": ["x", "y"]})`;
const EXPECT_LIT = `"import pandas as pd#(lf)# ${MARK} ""comillas"" #(#)(no) #(tab)tab#(lf)df = pd.DataFrame({""a"": [1, 2], ""b"": [""x"", ""y""]})"`;

async function newPage(ctx) {
  const p = await ctx.newPage();
  p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  p.on("pageerror", (e) => errors.push(String(e)));
  return p;
}
const settle = (p, ms = 250) => p.waitForTimeout(ms);
async function openScript(p, name, stay = false) {
  if (stay) { await p.evaluate((n) => ACT.getdata(n), name); await p.waitForSelector("#gds-script"); await p.waitForFunction(() => document.querySelector("#gds-info").textContent.length > 0); await settle(p, 200); return; }
  await p.goto(url); await p.waitForSelector("#menutabs .mt"); await p.click('#menutabs [data-tab="Inicio"]');
  await p.click('.rbtn[data-act="getdata"]'); await p.waitForSelector('.mdl-menu[data-menu="getdata"]');
  await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click(); await settle(p);
  await p.locator('.gd-sb[data-p="Nuevo"]').click(); await p.fill("#gd-q", "script"); await settle(p, 200);
  await p.locator(`.gd-it[data-n="${name}"]`).click(); await p.waitForSelector("#gds-script");
  await p.waitForFunction(() => document.querySelector("#gds-info") && document.querySelector("#gds-info").textContent.length > 0, null, { timeout: 30000 }); await settle(p, 200);
}

/* ================= parte 1: servidor falso ================= */
{
  const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
  const p = await newPage(ctx);
  let S = { python: { enabled: false, home: null }, r: { enabled: false, home: null }, timeout_seconds: 30, warning: WARN };
  let D = { python: [], r: [] };
  const runs = [], settingsCalls = [];
  let gate403 = 0;
  let firstRows = [["df", "[Table]"]], secondCols = ["a", "b"], secondRows = [[1, "x"], [2, "y"]];
  await p.route("**/api/scripting/**", async (r) => {
    const rq = r.request(), u = new URL(rq.url()).pathname;
    settingsCalls.push(rq.method() + " " + u);
    if (u === "/api/scripting/settings" && rq.method() === "GET") return r.fulfill({ json: S });
    if (u === "/api/scripting/detect") return r.fulfill({ json: D });
    return r.fulfill({ status: 500, json: { error: "no esperado en la prueba: " + rq.method() + " " + u } });
  });
  await p.route("**/api/m/run", async (r) => {
    const body = JSON.parse(r.request().postData() || "{}");
    if (!/Python\.Execute|R\.Execute/.test(body.m || "")) return r.fallback();
    // Contrato real: sin confirm_run:true el servidor responde 403 y no ejecuta nada.
    if (body.confirm_run !== true) { gate403++; return r.fulfill({ status: 403, json: { code: "script_confirmation_required", error: "texto-del-servidor-no-mostrado" } }); }
    runs.push(body.m);
    if (/df1 = /.test(body.m) || /Tipo cambiado/.test(body.m)) return r.fulfill({ json: { columns: secondCols, rows: secondRows, total: secondRows.length } });
    return r.fulfill({ json: { columns: ["Name", "Value"], rows: firstRows, total: firstRows.length } });
  });
  const carrying = [];
  p.on("request", (rq) => { const d = rq.postData() || ""; if (d.includes(MARK)) carrying.push(new URL(rq.url()).pathname); });
  p.on("request", (rq) => { const d = rq.postData() || ""; if (d.includes(MARK) && new URL(rq.url()).pathname !== "/api/m/run") console.log("  ruta con script: " + rq.method() + " " + rq.url()); });
  const info = () => p.locator("#gds-info").innerText();
  const okDis = () => p.locator("#gds-ok").isDisabled();

  // 1. R sin interprete: aviso medido y Aceptar deshabilitado
  await openScript(p, "Script de R");
  check((await p.locator(".gdf-h").innerText()) === "Script de R" && (await p.locator('label[for="gds-script"]').innerText()) === "Script", "cuadro «Script de R»: título y área «Script»");
  check((await info()) === "R no está instalado. Para instalarlo e iniciar el script, vaya a Opciones y configuración > Opciones > Opciones de R." && await okDis(), "sin R: aviso medido y «Aceptar» deshabilitado");
  check((await p.locator("#gds-cancel").innerText()) === "Cancelar" && (await p.locator("#gds-ok").innerText()) === "Aceptar", "botones «Aceptar» y «Cancelar»");
  await p.click("#gds-cancel"); check((await p.locator(".mdl-modal").count()) === 0, "Cancelar cierra el cuadro");

  // 2. Python sin interprete (texto de Python no medido, equivalente al de R)
  await openScript(p, "Script de Python");
  check((await info()) === "Python no está instalado. Para instalarlo e iniciar el script, vaya a Opciones y configuración > Opciones > Opciones de Python." && await okDis(), "sin Python: aviso equivalente (texto de Python no medido) y «Aceptar» deshabilitado");
  await p.click("#gds-cancel");

  // 3. Python detectado pero ejecución apagada en Binam Data
  D = { python: [{ home: "C:\\Py\\Python312", version: "Python 3.12.1" }], r: [] };
  await openScript(p, "Script de Python");
  check((await info()) === "La ejecución de scripts de Python está desactivada: actívala en Opciones > Creación de scripts de Python" && await okDis(), "con Python y ejecución apagada: aviso de desactivado y «Aceptar» deshabilitado");
  await p.fill("#gds-script", "print(1)"); check(await okDis(), "escribir un script no habilita «Aceptar» si está desactivado");
  check(!settingsCalls.some((c) => c.startsWith("PUT")), "el cuadro nunca activa la política (ningún PUT a /api/scripting/settings)");
  await p.click("#gds-cancel");

  // 4. activado: texto medido con el directorio elegido en los ajustes
  S.python = { enabled: true, home: "D:\\entornos\\consulta" };
  await openScript(p, "Script de Python");
  check((await info()) === "El script se ejecutará con la instalación de Python siguiente: D:\\entornos\\consulta. Para establecer la configuración y cambiar la instalación de Python que quiere ejecutar, vaya a Opciones y configuración." && !(await okDis()), "activado: texto medido con el directorio de los ajustes y «Aceptar» habilitado");
  check(runs.length === 0, "abrir el cuadro no ejecuta nada");
  const q0 = await p.evaluate(() => PQ.list.length);

  // 5. cancelar no crea nada
  await p.fill("#gds-script", SCRIPT); await p.click("#gds-cancel");
  check((await p.locator(".mdl-modal").count()) === 0 && runs.length === 0 && (await p.evaluate(() => PQ.list.length)) === q0, "Cancelar no crea consulta ni ejecuta nada");

  // 6. aviso de seguridad la primera vez; cancelar el aviso no ejecuta ni crea
  await openScript(p, "Script de Python");
  await p.fill("#gds-script", SCRIPT); await p.click("#gds-ok"); await p.waitForSelector("#script-confirm");
  check((await p.locator("#sc-warn").innerText()) === WARN, "primer uso: el aviso muestra el texto `warning` de GET /api/scripting/settings");
  check(await p.evaluate(() => document.activeElement && document.activeElement.id) === "sc-cancel", "el aviso abre con el foco en Cancelar");
  await p.click("#sc-cancel"); await settle(p);
  check(runs.length === 0 && gate403 === 1 && (await p.evaluate(() => PQ.list.length)) === q0 && await p.locator("#gds-script").count() === 1 && (await p.locator("#gds-err").innerText()) === "Ejecución de scripts cancelada", "Cancelar el aviso: no se ejecuta, no se crea, el cuadro sigue abierto y dice «Ejecución de scripts cancelada»");
  await p.waitForTimeout(4500); // enfriamiento del envoltorio tras cancelar (no vuelve a preguntar en bucle)

  // 7. confirmar: se ejecuta de forma explicita, se escapa el literal y se crea la consulta con el M medido
  await p.click("#gds-ok"); await p.waitForSelector("#script-confirm"); await p.click("#sc-confirm");
  await p.waitForFunction(() => PQ.list.some((q) => q.name === "Script de Python"), null, { timeout: 15000 });
  const m1 = await p.evaluate(() => PQ.list.find((q) => q.name === "Script de Python").m);
  const lit = EXPECT_LIT;
  check(m1 === `let\n    Origen = Python.Execute(${lit}),\n    df1 = Origen{[Name="df"]}[Value],\n    #"Tipo cambiado" = Table.TransformColumnTypes(df1,{{"a", Int64.Type}, {"b", type text}})\nin\n    #"Tipo cambiado"`, "«Aceptar» crea la consulta con el M medido (Origen, df1 y Tipo cambiado)");
  check(runs.length >= 2 && runs.every((x) => x.includes(lit)), "el script se escapa como literal M (comillas dobladas, #(lf), #(tab), #( -> #(#)()");
  check(carrying.length > 0 && carrying.every((x) => /^\/api\/m\/(run|steps)$/.test(x)), "el texto del script solo viaja a /api/m/* de Binam Data (run y steps del editor)");

  // 8. segunda vez en la misma sesion: sin nuevo aviso
  await openScript(p, "Script de Python", true);
  await p.fill("#gds-script", "x = 5"); firstRows = [];
  await p.click("#gds-ok"); await p.waitForFunction(() => PQ.list.filter((q) => q.name.startsWith("Script de Python")).length === 2, null, { timeout: 15000 }).catch(() => {});
  // la sesión de PQ se reinicia al abrir la página (goto): comprobamos solo el aviso y el M sin df
  check(await p.locator("#script-confirm").count() === 0, "tras confirmar una vez, no se vuelve a pedir en la sesión");
  const m2 = await p.evaluate(() => (PQ.list.find((q) => /Script de Python/.test(q.name) && /x = 5/.test(q.m)) || {}).m);
  check(m2 === `let\n    Origen = Python.Execute("x = 5")\nin\n    Origen`, "script sin DataFrame: la consulta queda en el paso Origen para navegar la tabla Name/Value");

  // 9. nada se ejecuto al cargar la pagina
  await p.goto(url); await p.waitForSelector("#menutabs .mt"); await settle(p, 800);
  const before = runs.length; await settle(p, 500);
  check(runs.length === before, "cargar la página no ejecuta scripts");
  await ctx.close();
}

/* ================= parte 2: servidor real ================= */
{
  const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
  const p = await newPage(ctx);
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  const req = ctx.request, API = url + "/api/scripting/settings";
  const hasVenv = fs.existsSync(VENV + "\\Scripts\\python.exe");
  const s0 = await (await req.get(API)).json();
  check(s0.python.enabled === false && s0.r.enabled === false, "real: ambos lenguajes empiezan apagados (APPDATA aislado)");
  const det = await (await req.post(url + "/api/scripting/detect")).json();
  await openScript(p, "Script de R");
  const infoR = await p.locator("#gds-info").innerText();
  check(await p.locator("#gds-ok").isDisabled() && (det.r.length === 0 ? infoR.startsWith("R no está instalado.") : infoR.startsWith("La ejecución de scripts de R está desactivada")), "real: R sin habilitar deja «Aceptar» deshabilitado (" + infoR.slice(0, 40) + "…)");
  await p.click("#gds-cancel");
  await openScript(p, "Script de Python");
  const infoP = await p.locator("#gds-info").innerText();
  check(await p.locator("#gds-ok").isDisabled() && (det.python.length === 0 ? infoP.startsWith("Python no está instalado.") : infoP.startsWith("La ejecución de scripts de Python está desactivada")), "real: Python desactivado deja «Aceptar» deshabilitado (" + infoP.slice(0, 44) + "…)");
  await p.click("#gds-cancel");
  if (!hasVenv) { console.log("skipped: sin venv de Python en " + VENV); }
  else {
    try {
      const put = await req.put(API, { data: { python: { enabled: true, home: VENV }, confirm_script_exec: true } });
      check(put.ok(), "real: la API activa Python con confirm_script_exec (estado " + put.status() + ")");
      await openScript(p, "Script de Python");
      const infoOn = await p.locator("#gds-info").innerText();
      check(infoOn.startsWith("El script se ejecutará con la instalación de Python siguiente: " + VENV) && await p.locator("#gds-ok").isEnabled(), "real: activado muestra el directorio elegido y habilita «Aceptar»");
      await p.fill("#gds-script", SCRIPT);
      await p.click("#gds-ok"); await p.waitForSelector("#script-confirm");
      check((await p.locator("#sc-warn").innerText()).length > 20, "real: el aviso trae el texto de `warning` del servidor");
      await p.click("#sc-confirm");
      await p.waitForFunction(() => PQ.list.some((q) => q.name === "Script de Python"), null, { timeout: 60000 });
      const m = await p.evaluate(() => PQ.list.find((q) => q.name === "Script de Python").m);
      check(m.includes("Python.Execute(" + EXPECT_LIT + ")") && m.includes('df1 = Origen{[Name="df"]}[Value]') && m.includes("Table.TransformColumnTypes(df1,"), "real: el M creado lleva el script escapado, df1 y Tipo cambiado");
      const rr = await req.post(url + "/api/m/run", { data: { m, limit: 50, confirm_run: true } }); // contrato 8b2ea15: sin confirm_run:true el servidor responde 403
      const rj = await rr.json();
      check(rr.ok() && JSON.stringify(rj.columns) === '["a","b"]' && JSON.stringify(rj.rows) === '[[1,"x"],[2,"y"]]', "real: la consulta devuelve los datos del DataFrame " + JSON.stringify(rj.rows));
      await p.locator("td", { hasText: /^y$/ }).first().waitFor({ timeout: 20000 }).catch(() => {});
      check(await p.locator("td", { hasText: /^y$/ }).first().isVisible().catch(() => false), "real: la vista previa del editor muestra los datos (x, y)");
      await p.screenshot({ path: out + "/getdata_script_real.png" });
    } finally {
      const off = await req.put(API, { data: { python: { enabled: false } } });
      const s1 = await (await req.get(API)).json();
      check(off.ok() && s1.python.enabled === false && s1.r.enabled === false, "real: al final la política queda apagada");
    }
  }
  await ctx.close();
}

const real = errors.filter((e) => !/Failed to load resource|ERR_/.test(e));
check(real.length === 0, "sin errores de consola (" + real.slice(0, 2).join(" | ").slice(0, 160) + ")");
await b.close();
console.log(`${pass} passed, ${fail} failed`);
