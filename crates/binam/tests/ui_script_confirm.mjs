// Confirmacion central de la ejecucion de scripts (script_confirm.js, contrato de notes/45 y commit 8b2ea15).
// Parte 1: servidor falso por page.route (403 script_confirmation_required, 403 de politica apagada, not_evaluated en /api/m/steps).
// Parte 2: servidor real con el venv de Python de D: (la suite se ejecuta con APPDATA aislado, ver oracle/verify_native.ps1): la politica se activa por la API real con
// confirm_script_exec, se ejecuta un Python.Execute desde la interfaz, un fichero contador en D: demuestra UNA sola ejecucion y la politica se apaga al final.
//   node ui_script_confirm.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url0 = "http://localhost:8787", out = "."] = process.argv.slice(2);
const url = new URL(url0).origin;
fs.mkdirSync(out, { recursive: true });
const VENV = process.env.BINAM_TEST_PYTHON_HOME || "D:\\obi-build\\script\\venv";
const COUNT_DIR = "D:\\obi-build\\scriptconf";
const b = await chromium.launch({ channel: "msedge", headless: true });
const errors = [];
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const WARN = 'AVISO <img src=x onerror="window.__pwn=1"> <b>negrita</b> con tus permisos, sin sandbox de red.';
const NEUTRAL = "No evaluado: confirma la ejecución de scripts";
const COOL = 4600; // el envoltorio espera unos segundos tras cancelar antes de volver a preguntar

async function newPage(ctx) {
  const p = await ctx.newPage();
  p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  p.on("pageerror", (e) => errors.push(String(e)));
  return p;
}
const ctxOpts = { viewport: { width: 1500, height: 950 } };
const privacy = (ctx) => ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const call = (p, m = "x", extra = {}) => p.evaluate(async ([m, extra]) => {
  try { const r = await api("POST", "/api/m/run", { m, limit: 5, ...extra }); return { ok: true, r }; } catch (e) { return { ok: false, msg: e.message, code: e.code }; }
}, [m, extra]);

/* ================= parte 1: servidor falso ================= */
{
  const ctx = await b.newContext(ctxOpts); await privacy(ctx);
  const p = await newPage(ctx);
  const runBodies = [], stepBodies = [];
  let policyOff = false;
  await p.route("**/api/scripting/settings", (r) => (r.request().method() === "GET" ? r.fulfill({ json: { python: { enabled: true, home: "D:\\py" }, r: { enabled: false, home: null }, timeout_seconds: 30, warning: WARN } }) : r.fulfill({ status: 500, json: { error: "PUT no esperado" } })));
  let putSeen = false; p.on("request", (rq) => { if (rq.method() === "PUT" && /\/api\/scripting\/settings/.test(rq.url())) putSeen = true; });
  await p.route("**/api/m/run", (r) => {
    const body = JSON.parse(r.request().postData() || "{}");
    if (!/Execute|^scr$|^x$|^off$/.test(body.m || "")) return r.fallback();
    runBodies.push(body);
    if (body.m === "off") return r.fulfill({ status: 403, json: { error: "La ejecución de scripts de Python está desactivada" } });
    if (body.confirm_run !== true) return r.fulfill({ status: 403, json: { code: "script_confirmation_required", error: "texto-del-servidor-no-mostrado" } });
    return r.fulfill({ json: { kind: "table", columns: ["a"], rows: [[1]], total: 1 } });
  });
  await p.route("**/api/m/steps", (r) => {
    const body = JSON.parse(r.request().postData() || "{}");
    if (!/Execute/.test(body.m || "")) return r.fallback();
    stepBodies.push(body);
    const ok = body.confirm_run === true;
    return r.fulfill({ json: { steps: (body.steps || []).map((name) => (ok ? { name, status: "ok" } : { name, status: "not_evaluated", message: NEUTRAL })) } } );
  });
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  const dlg = () => p.locator("#script-confirm").count();

  // 1. el 403 abre el cuadro con titulo, aviso como texto y foco en Cancelar
  const pend = call(p);
  await p.waitForSelector("#script-confirm");
  check((await p.locator("#script-confirm h2").innerText()) === "Ejecutar scripts", "el 403 script_confirmation_required abre el cuadro «Ejecutar scripts»");
  check((await p.locator("#sc-warn").innerText()) === WARN, "el aviso es el `warning` de GET /api/scripting/settings (texto literal)");
  check((await p.locator("#script-confirm img, #script-confirm b").count()) === 0 && !(await p.evaluate(() => window.__pwn)), "el aviso con <img onerror> se ve como texto: ni elemento ni ejecucion");
  check((await p.evaluate(() => document.activeElement && document.activeElement.id)) === "sc-cancel" && (await p.locator("#sc-confirm").innerText()) === "Confirmar" && (await p.locator("#sc-cancel").innerText()) === "Cancelar", "botones Confirmar y Cancelar, foco inicial en Cancelar");
  // 2. Escape cancela: error claro, sin reintento
  await p.keyboard.press("Escape");
  const c1 = await pend;
  check(!c1.ok && c1.msg === "Ejecución de scripts cancelada" && (await dlg()) === 0, "Escape cancela: error «Ejecución de scripts cancelada» y el cuadro se cierra");
  check(runBodies.length === 1 && runBodies[0].confirm_run === undefined, "cancelar no reintenta la peticion (1 sola llamada, sin confirm_run)");
  // 3. enfriamiento: no vuelve a preguntar en bucle
  const c2 = await call(p);
  check(!c2.ok && c2.msg === "Ejecución de scripts cancelada" && (await dlg()) === 0 && runBodies.length === 2, "durante el enfriamiento no se vuelve a preguntar (falla con el mismo error)");
  check(!putSeen, "cancelar no activa ni cambia la politica de scripting (ningun PUT)");
  // 4. un 403 distinto (politica apagada) se propaga sin cuadro
  const off = await call(p, "off");
  check(!off.ok && off.msg === "La ejecución de scripts de Python está desactivada" && (await dlg()) === 0, "un 403 de politica apagada se propaga con su mensaje y sin cuadro");
  // 5. Cancelar con el boton tambien
  await p.waitForTimeout(COOL);
  const pend2 = call(p); await p.waitForSelector("#script-confirm"); await p.click("#sc-cancel");
  const c3 = await pend2;
  check(!c3.ok && c3.msg === "Ejecución de scripts cancelada", "tras el enfriamiento vuelve a preguntar; el boton Cancelar da el mismo error");
  // 6. Confirmar reintenta la MISMA peticion con confirm_run:true
  await p.waitForTimeout(COOL);
  const n0 = runBodies.length;
  const pend3 = call(p, "Python.Execute(\"1\")"); await p.waitForSelector("#script-confirm"); await p.click("#sc-confirm");
  const ok1 = await pend3;
  const last2 = runBodies.slice(n0);
  check(ok1.ok && last2.length === 2 && last2[0].confirm_run === undefined && last2[1].confirm_run === true && last2[0].m === last2[1].m && last2[1].limit === 5, "Confirmar reintenta la misma peticion con confirm_run:true y devuelve su resultado");
  // 7. recuerda la confirmacion en la sesion: sin cuadro y con confirm_run desde el primer intento
  const n1 = runBodies.length;
  const ok2 = await call(p, "Python.Execute(\"2\")");
  check(ok2.ok && (await dlg()) === 0 && runBodies.length === n1 + 1 && runBodies[n1].confirm_run === true, "un segundo script de la sesion no vuelve a preguntar y ya lleva confirm_run:true");
  check(await p.evaluate(() => { try { return !Object.keys(localStorage).some((k) => /confirm/i.test(k)); } catch (e) { return true; } }), "la confirmacion no se guarda en localStorage");
  check(!putSeen, "confirmar no activa ni cambia la politica de scripting (ningun PUT)");
  await ctx.close();
}

