// Opciones medidas en Desktop 2.160 (notes/46 §1): categorías renombradas, página «Editor de Power Query»
// con sus seis casillas, «DirectQuery» y las páginas de scripts con el contrato /api/scripting/* (notes/45).
// Parte 1: servidor falso por page.route. Parte 2: servidor real (la suite corre con APPDATA aislado).
//     node ui_options_script.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
// lib.rs (backend, de Codex) aún no sirve /options_script.js: la suite lo sirve desde disco.
// En producción hará falta la ruta ("/options_script.js" -> OPTIONS_SCRIPT_JS) en crates/binam/src/lib.rs.
const SCRIPT_JS = fs.readFileSync(path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "web", "options_script.js"));
const serveScript = (p) => p.route("**/options_script.js", (r) => r.fulfill({ contentType: "text/javascript; charset=utf-8", body: SCRIPT_JS }));
const url = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
const errors = [];
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
const settle = (p, ms = 300) => p.waitForTimeout(ms);
const WARN = "AVISO-PRUEBA: un script ejecuta código arbitrario con tus permisos, sin sandbox de red.";

async function openOptions(p, cat) {
  await p.locator('.tbi[data-act="options"]').click();
  await p.locator(".mdl-modal").waitFor();
  if (cat) { await p.locator(`.opbox .op-c[data-c="${cat}"]`).click(); await settle(p, 200); }
}

