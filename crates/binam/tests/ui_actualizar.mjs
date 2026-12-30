// Programar actualización. Necesita un `binam` local arrancado con BINAM_DATA_DIR (carpeta temporal) y
// BINAM_TAREAS_CARPETA=\Binam Data\pruebas\ ; la tarea creada se quita al terminar. Uso: node ui_actualizar.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
let passed = 0, failed = 0;
function check(ok, description) {
  console.log((ok ? "PASS " : "FAIL ") + description);
  if (ok) passed++;
  else { failed++; process.exitCode = 1; }
}
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam ui año & "));
const file = path.join(dir, "Informe.binam");
const write = (m) => fs.writeFileSync(file, JSON.stringify({ openbi: 1, tables: { V: { columns: [{ name: "a", values: [1] }] } }, relationships: [], measures: {}, queries: [{ name: "V", m }] }));
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const race = await browser.newPage();
  await race.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  let responder;
  let empezada;
  const probando = new Promise((resolve) => { empezada = resolve; });
  await race.route("**/api/actualizar", async (route) => {
    const { accion } = route.request().postDataJSON();
    if (accion === "probar") {
      if (!responder) await new Promise((resolve) => { responder = resolve; empezada(); });
      await route.fulfill({ json: { codigo: 0, mensaje: "Correcto" } });
    } else {
      await route.fulfill({ json: { fuentes: [], tablas: [] } });
    }
  });
  await race.goto(url);
  await race.evaluate(() => programarActualizacion());
  await race.locator("#act-ruta").fill(file);
  await race.locator("#act-ruta").blur();
  await race.locator("#act-probar").click();
  await probando;
  await race.locator("#act-hora").fill("11:30");
  responder();
  await race.waitForFunction(() => !document.querySelector("#act-msg").textContent.includes("Probando"));
  check(await race.locator("#act-guardar").isDisabled(), "una prueba en curso no valida cambios posteriores");
  await race.locator("#act-probar").click();
  await race.waitForFunction(() => !document.querySelector("#act-guardar").disabled);
  await race.locator("#act-ruta").fill(path.join(dir, "otro informe.binam"));
  check(await race.locator("#act-guardar").isDisabled(), "editar la ruta invalida la prueba sin salir del campo");
  await race.close();

  const page = await browser.newPage();
  await page.goto(url);
  await page.waitForFunction(() => typeof programarActualizacion === "function");
  write('error "rota"');
  await page.evaluate(() => programarActualizacion());
  const d = page.locator("#act-dialog"), msg = page.locator("#act-msg");
  await page.fill("#act-ruta", file);
  await page.locator("#act-ruta").dispatchEvent("change");
  await d.getByText("Sin orígenes externos.").waitFor();
  check(await page.locator("#act-guardar").isDisabled(), "Guardar empieza desactivado");
  await page.click("#act-probar");
  await page.waitForFunction(() => /No se guardó nada/.test(document.querySelector("#act-msg").textContent));
  check(await page.locator("#act-guardar").isDisabled(), "una prueba fallida no deja guardar");
  write('#table({"a"}, {{1}, {2}})');
  const before = fs.readFileSync(file, "utf8");
  await page.click("#act-probar");
  await page.waitForFunction(() => /Correcto/.test(document.querySelector("#act-msg").textContent));
  check(fs.readFileSync(file, "utf8") === before, "probar no escribe el archivo");
  await page.click("#act-guardar");
  await page.waitForFunction(() => /programada/.test(document.querySelector("#act-msg").textContent), null, { timeout: 30000 });
  check((await page.locator("#act-pausar").isVisible()) && (await page.locator("#act-quitar").isVisible()), "crear muestra Pausar y Quitar");
  await page.click("#act-ahora");
  await page.waitForFunction(() => /Correcto/.test(document.querySelector("#act-msg").textContent));
  check(fs.readFileSync(file, "utf8") !== before, "Actualizar ahora escribe los datos nuevos");
  await page.click("#act-pausar");
  await page.waitForFunction(() => /En pausa/.test(document.querySelector("#act-estado").textContent));
  check((await page.locator("#act-pausar").textContent()) === "Reanudar", "pausar");
  await page.click("#act-pausar");
  await page.waitForFunction(() => !/En pausa/.test(document.querySelector("#act-estado").textContent));
  await page.click("#act-ver");
  check(/Correcto/.test(await page.locator("#act-registro li").first().textContent()), "el registro muestra el resultado");
  write('error "rota"');
  await page.click("#act-cerrar");
  await page.evaluate((f) => franjaActualizacion(f), file);
  check(await page.locator("#act-franja").count() === 0, "sin fallos no hay franja");
  await page.evaluate(() => programarActualizacion());
  await page.fill("#act-ruta", file);
  await page.locator("#act-ruta").dispatchEvent("change");
  await page.locator("#act-ahora").click();
  await page.waitForFunction(() => /Cambiaron las consultas/.test(document.querySelector("#act-msg").textContent));
  await page.click("#act-cerrar");
  await page.evaluate((f) => franjaActualizacion(f), file);
  await page.locator("#act-franja").waitFor();
  check(/falló/.test(await page.locator("#act-franja").textContent()), "tras un fallo aparece la franja");
  await page.locator("#act-franja button").click();
  await page.locator("#act-ruta").fill(file);
  await page.locator("#act-ruta").dispatchEvent("change");
  await page.click("#act-quitar");
  await page.waitForFunction(() => /no está programado/.test(document.querySelector("#act-estado").textContent));
  check(await page.locator("#act-quitar").isHidden(), "quitar");
} finally {
  console.log(`${passed} passed, ${failed} failed`);
  await browser.close();
  fs.rmSync(dir, { recursive: true, force: true });
}
