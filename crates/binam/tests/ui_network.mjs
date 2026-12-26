// Run via verify_native.ps1, which assigns a disposable APPDATA to the server.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const route = url + "/api/settings/network";
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
async function exercise() {
  const page = await browser.newPage();
  const anon = await browser.newContext();
  check((await anon.request.get(route)).status() === 401, "el ajuste requiere token de sesión");
  check((await anon.request.post(route + "/origin", { data: { confirmed: true } })).status() === 401,
    "la aprobación requiere token de sesión");
  await anon.close();
  await page.goto(url);
  const request = page.context().request;
  const state = async () => (await request.get(route)).json();
  check((await state()).allow_network === false, "la red empieza apagada");
  check((await request.post(route, { data: { allow_network: true } })).status() === 403,
    "el servidor exige confirmación al encender");

  await page.getByRole("button", { name: "Configuración", exact: true }).click();
  await page.locator(".opbox [data-c='Seguridad']").click();
  // Sigue siendo un input nativo, pero su rol accesible es interruptor.
  const toggle = page.getByRole("switch", { name: "Permitir conexiones de red" });
  await toggle.waitFor();
  if (process.env.BINAM_NO_NETWORK === "1") {
    check((await state()).forced_off && await toggle.isDisabled(), "BINAM_NO_NETWORK deshabilita el interruptor");
    check((await request.post(route, { data: { allow_network: true, confirmed: true } })).status() === 403,
      "ni siquiera una confirmación habilita la red bajo BINAM_NO_NETWORK");
    return;
  }
  const dialog = page.locator("#network-confirm");
  await toggle.click();
  await dialog.getByRole("button", { name: "Cancelar" }).click();
  check(!(await toggle.isChecked()) && (await state()).allow_network === false, "cancelar conserva la red apagada");
  await toggle.click();
  await dialog.getByRole("button", { name: "Confirmar" }).click();
  await page.waitForSelector("#allow-network:checked");
  check((await state()).allow_network === true, "confirmar enciende y guarda el ajuste");

  // Permiso para que el conector MCP guarde datos sensibles: apagado, con confirmación y persistente.
  const mcp = url + "/api/settings/mcp";
  const saves = async () => (await (await request.get(mcp)).json()).save_sensitive;
  check((await saves()) === false, "guardar datos sensibles por MCP empieza apagado");
  check((await request.post(mcp, { data: { save_sensitive: true } })).status() === 403,
    "el servidor exige confirmación para el permiso MCP");
  const sensitive = page.getByRole("switch", { name: "Permitir que el conector MCP guarde datos sensibles" });
  await sensitive.click();
  await dialog.getByRole("button", { name: "Cancelar" }).click();
  check(!(await sensitive.isChecked()) && (await saves()) === false, "cancelar conserva el permiso MCP apagado");
  await sensitive.click();
  await dialog.getByRole("button", { name: "Confirmar" }).click();
  await page.waitForSelector("#mcp-save-sensitive:checked");
  check((await saves()) === true, "confirmar permite guardar datos sensibles por MCP");
  await sensitive.click();
  await page.waitForSelector("#mcp-save-sensitive:not(:checked)");
  check((await saves()) === false, "se puede retirar el permiso MCP");

  // This reserved name is rejected before DNS. Do not retry M after approval.
  const origin = "https://f6-test.invalid";
  const before = (await state()).blocked_attempts;
  const run = await request.post(url + "/api/m/run", {
    data: { m: `Web.Contents("${origin}/fixture?test=redacted")` },
  });
  check(!run.ok() && (await run.text()).includes("Permission.Required"), "M bloquea el origen pendiente");
  await page.locator("#network-shortcut").waitFor();
  await page.getByRole("button", { name: origin, exact: true }).waitFor();
  check((await state()).blocked_attempts === before + 1, "se cuenta el bloqueo de M");
  check((await state()).pending_origins.join() === origin, "la lista omite la ruta y la consulta");
  check((await request.post(route + "/origin", { data: { origin } })).status() === 403,
    "el servidor exige confirmación del origen");
  await page.getByRole("button", { name: origin, exact: true }).click();
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  check((await state()).pending_origins.includes(origin), "Escape cancela la aprobación");
  await page.getByRole("button", { name: origin, exact: true }).click();
  await dialog.getByRole("button", { name: "Confirmar" }).click();
  await page.getByRole("button", { name: origin, exact: true }).waitFor({ state: "hidden" });
  check((await state()).pending_origins.length === 0, "aprobar quita el origen de la lista pendiente");
  await toggle.click();
  await page.waitForSelector("#allow-network:not(:checked)");
  check((await state()).allow_network === false, "el interruptor permite volver a apagar la red");
  // notes/68 R167: desde el formulario de SQL Server se permite la red y se aprueba el origen sin volver a escribirlo
  await page.goto(url);
  await page.waitForSelector("#menutabs .mt");
  await page.click('.rbtn[data-act="getdata"]');
  await page.locator(".mdl-menu button", { hasText: /^SQL Server$/ }).click();
  await page.fill("#gdf-srv", "127.0.0.1,1");
  await page.fill("#gdf-db", "Prueba");
  await page.click("#gdf-next");
  const error = page.locator("#gdf-err");
  const allow = error.getByRole("button", { name: "Permitir y conectar…", exact: true });
  await allow.waitFor({ state: "visible" });
  check((await error.innerText()).includes("El acceso de red a SQL Server está desactivado. Puedes permitirlo aquí o en Opciones > Seguridad."),
    "SQL Server muestra la explicación en español junto al botón de permiso");
  await allow.click();
  await page.click("#gdf-allow-no");
  check((await state()).allow_network === false, "cancelar no permite la red");
  await page.click("#gdf-allow");
  await page.click("#gdf-allow-yes");
  await page.waitForFunction(() => { const t = document.querySelector("#gdf-err")?.textContent || ""; return t && !/permiso|desactivado/.test(t) && !document.querySelector("#gdf-next").disabled; }, null, { timeout: 30000 });
  check((await state()).allow_network === true && (await page.inputValue("#gdf-srv")) === "127.0.0.1,1", "permitir y conectar reintenta con lo ya escrito");
}
try {
  await exercise();
} finally {
  console.log(`${passed} passed, ${failed} failed`);
  await browser.close();
}