/* ================= parte 1: servidor falso ================= */
{
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => errors.push(String(e)));
  await serveScript(p);
  let S = { python: { enabled: false, home: null }, r: { enabled: false, home: null }, timeout_seconds: 30, warning: WARN };
  const D = { python: [{ home: "D:\\Py\\Python312", version: "Python 3.12.1" }], r: [] };
  const puts = [];
  await p.route("**/api/scripting/**", async (r) => {
    const rq = r.request(), u = new URL(rq.url()).pathname;
    if (u === "/api/scripting/settings" && rq.method() === "GET") return r.fulfill({ json: S });
    if (u === "/api/scripting/detect") return r.fulfill({ json: D });
    if (u === "/api/scripting/settings" && rq.method() === "PUT") {
      const body = JSON.parse(rq.postData() || "{}"); puts.push(body);
      for (const k of ["python", "r"]) if (body[k]) S[k] = { ...S[k], ...body[k] };
      return r.fulfill({ json: S });
    }
    return r.fulfill({ status: 500, json: { error: "inesperado: " + rq.method() + " " + u } });
  });
  await p.goto(url); await p.waitForSelector("#menutabs .mt"); await p.click('#menutabs [data-tab="Inicio"]');
  await openOptions(p);

  // categorías con los nombres medidos en Desktop 2.160 (notes/46 §1)
  const cats = await p.locator(".opbox .op-c").allInnerTexts();
  for (const c of ["Editor de Power Query", "DirectQuery", "Script de R", "Creación de scripts de Python"])
    check(cats.includes(c), "categoría «" + c + "» presente");
  check(!cats.some((c) => /Scripting de|Power Query Editor/.test(c)), "los nombres antiguos («Scripting de R/Python», «Power Query Editor») ya no aparecen");

  // Editor de Power Query: seis casillas, cuatro marcadas y dos desmarcadas (medido)
  await p.locator('.opbox .op-c[data-c="Editor de Power Query"]').click(); await settle(p, 200);
  const pqState = await p.evaluate(() => Object.fromEntries(["pqQueryPanel", "pqFormulaBar", "pqMonoPreview", "pqWhitespace", "pqAllowParam", "pqIntellisense"].map((k) => [k, !!document.querySelector(`input[data-k="${k}"]`)?.checked])));
  check(pqState.pqQueryPanel && pqState.pqFormulaBar && pqState.pqWhitespace && pqState.pqIntellisense && !pqState.pqMonoPreview && !pqState.pqAllowParam, "Editor de Power Query: 4 marcadas y 2 desmarcadas por defecto");
  check(await p.locator('.opbox .op-r').innerText().then((t) => t.includes("Habilite M Intellisense") && t.includes("parametrización")), "Editor de Power Query: textos medidos de Intellisense y parametrización");
  await p.locator('input[data-k="pqFormulaBar"]').uncheck(); await p.locator("#op-ok").click(); await settle(p, 400);
  check(await p.evaluate(() => PQ.opts.formula === false && document.querySelector("#pq-fbar").hidden === true), "casilla «barra de fórmulas» oculta la barra en el editor");
  check(await p.evaluate(() => JSON.parse(localStorage.getItem("binam.options")).pqFormulaBar === false), "la casilla queda persistida en binam.options");
  await p.evaluate(() => localStorage.removeItem("binam.options"));

  // DirectQuery: una casilla y la nota honesta
  await openOptions(p, "DirectQuery");
  check(await p.locator('input[data-k="dqSapHana"]').isVisible() && !(await p.locator('input[data-k="dqSapHana"]').isChecked()), "DirectQuery: «Tratar SAP HANA como origen relacional» desmarcada");
  check((await p.locator(".opbox .op-r").innerText()).includes("Binam Data recupera en vivo las tablas DirectQuery de SQL Server con topes (no es el motor de Desktop)."), "DirectQuery: nota honesta visible (T6: ya hay consulta en vivo, con topes)");
  await p.locator('input[data-k="dqSapHana"]').check(); await p.locator("#op-ok").click(); await settle(p, 200);
  check(await p.evaluate(() => JSON.parse(localStorage.getItem("binam.options")).dqSapHana === true), "DirectQuery: la casilla se persiste");
  await p.evaluate(() => localStorage.removeItem("binam.options"));

  // Script de R: textos medidos, detectados y «Otros»
  await openOptions(p, "Script de R");
  await p.waitForSelector("#optscript-r #os-root-r", { timeout: 10000 });
  await p.waitForFunction(() => !document.querySelector("#os-state-r").textContent, null, { timeout: 10000 });
  const rTxt = await p.locator("#optscript-r").innerText();
  check(rTxt.includes("Para elegir un directorio raíz para R") && rTxt.includes("Directorios detectados de inicio R:") && rTxt.includes("Establezca un directorio raíz para R:") && rTxt.includes("Programa predeterminado del SO para archivos .R") && rTxt.includes("Cómo instalar R") && rTxt.includes("IDE de R detectados:") && rTxt.includes("Cambiar la ubicación de almacenamiento temporal"), "Script de R: textos medidos presentes");
  check(await p.locator("#os-rootrow-r").isVisible() && (await p.locator("#os-root-r option").allInnerTexts()).join() === "Otros", "Script de R sin detectados: solo «Otros» y campo + Examinar visibles");
  check((await p.locator("#os-ide-r option").allInnerTexts()).join() === "Programa predeterminado del SO para archivos .R,Otros", "IDE de R: programa del SO y Otros");

  // la página solo muestra las rutas del contrato (detect/settings), nada más
  const leaked = await p.evaluate(() => /[A-Za-z]:\\(Windows|Users|Program Files)/i.test(document.querySelector("#optscript-r").innerText));
  check(!leaked, "la página de scripts no filtra rutas fuera de las devueltas por la API");

  // elegir raíz propia (ejecución apagada: PUT sin confirmación)
  await p.fill("#os-rootin-r", "D:\\R\\R-4.4.1"); await p.locator("#os-rootin-r").dispatchEvent("change"); await settle(p, 400);
  check(puts.length === 1 && puts[0].r && puts[0].r.home === "D:\\R\\R-4.4.1" && !puts[0].confirm_script_exec, "cambiar el directorio raíz envía PUT /api/scripting/settings con home");
  S.r.home = "D:\\R\\R-4.4.1";

  // activar pide el aviso y Confirmar envía confirm_script_exec
  await p.locator("#os-en-r").check();
  await p.locator("#os-exec-confirm").waitFor();
  check((await p.locator("#os-exec-confirm").innerText()).includes(WARN), "activar muestra el aviso `warning` del servidor");
  await p.locator("#os-exec-confirm button", { hasText: "Cancelar" }).click(); await settle(p, 200);
  check(!(await p.locator("#os-en-r").isChecked()) && puts.length === 1, "Cancelar no activa ni envía PUT");
  await p.locator("#os-en-r").check(); await p.locator("#os-exec-confirm").waitFor();
  await p.locator("#os-exec-confirm #os-confirm").click(); await settle(p, 500);
  check(puts.length === 2 && puts[1].confirm_script_exec === true && puts[1].r.enabled === true && puts[1].r.home === "D:\\R\\R-4.4.1", "Confirmar envía confirm_script_exec:true y enabled:true");
  check(await p.locator("#os-en-r").isChecked(), "tras confirmar el interruptor queda activado");

  // cambiar el intérprete estando activo pide la misma confirmación
  await p.fill("#os-rootin-r", "D:\\R\\otra"); await p.locator("#os-rootin-r").dispatchEvent("change");
  await p.locator("#os-exec-confirm").waitFor(); await settle(p, 200);
  await p.locator("#os-exec-confirm #os-confirm").click(); await settle(p, 500);
  check(puts.length === 3 && puts[2].confirm_script_exec === true && puts[2].r.home === "D:\\R\\otra" && puts[2].r.enabled === undefined, "cambiar el intérprete activo pide confirmación y envía confirm_script_exec");

  // enlaces informativos: el aviso de la app sustituye al diálogo (dlg() cierra los .mdl-modal) y nunca navega
  await p.locator(".op-scripts button", { hasText: "Cómo instalar R" }).click();
  await p.waitForFunction(() => [...document.querySelectorAll(".mdl-modal")].some((m) => m.innerText.includes("Binam Data no instala R")), null, { timeout: 5000 });
  check(true, "«Cómo instalar R» muestra texto informativo sin abrir nada");
  await p.locator(".mdl-modal button", { hasText: "Aceptar" }).click(); await settle(p, 200);

  // Creación de scripts de Python: detectado listado y selección (el aviso cerró Opciones: reabrir)
  await openOptions(p, "Creación de scripts de Python");
  await p.waitForSelector("#optscript-python #os-root-python", { timeout: 10000 });
  await p.waitForFunction(() => !document.querySelector("#os-state-python").textContent, null, { timeout: 10000 });
  const pySel = (await p.locator("#os-root-python option").allInnerTexts()).join("|");
  check(pySel.includes("D:\\Py\\Python312") && pySel.includes("Otros"), "Python: los detectados se listan con «Otros»");
  const pyTxt = await p.locator("#optscript-python").innerText();
  check(pyTxt.includes("Habilitar la ejecución de scripts de Python") && pyTxt.includes("Programa predeterminado del SO para archivos .PY") && pyTxt.includes("Cómo instalar Python"), "Python: interruptor de seguridad y textos");
  await p.locator("#os-root-python").selectOption("D:\\Py\\Python312"); await settle(p, 400);
  check(puts.length === 4 && puts[3].python && puts[3].python.home === "D:\\Py\\Python312" && !puts[3].confirm_script_exec, "elegir un Python detectado envía su home");
  await ctx.close();
}

