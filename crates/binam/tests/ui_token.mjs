// La ventana de escritorio autoriza por cabecera, sin cookie (nota 73, hallazgo 6). Uso: node ui_token.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
const token = process.env.BINAM_SESSION_TOKEN;
const bridge = fs.readFileSync(new URL("../../binam-desktop/src/token.js", import.meta.url), "utf8");
let passed = 0, failed = 0;
const check = (ok, d) => { console.log((ok ? "PASS " : "FAIL ") + d); if (ok) passed++; else { failed++; process.exitCode = 1; } };
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const origin = new URL(url).origin;
  const context = await browser.newContext();
  await context.addInitScript(`${bridge.trim().replace(/;$/, "")}(${JSON.stringify(origin)}, ${JSON.stringify(token)});`);
  const page = await context.newPage();
  const seen = [];
  page.on("request", (r) => { if (r.url().includes("/api/")) seen.push(r.headers()); });
  await page.goto(url);
  await context.clearCookies();
  await page.reload();
  await page.waitForFunction(() => typeof api === "function" && typeof S !== "undefined" && S.model);
  check((await page.evaluate(() => fetch("/api/odbc/sources").then((r) => r.status))) === 200, "la API responde con la cabecera y sin cookie");
  check((await context.cookies()).length === 0, "no queda ninguna cookie de sesión");
  check(seen.length > 0 && seen.every((h) => !h.cookie), "ninguna petición lleva cookie");
  const other = [];
  await page.route("http://127.0.0.1:9/**", (r) => { other.push(r.request().headers()); r.fulfill({ body: "", headers: { "access-control-allow-origin": "*" } }); });
  await page.evaluate(() => fetch("http://127.0.0.1:9/api/x").catch(() => {}));
  check(other.every((h) => !h["x-binam-token"]), "el token no sale a otro puerto");
} finally {
  await browser.close();
}
console.log(`${passed} passed, ${failed} failed`);