/* ---- Power Query: not_evaluated neutro y accion «Ejecutar» ---- */
{
  const ctx = await b.newContext(ctxOpts); await privacy(ctx);
  const p = await newPage(ctx);
  await p.route("**/api/scripting/settings", (r) => r.fulfill({ json: { python: { enabled: true, home: "D:\\py" }, r: { enabled: false, home: null }, timeout_seconds: 30, warning: WARN } }));
  await p.route("**/api/m/run", (r) => {
    const body = JSON.parse(r.request().postData() || "{}");
    if (!/Python\.Execute/.test(body.m || "")) return r.fallback();
    if (body.confirm_run !== true) return r.fulfill({ status: 403, json: { code: "script_confirmation_required", error: "x" } });
    return r.fulfill({ json: { kind: "table", columns: ["a"], rows: [[1]], total: 1 } });
  });
  await p.route("**/api/m/steps", (r) => {
    const body = JSON.parse(r.request().postData() || "{}");
    if (!/Python\.Execute/.test(body.m || "")) return r.fallback();
    const ok = body.confirm_run === true;
    return r.fulfill({ json: { steps: (body.steps || []).map((name) => (ok ? { name, status: "ok" } : { name, status: "not_evaluated", message: NEUTRAL })) } });
  });
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  const M = 'let\n    Origen = Python.Execute("x = 1")\nin\n    Origen';
  const created = await p.evaluate(async (m) => { try { await api("POST", "/api/queries", { name: "ScrQ", m, load: false }); return true; } catch (e) { return e.message; } }, M);
  check(created === true, "se crea una consulta de script sin evaluarla (" + created + ")");
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.evaluate(() => { setView("pq"); });
  await p.waitForSelector("#script-confirm", { timeout: 15000 });
  await p.click("#sc-cancel");
  await p.waitForSelector("#view-pq .pq-step");
  const step = p.locator("#view-pq .pq-step").first();
  check((await p.locator("#view-pq .pq-step.bad").count()) === 0 && (await p.locator("#view-pq .pq-step .wi").count()) === 0, "paso not_evaluated: sin estado de error (ni rojo ni icono de aviso)");
  check((await step.locator(".msg").innerText()).startsWith(NEUTRAL) && (await step.getAttribute("class")).includes("neutral"), "paso not_evaluated: estado neutro con el mensaje «" + NEUTRAL + "»");
  const colour = await step.locator(".msg").evaluate((e) => getComputedStyle(e).color);
  check(colour !== "rgb(164, 38, 44)", "el mensaje neutro no usa el rojo de error (" + colour + ")");
  check(await step.locator(".nm").evaluate((e) => getComputedStyle(e).textDecorationLine) === "none", "el paso no se tacha");
  check((await step.locator("a.pq-run-script").innerText()) === "Ejecutar", "accion «Ejecutar» en el paso no evaluado");
  await p.waitForTimeout(COOL);
  await step.locator("a.pq-run-script").click();
  await p.waitForSelector("#script-confirm"); await p.click("#sc-confirm");
  await p.waitForFunction(() => !document.querySelector("#view-pq .pq-step .pq-neutral") && !/Cargando/.test(document.querySelector("#pq-foot-l")?.textContent || ""), null, { timeout: 15000 });
  check((await p.locator("#view-pq .pq-step .pq-neutral").count()) === 0 && (await p.locator("#view-pq .pq-step.bad").count()) === 0 && await p.evaluate(() => PQ.run && PQ.run.total === 1), "«Ejecutar» confirma, recarga la vista previa y los pasos dejan de estar sin evaluar");
  await ctx.close();
}