/* ================= parte 2: servidor real ================= */
{
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 900 } });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => errors.push(String(e)));
  await serveScript(p);
  await p.goto(url); await p.waitForSelector("#menutabs .mt"); await p.click('#menutabs [data-tab="Inicio"]');
  const req = ctx.request, API = url + "/api/scripting/settings";
  const s0 = await (await req.get(API)).json();
  check(s0 && s0.python && s0.python.enabled === false && s0.r.enabled === false && typeof s0.warning === "string" && s0.warning.length > 10, "real: GET devuelve ambos lenguajes apagados y el aviso");
  const det = await (await req.post(url + "/api/scripting/detect")).json();
  check(det && Array.isArray(det.python) && Array.isArray(det.r), "real: POST /api/scripting/detect devuelve arreglos");
  check((await req.put(API, { data: { python: { enabled: true } } })).status() === 403, "real: activar sin confirmación responde 403");
  check((await req.put(API, { data: { python: { enabled: true, home: "Z:\\no-existe" }, confirm_script_exec: true } })).status() === 400, "real: un intérprete ausente responde 400");

  await openOptions(p, "Creación de scripts de Python");
  await p.waitForSelector("#optscript-python", { timeout: 10000 });
  await p.waitForFunction(() => !document.querySelector("#os-state-python") || !document.querySelector("#os-state-python").textContent, null, { timeout: 15000 });
  check(await p.locator("#os-en-python").count() === 1 && !(await p.locator("#os-en-python").isChecked()), "real: la página de Python carga con el servidor y el interruptor apagado");
  const cats = await p.locator(".opbox .op-c").allInnerTexts();
  check(cats.includes("Creación de scripts de Python") && cats.includes("Editor de Power Query") && cats.includes("DirectQuery") && cats.includes("Script de R"), "real: las cuatro categorías medidas presentes");
  await p.keyboard.press("Escape");

  // ida y vuelta real si hay un Python detectado: activar con confirmación y apagar
  if (det.python.length) {
    const home = det.python[0].home;
    const on = await req.put(API, { data: { python: { enabled: true, home }, confirm_script_exec: true } });
    check(on.ok(), "real: PUT con confirm_script_exec activa Python (" + on.status() + ")");
    const off = await req.put(API, { data: { python: { enabled: false } } });
    const s1 = await (await req.get(API)).json();
    check(off.ok() && s1.python.enabled === false, "real: se puede volver a apagar");
  } else console.log("skipped: sin Python detectado para la activación real");
  await ctx.close();
}

const realErr = errors.filter((e) => !/Failed to load resource|ERR_/.test(e));
check(realErr.length === 0, "sin errores de consola (" + realErr.slice(0, 2).join(" | ").slice(0, 160) + ")");
console.log(`${passed} passed, ${failed} failed`);
await browser.close();
