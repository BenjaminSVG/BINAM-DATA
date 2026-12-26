// Credenciales de SQL Server (F6e). Proveedor falso con page.route: no toca el almacén de Windows ni la red.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
const SECRET = "Pw-ui-cred-" + Date.now();
async function exercise() {
  const page = await browser.newPage();
  let stored = [{ origin: "tds://sql.ejemplo.invalid:1433", user: "lector" }];
  const puts = [], dels = [];
  const json = (route, status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
  await page.route("**/api/settings/network", (r) => r.request().method() === "GET"
    ? json(r, 200, { allow_network: true, forced_off: false, blocked_attempts: 0, pending_origins: [] }) : r.continue());
  await page.route("**/api/network/credentials", async (r) => {
    const m = r.request().method();
    if (m === "GET") return json(r, 200, { credentials: stored, approved: ["tds://sql.ejemplo.invalid:1433"] });
    const body = JSON.parse(r.request().postData() || "{}");
    if (m === "PUT") { puts.push(body); stored = [{ origin: "tds://" + body.server.replace(",", ":"), user: body.user }]; return json(r, 200, { saved: true }); }
    dels.push(body); stored = []; return json(r, 200, { removed: true });
  });
  // El motor devuelve el error de credenciales de Sql.Database
  await page.route("**/api/m/run", (r) => json(r, 422, { error: "SQL Server credentials are required from the host credential store." }));
  await page.goto(url);
  await page.waitForFunction(() => typeof api === "function");
  const failure = await page.evaluate(async () => { try { await api("POST", "/api/m/run", { m: "1" }); return "sin error"; } catch (e) { return e.message; } });
  check(/SQL Server credentials are required/.test(failure), "el error original se sigue propagando");
  const dialog = page.locator("#cred-dialog");
  await dialog.waitFor();
  check(await dialog.locator("#cred-pass").getAttribute("type") === "password", "la contraseña es type=password");
  check(await dialog.locator("#cred-server").inputValue() === "sql.ejemplo.invalid:1433", "el servidor aprobado se propone");
  await dialog.getByRole("heading", { name: "Credenciales de SQL Server" }).waitFor();
  await dialog.locator("#cred-user").fill("sa_ui");
  await dialog.locator("#cred-pass").fill(SECRET);
  await dialog.locator("#cred-save").click();
  await dialog.waitFor({ state: "detached" });
  check(puts.length === 1 && puts[0].password === SECRET && puts[0].user === "sa_ui", "se envía por PUT servidor, usuario y contraseña");
  const leaks = await page.evaluate((secret) => ({
    dom: document.documentElement.outerHTML.includes(secret),
    inputs: [...document.querySelectorAll("input")].some((i) => i.value.includes(secret)),
    local: JSON.stringify({ ...localStorage }).includes(secret),
    session: JSON.stringify({ ...sessionStorage }).includes(secret),
  }), SECRET);
  check(!leaks.dom && !leaks.inputs, "la contraseña no queda en el DOM tras enviarla");
  check(!leaks.local && !leaks.session, "la contraseña no se guarda en localStorage ni sessionStorage");
  // gestión en Opciones
  await page.getByRole("button", { name: "Configuración", exact: true }).click();
  await page.locator(".opbox [data-c='Seguridad']").click();
  const item = page.locator("#cred-list li");
  await item.waitFor();
  const text = await item.innerText();
  check(text.includes("sa_ui") && !text.includes(SECRET), "Opciones lista origen y usuario, sin contraseña");
  await item.getByRole("button", { name: "Quitar" }).click();
  await page.locator("#cred-empty").waitFor();
  check(dels.length === 1 && dels[0].server === "tds://sql.ejemplo.invalid:1433", "Quitar envía DELETE del origen");
  check(!(await page.evaluate((s) => document.documentElement.outerHTML.includes(s), SECRET)), "la contraseña tampoco aparece tras gestionar");
}
try {
  await exercise();
} finally {
  console.log(`${passed} passed, ${failed} failed`);
  await browser.close();
}
