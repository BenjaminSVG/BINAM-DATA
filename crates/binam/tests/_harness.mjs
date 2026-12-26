// Arnes de robustez para las suites de UI. El runner lo precarga con NODE_OPTIONS=--import (ver oracle/verify_native.ps1);
// las suites no lo importan. No toca ninguna comprobacion: solo tolera carga y cierra limpio.
//  - BINAM_TEST_SLOW (factor, por defecto 1): escala los timeouts por defecto de Playwright (acciones, esperas, goto) y los waitForTimeout fijos.
//  - lanzamiento del navegador: reintenta SOLO el arranque (el navegador aun no ha ejecutado ninguna comprobacion).
//  - browser.close / ctx.close idempotentes y tolerantes a TargetClosedError; los navegadores que queden abiertos se cierran al terminar o al morir por una excepcion.
//  - un error de infraestructura (goto agotado, navegador cerrado, conexion rechazada, fallo al lanzar) imprime "INFRA: ..." y sale con codigo 3;
//    el runner lo distingue de un fallo de comprobacion ("FAIL ..."). Nada de esto reintenta ni enmascara una comprobacion.
import { createRequire } from "node:module";
const factor = Math.max(1, parseFloat(process.env.BINAM_TEST_SLOW || "1") || 1);
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const open = new Set();
const isClosed = (e) => /Target (page, context or browser has been )?closed|TargetClosedError|Browser has been closed|has been closed/i.test(String(e && (e.name + " " + e.message)));
const isInfra = (e) => {
  const s = String(e && (e.name + ": " + e.message));
  return isClosed(e) || /page\.goto: (Timeout|net::)/.test(s) || /net::ERR_(CONNECTION|EMPTY|TIMED|NAME)/.test(s) || /browserType\.launch/.test(s);
};
const tune = (c) => { c.setDefaultTimeout(30000 * factor); c.setDefaultNavigationTimeout(30000 * factor); };
// Token de sesion (F5): el servidor lo exige en /api/*. El runner lo fija en BINAM_SESSION_TOKEN (servidor y suites); aqui se entrega como lo hace la
// ventana real: cookie de sesion HttpOnly/SameSite=Strict del origen del servidor, puesta antes de cada goto a 127.0.0.1/localhost.
const sessionToken = process.env.BINAM_SESSION_TOKEN;
const wrapGoto = (p) => {
  if (!sessionToken) return;
  const g = p.goto.bind(p);
  p.goto = async (u, ...rest) => {
    try {
      const o = new URL(String(u));
      if (/^(127\.0\.0\.1|localhost)$/.test(o.hostname)) await p.context().addCookies([{ name: "binam_session_" + (o.port || "80"), value: sessionToken, url: o.origin, httpOnly: true, sameSite: "Strict" }]);
    } catch { /* URL no valida: goto informa */ }
    return g(u, ...rest);
  };
};
const wrapPage = (p) => {
  if (p.__oh) return p; p.__oh = true;
  wrapGoto(p);
  if (factor > 1) { const w = p.waitForTimeout.bind(p); p.waitForTimeout = (ms) => w(Math.round(ms * factor)); }
  return p;
};
const wrapCtx = (c) => {
  if (c.__oh) return c; c.__oh = true; tune(c);
  c.on("page", wrapPage);
  const np = c.newPage.bind(c); c.newPage = async (...a) => wrapPage(await np(...a));
  const cl = c.close.bind(c); c.close = async (...a) => { try { return await cl(...a); } catch (e) { if (!isClosed(e)) throw e; } };
  return c;
};
const orig = chromium.launch.bind(chromium);
chromium.launch = async (...a) => {
  let err;
  for (let i = 0; i < 3; i++) {
    try {
      const b = await orig(...a); open.add(b); b.on("disconnected", () => open.delete(b));
      // Decision 4 (CSP sin 'unsafe-eval'): las suites evaluan codigo propio con page.evaluate, asi que se salta la CSP del contexto de pruebas.
      const csp = (x) => [{ bypassCSP: !process.argv[1]?.endsWith("ui_customvisual.mjs"), ...(x[0] || {}) }, ...x.slice(1)];
      const nc = b.newContext.bind(b); b.newContext = async (...x) => wrapCtx(await nc(...csp(x)));
      const npg = b.newPage.bind(b); b.newPage = async (...x) => { const p = wrapPage(await npg(...csp(x))); wrapCtx(p.context()); return p; };
      const cl = b.close.bind(b); b.close = async (...x) => { open.delete(b); try { return await cl(...x); } catch (e) { if (!isClosed(e)) throw e; } };
      return b;
    } catch (e) { err = e; console.log("INFRA: lanzamiento del navegador fallido (intento " + (i + 1) + "/3): " + String(e.message).split("\n")[0]); await new Promise((r) => setTimeout(r, 1500 * (i + 1))); }
  }
  throw err;
};
const closeAll = async () => { for (const b of [...open]) { open.delete(b); try { await b.close(); } catch { /* ya cerrado */ } } };
process.on("beforeExit", () => { if (open.size) closeAll(); });
const die = async (e, label) => {
  const msg = String(e && e.stack || e).split("\n").slice(0, 4).join(" | ");
  if (isInfra(e)) { console.log("INFRA: " + label + ": " + msg); process.exitCode = 3; } else { console.log("FAIL " + label + ": " + msg); process.exitCode = process.exitCode || 1; }
  await closeAll(); process.exit(process.exitCode);
};
process.on("uncaughtException", (e) => die(e, "excepcion no controlada"));
// TargetClosedError aislado al cerrar (p. ej. tras waitForEvent) no es un fallo; el resto de rechazos si lo son (o infra).
process.on("unhandledRejection", (e) => { if (isClosed(e)) return; die(e, "rechazo no controlado"); });
