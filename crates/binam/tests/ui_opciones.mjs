// Opciones, lote 1 (docs/PLAN-OPCIONES.md): borrador hasta Aceptar, error de guardado sin anuncio de éxito
// y sin interruptores sin efecto.
//     node ui_opciones.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
const errors = [];
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
p.on("pageerror", (e) => errors.push(String(e)));
const puts = [];
let ttl = 0, ttlFails = false;
await p.route("**/api/dq/settings", (r) => {
  if (r.request().method() === "PUT") {
    if (ttlFails) return r.fulfill({ status: 500, json: { error: "fallo de prueba" } });
    const body = JSON.parse(r.request().postData()); puts.push(body); ttl = body.dq_cache_ttl_secs;
  }
  return r.fulfill({ json: { ok: true, dq_cache_ttl_secs: ttl, limits: { rows: 1, cells: 1, bytes: 1048576, columns: 1, timeout_secs: 1 } } });
});
await p.goto(url); await p.waitForSelector("#menutabs .mt");
const settle = (ms = 300) => p.waitForTimeout(ms);
const box = p.locator(".mdl-modal");
const cat = async (c) => { await p.locator(`.opbox .op-c[data-c="${c}"]`).click(); await settle(200); };
const open = async (c = "General") => { await p.evaluate((x) => ACT.options(x), c); await p.locator(".opbox").waitFor(); await settle(200); };
const stored = () => p.evaluate(() => JSON.parse(localStorage.getItem("binam.options") || "{}"));
const bar = p.locator(".statusbar");
const sw = p.locator('input[data-k="statusbar"]');

for (const [name, close] of [
  ["Cancelar", () => p.locator(".md-f button", { hasText: "Cancelar" }).click()],
  ["Escape", () => p.keyboard.press("Escape")],
  ["cerrar (×)", () => p.locator(".mdl-modal .md-x").click()],
]) {
  await open();
  await sw.uncheck(); await p.locator('input[data-k="grid"]').check();
  await cat("Carga de datos"); await cat("General");
  check(!(await sw.isChecked()), name + ": el borrador se conserva al cambiar de categoría");
  await close(); await settle();
  check(await box.count() === 0 && await bar.isVisible() && await p.evaluate(() => OPT.statusbar === true && OPT.grid === false && !S.grid), name + ": no aplica los cambios");
  check((await stored()).statusbar !== false, name + ": no persiste los cambios");
}
// otro guardado de OPT no arrastra un cambio cancelado
await p.evaluate(() => saveOpt());
check((await stored()).statusbar === true, "un guardado posterior no incluye lo cancelado");

// error al guardar: no anuncia éxito y la ventana sigue abierta
await open();
await sw.uncheck();
await p.evaluate(() => { window.__setItem = Storage.prototype.setItem; Storage.prototype.setItem = function () { throw new Error("cuota de prueba"); }; });
await p.locator("#op-ok").click(); await settle();
const text = await p.locator("body").innerText();
check(text.includes("No se pudieron guardar las opciones") && !text.includes("Opciones guardadas"), "error de guardado: muestra el error y no anuncia éxito");
check(await box.count() === 1 && await bar.isVisible() && await p.evaluate(() => OPT.statusbar === true), "error de guardado: ventana abierta y nada aplicado");
await p.evaluate(() => { Storage.prototype.setItem = window.__setItem; });
await p.locator("#op-ok").click(); await settle();
check(await box.count() === 0 && await bar.isHidden() && (await stored()).statusbar === false, "Aceptar aplica y persiste");
await p.reload(); await p.waitForSelector("#menutabs .mt"); await settle(600);
await open();
check(await bar.isHidden() && !(await sw.isChecked()), "lo aceptado sigue al reabrir tras recargar");

// sin interruptores sin efecto; la cuadrícula está junto a las preferencias de vista
check(await p.locator('input[data-k="grid"]').count() === 1 && await p.locator('input[data-k="autosave"]').count() === 0, "General: cuadrícula presente y sin «guardar al editar»");
await cat("Configuración de página");
check(await p.locator('input[data-k="grid"]').count() === 0, "la cuadrícula ya no está en Archivo actual");
await cat("Editor de Binam Queries");
check(await p.locator('input[data-k="pqAllowParam"]').count() === 0, "sin casilla de parametrización");
await cat("DirectQuery");
check(await p.locator('input[data-k="dqSapHana"]').count() === 0, "sin casilla de SAP HANA");

// TTL de DirectQuery: borrador como el resto
await p.locator("#dq-ttl").fill("60"); await settle();
await p.locator(".md-f button", { hasText: "Cancelar" }).click(); await settle();
check(puts.length === 0, "TTL: Cancelar no envía PUT");
await open("DirectQuery"); await cat("DirectQuery");
await p.waitForSelector("#dq-limits li");
await p.locator("#dq-ttl").fill("60");
ttlFails = true;
await p.locator("#op-ok").click(); await settle();
check(await box.count() === 1 && !(await p.locator("body").innerText()).includes("Opciones guardadas"), "TTL: si el servidor falla no se anuncia éxito");
ttlFails = false;
await cat("General"); await cat("DirectQuery"); await p.waitForSelector("#dq-limits li");
check(await p.locator("#dq-ttl").inputValue() === "60", "TTL: el borrador se conserva al cambiar de categoría");
await p.locator("#op-ok").click(); await settle();
check(await box.count() === 0 && puts.length === 1 && puts[0].dq_cache_ttl_secs === 60, "TTL: Aceptar envía PUT");

await p.evaluate(() => localStorage.removeItem("binam.options"));
const realErr = errors.filter((e) => !/Failed to load resource|ERR_/.test(e));
check(realErr.length === 0, "sin errores de consola (" + realErr.slice(0, 2).join(" | ").slice(0, 160) + ")");
console.log(`${passed} passed, ${failed} failed`);
await browser.close();
