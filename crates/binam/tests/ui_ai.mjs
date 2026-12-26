// Asistente IA (F7 fase A): interfaz contra un proveedor falso que sirve el contrato de /api/ai/* (docs/AI.md, ai_contract.md).
// settings, key y test se sirven con page.route. El chat usa un envoltorio de fetch inyectado en la página para controlar
// el SSE evento a evento (page.route entregaría el cuerpo de golpe y no se vería el streaming incremental).
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const webDir = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "web");
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
const SECRET = "sk-SECRET-1234567890";
const fake = {
  settings: { enabled: false, profile: { name: "Local", provider: "openai_compat", base_url: "http://localhost:11434", model: "llama" }, data_level: "schema", has_key: false, network_allowed: false },
  ctxUrls: [], puts: [], key: null, tests: 0, chatBodies: [], chatStatus: null, propCalls: [],
};
const json = (route, status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });

async function exercise() {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    // Proveedor falso de chat: SSE controlado por la prueba (window.__push) y cancelable.
    const real = window.fetch.bind(window);
    window.fetch = (input, init) => {
      const u = typeof input === "string" ? input : input.url;
      if (!u.endsWith("/api/ai/chat") || window.__chatMode !== "stream") return real(input, init);
      window.__chatBody = JSON.parse(init.body);
      const enc = new TextEncoder();
      let ctl;
      const body = new ReadableStream({ start(c) { ctl = c; } });
      init.signal?.addEventListener("abort", () => { window.__aborted = true; ctl.error(new DOMException("Aborted", "AbortError")); });
      window.__push = (s) => ctl.enqueue(enc.encode(s));
      window.__end = () => ctl.close();
      return Promise.resolve(new Response(body, { status: 200, headers: { "Content-Type": "text/event-stream" } }));
    };
  });
  // El servidor aún puede no servir /ai.js: se entrega desde disco (si ya lo sirve, es el mismo contenido).
  await page.route("**/ai.js", (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: fs.readFileSync(path.join(webDir, "ai.js"), "utf8") }));
  await page.route("**/api/ai/settings", async (r) => {
    if (r.request().method() === "PUT") {
      const b = r.request().postDataJSON();
      const u = b.profile?.base_url || "";
      if (!/^https:\/\//.test(u) && !/^http:\/\/(localhost|127\.0\.0\.1)/.test(u)) return json(r, 400, { error: "URL base no permitida" });
      fake.puts.push(b);
      if (b.data_level === "aggregates" && fake.settings.data_level !== "aggregates" && b.confirm_data_level !== true) return json(r, 400, { error: "confirmar nivel de datos" });
      if (b.max_rows !== undefined && !(b.max_rows >= 1 && b.max_rows <= 200)) return json(r, 400, { error: "max_rows fuera de rango" });
      if (b.data_level) fake.settings.data_level = b.data_level;
      if (b.max_rows !== undefined) fake.settings.max_rows = b.max_rows;
      if (b.enabled !== undefined) fake.settings.enabled = b.enabled;
      if (b.profile) fake.settings.profile = { ...fake.settings.profile, ...b.profile };
    }
    return json(r, 200, fake.settings);
  });
  await page.route("**/api/ai/context*", (r) => {
    fake.ctxUrls.push(r.request().url());
    return json(r, 200, { schema_text: '<img src=x onerror="window.__xss=2"> Tabla Ventas(Importe)', schema_tables: 2, bytes: 4321, data_level: fake.settings.data_level, max_rows: fake.settings.max_rows || 50, tools: fake.settings.data_level === "aggregates" ? ["get_schema", "validate_dax", "run_dax"] : [] });
  });
  await page.route("**/api/ai/key", (r) => {
    if (r.request().method() === "PUT") { fake.key = r.request().postDataJSON().key; fake.settings.has_key = true; }
    else { fake.key = null; fake.settings.has_key = false; }
    return r.fulfill({ status: 204 });
  });
  await page.route("**/api/ai/test", (r) => { fake.tests++; return json(r, 200, { ok: true, message: "pong", latency_ms: 42 }); });
  await page.route("**/api/ai/chat", (r) => {
    fake.chatBodies.push(r.request().postDataJSON());
    const st = fake.chatStatus;
    return json(r, st, { error: st === 403 ? "red no permitida" : "x" });
  });
  await page.route("**/api/ai/proposals/**", (r) => {
    const m = /\/api\/ai\/proposals\/([^/]+)\/(applied|discarded)/.exec(r.request().url());
    let body = null;
    try { body = r.request().postDataJSON(); } catch { /* sin cuerpo */ }
    fake.propCalls.push({ id: m ? decodeURIComponent(m[1]) : "?", path: m ? m[2] : "?", body });
    return json(r, 200, { ok: true });
  });
  await page.goto(url);
  await page.waitForSelector("#ai-open", { state: "attached" });
  check(await page.locator("#ai-open").isHidden(), "con el asistente desactivado no hay botón en la barra de estado");

  // --- Ajustes ---
  await page.getByRole("button", { name: "Configuración", exact: true }).click();
  await page.locator(".opbox [data-c='Asistente IA']").click();
  await page.locator("#ai-enabled").waitFor();
  check(await page.locator("#ai-level").isEnabled() && (await page.locator("#ai-level").inputValue()) === "schema" && await page.locator("#ai-level option").count() === 2, "nivel de datos: selector con solo esquema por defecto");
  check(await page.locator("#ai-maxrows").isDisabled(), "max_rows deshabilitado con solo esquema");
  const warn = await page.locator("#ai-warn").innerText();
  check(/esquema/i.test(warn) && /Nunca se envían filas/i.test(warn), "aviso de qué datos salen (esquema sin filas)");
  check(/Permitir conexiones de red/.test(await page.locator("#ai-net").innerText()), "aviso de que la URL no local necesita permitir red");
  check(!/copilot/i.test(await page.locator(".opbox").innerText()), "la interfaz no usa la palabra Copilot");
  await page.locator("#ai-enabled").check();
  await page.locator("#ai-name").fill("Mi perfil");
  await page.locator("#ai-model").fill("modelo-x");
  await page.locator("#ai-url").fill("ftp://malo");
  await page.locator("#ai-save").click();
  await page.waitForFunction(() => /no permitida/.test(document.querySelector("#ai-msg").textContent));
  check(fake.settings.enabled === false, "una URL rechazada (400) muestra el error y no activa");
  await page.locator("#ai-url").fill("https://api.ejemplo.test/v1");
  await page.locator("#ai-save").click();
  await page.waitForFunction(() => /guardados/.test(document.querySelector("#ai-msg").textContent));
  check(fake.settings.enabled && fake.settings.profile.model === "modelo-x" && fake.settings.profile.name === "Mi perfil", "guardar envía activar y perfil");

  await page.locator("#ai-key").fill(SECRET);
  await page.locator("#ai-keysave").click();
  await page.waitForFunction(() => /Clave guardada\./.test(document.querySelector("#ai-msg").textContent));
  check(fake.key === SECRET, "la clave se envía por PUT /api/ai/key");
  check((await page.locator("#ai-key").inputValue()) === "", "el campo de clave se vacía tras guardarla");
  const dom = await page.evaluate(() => document.documentElement.outerHTML + [...document.querySelectorAll("input,textarea")].map((e) => e.value).join("|"));
  check(!dom.includes(SECRET), "la clave no aparece en el DOM");
  const stores = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]) + document.cookie);
  check(!stores.includes(SECRET), "la clave no está en localStorage, sessionStorage ni cookies");
  check(!JSON.stringify(fake.settings).includes(SECRET) && fake.settings.has_key, "los ajustes solo exponen has_key");
  await page.locator("#ai-test").click();
  await page.waitForFunction(() => /pong/.test(document.querySelector("#ai-msg").textContent));
  check(fake.tests === 1 && /42 ms/.test(await page.locator("#ai-msg").innerText()), "«Probar conexión» llama a /api/ai/test y muestra el resultado");
  await page.locator("#op-ok").click();

  // --- Chat ---
  await page.locator("#ai-open").waitFor({ state: "visible" });
  await page.locator("#ai-open").click();
  await page.locator("#ai-panel").waitFor({ state: "visible" });
  await page.evaluate(() => (window.__chatMode = "stream"));
  await page.locator("#ai-input").fill("¿Qué tablas hay?");
  await page.locator("#ai-send").click();
  await page.waitForFunction(() => window.__push);
  check(await page.locator("#ai-cancel").isVisible() && await page.locator("#ai-send").isDisabled(), "durante la respuesta se ofrece cancelar");
  const body = await page.evaluate(() => window.__chatBody);
  check(body.include_schema === true && body.messages.at(-1).content === "¿Qué tablas hay?" && body.messages.at(-1).role === "user", "el chat envía mensajes e include_schema");
  await page.evaluate(() => window.__push('data: {"delta":"Hola"}\n\n'));
  await page.waitForFunction(() => document.querySelector("#ai-log .ai-a")?.textContent === "Hola");
  const mid = await page.locator("#ai-log .ai-a").innerText();
  await page.evaluate(() => window.__push('data: {"delta":", mundo"}\n\ndata: {"del'));
  await page.waitForFunction(() => document.querySelector("#ai-log .ai-a")?.textContent === "Hola, mundo");
  check(mid === "Hola", "streaming incremental: el texto crece antes de terminar");
  await page.evaluate(() => window.__push('ta":"!"}\n\ndata: {"done":true,"sent":{"schema_tables":3,"bytes":512}}\n\n'));
  await page.evaluate(() => window.__end());
  await page.waitForFunction(() => /Enviado/.test(document.querySelector("#ai-sent").textContent));
  check((await page.locator("#ai-log .ai-a").innerText()) === "Hola, mundo!", "un evento partido entre trozos se reensambla");
  check(/3 tablas.*512 bytes.*sin filas/.test(await page.locator("#ai-sent").innerText()), "indicador de lo enviado (sent)");
  check(await page.locator("#ai-send").isEnabled() && await page.locator("#ai-cancel").isHidden(), "al terminar se restablece el panel");

  // XSS: texto del proveedor siempre como texto.
  await page.locator("#ai-input").fill("xss");
  await page.locator("#ai-send").click();
  await page.waitForFunction(() => window.__push && document.querySelectorAll("#ai-log .ai-a").length === 2);
  const evil = '<img src=x onerror="window.__xss=1"><b>negrita</b>';
  await page.evaluate((t) => { window.__push("data: " + JSON.stringify({ delta: t }) + "\n\n"); window.__push('data: {"done":true,"sent":{"schema_tables":0,"bytes":0}}\n\n'); window.__end(); }, evil);
  await page.waitForFunction(() => document.querySelectorAll("#ai-log .ai-a")[1]?.textContent.includes("onerror"));
  await page.waitForTimeout(300);
  check((await page.locator("#ai-log .ai-a").nth(1).innerText()) === evil, "un delta con <img onerror> se muestra como texto");
  check(await page.locator("#ai-log img, #ai-log b").count() === 0 && await page.evaluate(() => window.__xss === undefined), "no se crea ningún elemento ni se ejecuta el manejador");

  // Cancelar.
  await page.locator("#ai-input").fill("cancelar");
  await page.locator("#ai-send").click();
  await page.waitForFunction(() => window.__push && document.querySelectorAll("#ai-log .ai-a").length === 3);
  await page.evaluate(() => { window.__aborted = false; window.__push('data: {"delta":"parcial"}\n\n'); });
  await page.waitForFunction(() => document.querySelectorAll("#ai-log .ai-a")[2]?.textContent === "parcial");
  await page.locator("#ai-cancel").click();
  await page.waitForFunction(() => window.__aborted === true);
  await page.locator("#ai-send:enabled").waitFor();
  check(await page.locator("#ai-cancel").isHidden() && /Cancelado/.test(await page.locator("#ai-sent").innerText()), "cancelar aborta la petición y libera el panel");
  check((await page.locator("#ai-log .ai-a").nth(2).innerText()) === "parcial" && await page.locator("#ai-log .ai-e").count() === 0, "lo recibido se conserva y cancelar no es un error");

  // Error dentro del flujo.
  await page.locator("#ai-input").fill("error");
  await page.locator("#ai-send").click();
  await page.waitForFunction(() => window.__push && document.querySelectorAll("#ai-log .ai-a").length === 4);
  await page.evaluate(() => { window.__push('data: {"error":"proveedor caído"}\n\n'); window.__end(); });
  await page.locator("#ai-log .ai-e").waitFor();
  check((await page.locator("#ai-log .ai-e").innerText()) === "proveedor caído", "un evento de error del flujo se muestra");

  // Errores HTTP.
  await page.evaluate(() => (window.__chatMode = "route"));
  for (const [st, re] of [[401, /clave.*401/i], [403, /Red no permitida.*Seguridad/], [429, /429/]]) {
    fake.chatStatus = st;
    await page.locator("#ai-input").fill("http " + st);
    await page.locator("#ai-send").click();
    await page.waitForFunction((n) => document.querySelectorAll("#ai-log .ai-e").length === n, st === 401 ? 2 : st === 403 ? 3 : 4);
    const txt = await page.locator("#ai-log .ai-e").last().innerText();
    check(re.test(txt), `error HTTP ${st} con mensaje claro`);
  }
  check(await page.locator("#ai-send").isEnabled(), "tras un error se puede volver a enviar");

  // --- Fase B: nivel Agregados, contexto y herramientas ---
  await page.getByRole("button", { name: "Configuración", exact: true }).click();
  await page.locator(".opbox [data-c='Asistente IA']").click();
  await page.locator("#ai-level").waitFor();
  await page.locator("#ai-level").selectOption("aggregates");
  await page.locator("#ai-confirm").waitFor();
  const cdlg = await page.locator("#ai-confirm").innerText();
  check(/max_rows/.test(cdlg) && /nunca tablas completas/i.test(cdlg), "elegir Agregados abre un cuadro que explica qué sale (max_rows, nunca tablas completas)");
  await page.locator("#ai-agg-no").click();
  check((await page.locator("#ai-level").inputValue()) === "schema" && await page.locator("#ai-confirm").count() === 0, "cancelar el cuadro vuelve a Solo esquema");
  await page.locator("#ai-level").selectOption("aggregates");
  await page.locator("#ai-agg-yes").click();
  const w2 = await page.locator("#ai-warn").innerText();
  check(/run_dax/.test(w2) && /hasta max_rows filas/.test(w2) && /nunca tablas completas/i.test(w2), "el aviso de Agregados indica filas por resultado de DAX");
  check(await page.locator("#ai-maxrows").isEnabled() && (await page.locator("#ai-maxrows").inputValue()) === "50", "max_rows habilitado con valor 50");
  await page.locator("#ai-maxrows").fill("500");
  await page.locator("#ai-save").click();
  await page.waitForFunction(() => /1 y 200/.test(document.querySelector("#ai-msg").textContent));
  check(fake.settings.data_level === "schema", "max_rows fuera de 1..200 no se envía");
  await page.locator("#ai-maxrows").fill("7");
  await page.locator("#ai-save").click();
  await page.waitForFunction(() => /guardados/.test(document.querySelector("#ai-msg").textContent));
  const put = fake.puts.at(-1);
  check(put.data_level === "aggregates" && put.max_rows === 7 && put.confirm_data_level === true && fake.settings.data_level === "aggregates", "guardar Agregados envía data_level, max_rows y confirm_data_level:true");
  await page.locator("#ai-ctx-btn").click();
  await page.locator("#ai-ctx-text").waitFor({ state: "visible" });
  check(fake.ctxUrls.length === 1 && /include_schema=true/.test(fake.ctxUrls[0]), "el panel llama a GET /api/ai/context?include_schema=true");
  check(/2 tablas.*4321 bytes.*agregados.*7/.test(await page.locator("#ai-ctx-info").innerText()) && /run_dax/.test(await page.locator("#ai-ctx-tools").innerText()), "el panel muestra tablas, bytes, nivel, max_rows y herramientas");
  check((await page.locator("#ai-ctx-text").innerText()).includes('<img src=x onerror="window.__xss=2">') && await page.locator("#ai-ctx img").count() === 0 && await page.evaluate(() => window.__xss === undefined), "el texto del contexto se muestra como texto (sin HTML)");
  await page.locator("#ai-level").selectOption("schema");
  check(await page.locator("#ai-confirm").count() === 0, "volver a Solo esquema no pide confirmación");
  await page.locator("#ai-level").selectOption("aggregates");
  check(await page.locator("#ai-confirm").count() === 0, "con Agregados ya guardado no se vuelve a pedir confirmación");
  await page.locator("#op-ok").click();

  // Eventos de herramientas en el chat.
  if (await page.locator("#ai-panel").isHidden()) await page.locator("#ai-open").click();
  await page.locator("#ai-panel").waitFor({ state: "visible" });
  await page.evaluate(() => { window.__chatMode = "stream"; window.__push = null; });
  await page.locator("#ai-clear").click();
  await page.locator("#ai-input").fill("ventas por categoría");
  await page.locator("#ai-send").click();
  await page.waitForFunction(() => window.__push);
  const ev = (o) => page.evaluate((t) => window.__push("data: " + t + "\n\n"), JSON.stringify(o));
  await ev({ delta: "Consulto." });
  await ev({ tool_call: { id: "t1", name: "run_dax", args: { query: "EVALUATE VALUES(Cat[Cat])" } } });
  await page.locator("#ai-log details.ai-t").waitFor();
  check(/Ejecutando run_dax/.test(await page.locator("#ai-log details.ai-t summary").first().innerText()), "tool_call muestra una línea plegable «Ejecutando run_dax»");
  await ev({ tool_result: { id: "t1", ok: true, rows: 12, columns: ["Cat", "Total"], truncated: false, error: null } });
  await page.waitForFunction(() => /Ejecutó run_dax: 12 filas, truncado: no/.test(document.querySelector("#ai-log details.ai-t summary").textContent));
  check(await page.locator("#ai-log details.ai-t").first().evaluate((d) => !d.open), "la línea de herramienta está plegada");
  await page.locator("#ai-log details.ai-t summary").first().click();
  const tdet = await page.locator("#ai-log details.ai-t").first().innerText();
  check(/EVALUATE VALUES/.test(tdet) && /Cat, Total/.test(tdet), "al desplegar se ven los argumentos y las columnas (solo metadatos)");
  await ev({ tool_call: { id: "t2", name: "run_dax", args: { query: "DEFINE ..." } } });
  await ev({ tool_result: { id: "t2", ok: false, rows: 0, columns: [], truncated: false, error: "solo se permite EVALUATE" } });
  await page.waitForFunction(() => /Error en run_dax: solo se permite EVALUATE/.test(document.querySelectorAll("#ai-log details.ai-t")[1]?.textContent || ""));
  check(await page.locator("#ai-log details.ai-t.ai-tbad").count() === 1, "un tool_result con error se muestra como error en su línea");
  await ev({ tool_call: { id: "t3", name: '<img src=x onerror="window.__xss=3">', args: {} } });
  await ev({ tool_result: { id: "t3", ok: false, rows: 0, columns: [], truncated: true, error: '<img src=x onerror="window.__xss=4">' } });
  await page.waitForFunction(() => /Error en/.test(document.querySelectorAll("#ai-log details.ai-t")[2]?.textContent || ""));
  await ev({ delta: " Listo." });
  await ev({ done: true, sent: { schema_tables: 2, bytes: 900, tool_calls: 3, rows_sent: 12 } });
  await page.evaluate(() => window.__end());
  await page.waitForFunction(() => /Enviado/.test(document.querySelector("#ai-sent").textContent));
  await page.waitForTimeout(300);
  const t3 = await page.locator("#ai-log details.ai-t").nth(2).innerText();
  check(t3.includes("<img") && await page.locator("#ai-log img").count() === 0 && await page.evaluate(() => window.__xss === undefined), "nombre de herramienta y error con <img onerror> se ven como texto");
  const sentTxt = await page.locator("#ai-sent").innerText();
  check(/3 llamadas a herramientas/.test(sentTxt) && /12 filas/.test(sentTxt), "el indicador de lo enviado incluye tool_calls y rows_sent");
  const order = await page.locator("#ai-log > *").evaluateAll((els) => els.map((e) => e.tagName + ":" + e.className.split(" ")[0]));
  check(order.join(",") === "DIV:ai-u,DIV:ai-a,DETAILS:ai-t,DETAILS:ai-t,DETAILS:ai-t,DIV:ai-a", "el texto y las líneas de herramienta conservan el orden: " + order.join(","));
  check((await page.locator("#ai-log .ai-a").last().innerText()).trim() === "Listo.", "el texto posterior a la herramienta va en un mensaje nuevo");
  await page.locator("#ai-ctx2-btn").click();
  await page.locator("#ai-ctx2-text").waitFor({ state: "visible" });
  check(/Tabla Ventas/.test(await page.locator("#ai-ctx2-text").innerText()), "el chat también ofrece ver el contexto enviado");

  // --- Fase C: tarjetas de propuesta con vista previa, aplicar, descartar y deshacer ---
  await page.evaluate(() => { GDX.dirty.on = PQ.dirty = false; return ACT.sample(); }); // descarta lo anterior sin diálogo
  await page.waitForFunction(() => S.model && S.model.tables.length >= 4);
  await page.evaluate(() => window.M5 && M5.reset()); // ACT.sample no recarga el historial de deshacer
  await page.waitForTimeout(400);
  if (await page.locator("#ai-panel").isHidden()) await page.locator("#ai-open").click();
  await page.locator("#ai-panel").waitFor({ state: "visible" });
  await page.evaluate(() => { window.__chatMode = "stream"; window.__push = null; });
  const sendMsg = async (t) => {
    await page.locator("#ai-input").fill(t);
    await page.locator("#ai-send").click();
    await page.waitForFunction(() => window.__push);
  };
  const streamProposal = async (text, prop) => {
    await sendMsg(text);
    await ev({ proposal: prop });
    await page.evaluate(() => { window.__push('data: {"done":true,"sent":{"schema_tables":1,"bytes":10,"tool_calls":0,"rows_sent":0}}\n\n'); window.__end(); });
    await page.waitForFunction(() => !document.querySelector("#ai-send").disabled);
    await page.locator("#ai-log .ai-prop").last().waitFor();
  };
  const lastCard = () => page.locator("#ai-log .ai-prop").last();
  const undoKey = async () => { await page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur()); await page.keyboard.press("Control+z"); };
  // Ctrl+Z puede llegar mientras M5 aún tiene un travel/SUT en curso (push de snapshot pendiente o busy): se reintenta hasta que el estado llegue.
  const undoUntil = async (fn) => {
    for (let i = 0; i < 30; i++) {
      await undoKey();
      try { await page.waitForFunction(fn, null, { timeout: 700 }); return; } catch { /* sigue probando */ }
    }
    await page.waitForFunction(fn, null, { timeout: 5000 });
  };
  const waitUndoReady = () => page.waitForFunction(() => !document.querySelector("#btn-undo")?.classList.contains("dis"), null, { timeout: 10000 });
  const visCount = () => page.evaluate(() => S.report.pages.flatMap((p) => p.visuals).length);

  // Propuesta de visual: tarjeta con resumen y vista previa; nada se aplica sin pulsar el botón.
  const vc0 = await visCount();
  await streamProposal("prop visual", { id: "pv1", kind: "visual", summary: "Columnas de ventas por categoría", payload: { type: "column", title: "Ventas por categoría IA", fields: { category: "Productos[Categoria]", values: ["Ventas"] }, position: { x: 1, y: 18, w: 9, h: 6 } } });
  const pvCard = await lastCard().innerText();
  check(/Columnas de ventas por categoría/.test(pvCard) && /Gráfico de columnas/.test(pvCard) && /Ventas por categoría IA/.test(pvCard), "la tarjeta de visual muestra resumen y vista previa (tipo, página y campos)");
  check(await visCount() === vc0, "la propuesta no aplica nada antes de pulsar Aplicar");
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Aplicado/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await page.evaluate(() => { const v = S.report.pages.flatMap((p) => p.visuals).find((x) => x.format?.title?.text === "Ventas por categoría IA"); return !!v && v.type === "column" && v.x === 1 && v.y === 18 && v.fields.groups[0].column === "Categoria" && v.fields.values[0].name === "Ventas"; }), "Aplicar crea el visual con tipo, título, posición y campos");
  check(fake.propCalls.some((c) => c.id === "pv1" && c.path === "applied" && c.body && c.body.ok === true), "se confirma con POST /api/ai/proposals/pv1/applied {ok:true}");
  await waitUndoReady();
  await undoUntil(() => !S.report.pages.flatMap((p) => p.visuals).some((x) => x.format?.title?.text === "Ventas por categoría IA"));
  check(true, "Ctrl+Z revierte el visual aplicado");

  // Propuesta de página con dos visuales: una sola entrada de deshacer.
  const pg0 = await page.evaluate(() => S.report.pages.length);
  await streamProposal("prop página", { id: "pp1", kind: "page", summary: "Página de ventas", payload: { name: "Página IA", visuals: [{ type: "card", title: "Unidades IA", fields: { values: ["Unidades"] } }, { type: "table", fields: { category: "Clientes[Pais]", values: ["Ventas"] } }] } });
  check(/Página IA/.test(await lastCard().innerText()), "la tarjeta de página muestra nombre y visuales");
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Aplicado/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await page.evaluate(() => { const pg = S.report.pages.find((p) => p.name === "Página IA"); return !!pg && pg.visuals.length === 2 && pg.visuals[0].type === "card" && pg.visuals[1].type === "table"; }), "Aplicar crea la página con sus visuales");
  check(await page.evaluate(() => S.page === S.report.pages.findIndex((p) => p.name === "Página IA")), "la página nueva queda activa");
  await waitUndoReady();
  await undoUntil(() => !S.report.pages.some((p) => p.name === "Página IA"));
  check(await page.evaluate(() => S.report.pages.length) === pg0, "Ctrl+Z revierte la página entera con sus visuales");

  // Propuesta de medida: DAX, formato y valor de ejemplo en la vista previa.
  await streamProposal("prop medida", { id: "pm1", kind: "measure", summary: "Nueva medida de prueba", payload: { table: "Ventas", name: "Margen IA", dax: "SUM(Ventas[Cantidad]) * 0.1", format_string: "0.00", description: "Medida propuesta por IA", value: 1234.5 } });
  const mTxt = await lastCard().innerText();
  check(/Medida «Margen IA»/.test(mTxt) && /SUM\(Ventas\[Cantidad\]\)/.test(mTxt) && /Valor de ejemplo/.test(mTxt), "la tarjeta de medida muestra tabla, DAX y valor de ejemplo");
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Aplicado/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await page.evaluate(() => S.model.measures.some((m) => m.name === "Margen IA" && m.home === "Ventas" && m.expression === "SUM(Ventas[Cantidad]) * 0.1")), "Aplicar crea la medida en el modelo");
  check(await page.evaluate(() => S.model.meta?.measures?.["Margen IA"]?.fmt?.s === "0.00" && S.model.meta?.measures?.["Margen IA"]?.desc === "Medida propuesta por IA"), "formato y descripción de la medida quedan en meta");
  await undoKey();
  await page.waitForFunction(() => !S.model.measures.some((m) => m.name === "Margen IA"), null, { timeout: 10000 });
  check(await page.evaluate(() => S.model.meta?.measures?.["Margen IA"] == null), "Ctrl+Z elimina la medida y su meta");
  await page.keyboard.press("Control+y");
  await page.waitForFunction(() => S.model.measures.some((m) => m.name === "Margen IA"), null, { timeout: 10000 });
  check(true, "Ctrl+Y rehace la medida propuesta");
  await undoKey();
  await page.waitForFunction(() => !S.model.measures.some((m) => m.name === "Margen IA"), null, { timeout: 10000 });

  // Descartar no cambia nada y avisa al servidor.
  const vc1 = await visCount();
  await streamProposal("prop descartar", { id: "pd1", kind: "visual", summary: "Visual a descartar", payload: { type: "card", fields: { values: ["Pedidos"] } } });
  await lastCard().getByRole("button", { name: "Descartar" }).click();
  await page.waitForFunction(() => /Descartada/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await visCount() === vc1, "Descartar no cambia el informe");
  check(fake.propCalls.some((c) => c.id === "pd1" && c.path === "discarded"), "Descartar llama a /api/ai/proposals/pd1/discarded");

  // Payload inválido o campos inexistentes: error visible, nada se aplica, se reporta ok:false.
  const vc2 = await visCount();
  await streamProposal("prop inválida", { id: "px1", kind: "visual", summary: "Visual con campo inexistente", payload: { type: "column", fields: { category: "NoExiste[Nada]", values: ["Ventas"] } } });
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Error:/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await visCount() === vc2 && fake.propCalls.some((c) => c.id === "px1" && c.path === "applied" && c.body && c.body.ok === false), "un campo inexistente muestra error, no aplica y reporta ok:false");
  await streamProposal("prop tipo malo", { id: "px2", kind: "visual", summary: "Tipo inexistente", payload: { type: "noexiste", fields: {} } });
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Error:/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await visCount() === vc2, "un tipo de visual desconocido no aplica nada");
  await streamProposal("prop medida duplicada", { id: "px3", kind: "measure", summary: "Medida duplicada", payload: { table: "Ventas", name: "Ventas", dax: "1" } });
  await lastCard().getByRole("button", { name: "Aplicar" }).click();
  await page.waitForFunction(() => /Error:/.test(document.querySelector("#ai-log .ai-prop:last-child .ai-prop-t")?.textContent || ""));
  check(await page.evaluate(() => S.model.measures.filter((m) => m.name === "Ventas").length) === 1, "una medida duplicada muestra error y no se crea");

  // XSS: el resumen de la propuesta siempre como texto.
  await streamProposal("prop xss", { id: "px4", kind: "visual", summary: '<img src=x onerror="window.__xss=9"><b>negrita</b>', payload: { type: "card", fields: { values: ["Pedidos"] } } });
  await page.waitForTimeout(300);
  check(await page.locator("#ai-log .ai-prop img, #ai-log .ai-prop b").count() === 0 && await page.evaluate(() => window.__xss === undefined), "un resumen con <img onerror> se muestra como texto");
  await lastCard().getByRole("button", { name: "Descartar" }).click();
}
try {
  await exercise();
} finally {
  console.log(`${passed} passed, ${failed} failed`);
  await browser.close();
}