/* ================= parte 2: servidor real ================= */
{
  const ctx = await b.newContext(ctxOpts); await privacy(ctx);
  const p = await newPage(ctx);
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  const req = ctx.request, API = url + "/api/scripting/settings";
  const hasVenv = fs.existsSync(VENV + "\\Scripts\\python.exe");
  const s0 = await (await req.get(API)).json();
  if (!hasVenv) console.log("skipped: sin venv de Python en " + VENV);
  else if (s0.python.enabled || s0.r.enabled) console.log("skipped: el servidor no tiene APPDATA aislado (hay scripts habilitados): no se toca la politica real del usuario");
  else {
    fs.mkdirSync(COUNT_DIR, { recursive: true });
    const counter = COUNT_DIR + "\\contador_" + Date.now() + ".txt";
    const lines = () => (fs.existsSync(counter) ? fs.readFileSync(counter, "utf8").split("\n").filter(Boolean).length : 0);
    try {
      const put = await req.put(API, { data: { python: { enabled: true, home: VENV }, confirm_script_exec: true } });
      check(put.ok(), "real: la API activa Python con confirm_script_exec (estado " + put.status() + ")");
      const script = `open(r"${counter.replace(/\\/g, "/")}", "a").write("x\\n")\nimport pandas as pd\ndf = pd.DataFrame({"a": [1, 2], "b": ["x", "y"]})`;
      // sin confirmar, el servidor real responde 403 con el codigo del contrato y no ejecuta nada
      const raw = await req.post(url + "/api/m/run", { data: { m: `Python.Execute("${script.replace(/"/g, '""').replace(/\n/g, "#(lf)")}")`, limit: 5 } });
      check(lines() === 0, "real: una peticion sin confirm_run no ejecuta el script (contador 0, estado " + raw.status() + ")");
      await p.evaluate((n) => ACT.getdata(n), "Script de Python"); await p.waitForSelector("#gds-script");
      await p.waitForFunction(() => document.querySelector("#gds-info").textContent.length > 0); await p.waitForTimeout(200);
      await p.fill("#gds-script", script);
      await p.click("#gds-ok"); await p.waitForSelector("#script-confirm");
      check((await p.locator("#sc-warn").innerText()).length > 20, "real: el cuadro central trae el `warning` del servidor");
      await p.click("#sc-confirm");
      await p.waitForFunction(() => PQ.list.some((q) => q.name === "Script de Python"), null, { timeout: 90000 });
      await p.locator("td", { hasText: /^y$/ }).first().waitFor({ timeout: 30000 }).catch(() => {});
      await p.waitForTimeout(1200);
      check(await p.locator("td", { hasText: /^y$/ }).first().isVisible().catch(() => false), "real: «Aceptar» crea la consulta y la vista previa muestra los datos");
      check(lines() === 1, "real: el script se ejecuto UNA sola vez en todo el flujo (Aceptar, vista previa y pasos; cache del servidor): " + lines() + " linea(s) en el contador");
      check((await p.locator("#script-confirm").count()) === 0, "real: no se pregunto una segunda vez");
      await p.screenshot({ path: out + "/script_confirm_real.png" });
    } finally {
      const off = await req.put(API, { data: { python: { enabled: false } } });
      const s1 = await (await req.get(API)).json();
      check(off.ok() && s1.python.enabled === false && s1.r.enabled === false, "real: al final la politica queda apagada");
      try { fs.rmSync(counter, { force: true }); } catch (e) { /* ya borrado */ }
    }
  }
  await ctx.close();
}

const real = errors.filter((e) => !/Failed to load resource|ERR_|status of 403/.test(e));
check(real.length === 0, "sin errores de consola (" + real.slice(0, 2).join(" | ").slice(0, 160) + ")");
await b.close();
console.log(`${pass} passed, ${fail} failed`);
