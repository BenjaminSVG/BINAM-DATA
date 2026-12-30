import assert from "node:assert/strict";
import fs from "node:fs";
import { createRequire } from "node:module";
const { chromium } = createRequire(process.env.PW_FROM || import.meta.url)("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
let pass = 0;
const check = (actual, expected, label) => {
  assert.deepEqual(actual, expected, label);
  console.log("PASS " + label);
  pass++;
};
try {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await context.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const p = await context.newPage(), errors = [];
  p.on("pageerror", (e) => errors.push(e.message));
  await p.goto(process.argv[2] || "http://localhost:8787");
  await p.click('#menutabs [data-tab="Archivo"]');
  await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val");
  await p.click('#menutabs [data-tab="Insertar"]');
  await p.click('#ribbon .rbtn[aria-label="Botones"]');
  // Desktop 2.160 has neither a Q&A nor a standalone styled button in this gallery.
  check(await p.locator(".btn-menu > button").evaluateAll((buttons) => buttons.map((button) => [button.dataset.btn, button.innerText])), [
    ["left", "Flecha izquierda"], ["right", "Flecha derecha"], ["reset", "Restablecer"], ["back", "Atrás"],
    ["info", "Información"], ["help", "Ayuda"], ["bookmark", "Marcador"], ["blank", "En blanco"],
    ["applyall", "Aplicar todas las segmentaciones"], ["clear", "Borrar todas las segmentaciones"], ["navigator", "Navegador"],
  ], "Galería en el orden medido de Desktop 2.160");
  await p.click('.btn-menu [data-btn="blank"]');
  const blankId = await p.evaluate(() => {
    S.vtab = "format"; S.fsub = "visual"; renderViz();
    return S.sel;
  });
  const type = p.locator("#act-type");
  check(await type.isDisabled(), true, "En blanco tiene Acción desactivada");
  await p.locator("#act-enabled").check();
  check(await type.inputValue(), "back", "Activar Acción en En blanco muestra Atrás");
  check(await type.locator("option").allTextContents(), [
    "Atrás", "Marcador", "Obtener detalles", "Navegación de páginas", "Preguntas y respuestas (retirada de febrero de 2027)",
    "URL web", "Aplicar todas las segmentaciones", "Borrar todas las segmentaciones", "Función de datos",
  ], "Los nueve tipos y su orden coinciden con Desktop");
  await type.selectOption("bookmark");
  check(await p.locator("#act-bookmark option:checked").textContent(), "Ninguno", "Marcador empieza en Ninguno");
  check(await p.locator("#act-bookmark").isEnabled(), true, "Marcador habilitado");
  check(await p.locator("#act-target").isDisabled(), true, "Destino deshabilitado para Marcador");
  check(await p.locator("#act-url").isDisabled(), true, "URL web deshabilitada para Marcador");
  check(await p.locator("#act-tooltip").isDisabled(), true, "Tooltip tiene un interruptor independiente");
  await p.locator("#act-tooltip-enabled").check();
  check(await p.locator("#act-tooltip").isEnabled(), true, "Interruptor de tooltip habilita su texto");
  await type.selectOption("datafunction");
  check(await p.locator("#r3fmt").getByText("Función de datos no disponible en Binam Data").count(), 1, "Función de datos informa la limitación");
  check(await p.locator(`.visual[data-id="${blankId}"] .btn-vb`).getAttribute("aria-disabled"), "true", "Función de datos no se ejecuta");
  await p.evaluate((id) => deleteVisual(id), blankId);
  await p.click('#ribbon .rbtn[aria-label="Botones"]');
  await p.click('.btn-menu [data-btn="back"]');
  const initialPage = await p.evaluate(() => page().id);
  const back = p.locator('.btn-vb[aria-label="Atrás"]');
  check(await back.getAttribute("aria-disabled"), "true", "Atrás sin historial");
  await back.dispatchEvent("click", { ctrlKey: true });
  check(await p.evaluate(() => page().id), initialPage, "Atrás deshabilitado no cambia la página");
  await p.evaluate(() => {
    addPage();
    const v = addVisual("button", true);
    v.btn = "back";
    v.action = { type: "back" };
    renderAll();
  });
  check(await back.getAttribute("aria-disabled"), "false", "Atrás con historial");
  await back.dispatchEvent("keydown", { key: "Enter", ctrlKey: true });
  check(await p.evaluate(() => page().id), initialPage, "Ctrl+Enter vuelve a la página anterior");
  const events = await p.evaluate(async () => {
    const events = [];
    const open = window.open, confirm = DLG.confirm;
    window.open = (...args) => events.push(args);
    for (const [url, accept] of [["javascript:0", true], ["data:text/plain,hi", true], ["https://example.test/", false], ["https://example.test/", true]]) {
      DLG.confirm = async () => { events.push("confirm"); return accept; };
      R3.runAction({ action: { type: "url", target: url } });
      await new Promise((done) => setTimeout(done));
    }
    window.open = open; DLG.confirm = confirm;
    return events;
  });
  check(events, ["confirm", "confirm", ["https://example.test/", "_blank", "noopener"]], "URL con confirmación y solo HTTP(S)");
  const slicers = await p.evaluate(() => {
    const local = addVisual("slicer", true);
    local.selected = ["local"];
    const remote = S.report.pages[1].visuals;
    remote.push({ ...local, id: "external", selected: ["otra página"] });
    R3.runAction({ action: { type: "clear" } });
    return [local.selected, remote.at(-1).selected];
  });
  check(slicers, [[], ["otra página"]], "Borrar solo afecta las segmentaciones de la página");
  const reset = await p.evaluate(() => {
    const slicer = page().visuals.find((v) => v.type === "slicer");
    slicer.selected = ["manual"];
    page().filters = [{ column: "A", table: "T", values: ["X"] }];
    R3.runAction({ action: { type: "reset" } });
    return [slicer.selected, page().filters, S.cross];
  });
  check(reset, [[], [], null], "Restablecer recupera datos y filtros del estado de carga");
  const id = await p.evaluate(() => {
    const v = addVisual("button", true);
    v.btn = "styled";
    v.action = { type: "page", target: page().id, tooltip: "Destino actual" };
    v.format.alt = { text: "Texto alternativo" };
    v.buttonStyle = { default: { text: "Normal" }, disabled: { text: "<Deshabilitado>", fill: "#112233" } };
    renderCanvas();
    return v.id;
  });
  const disabled = p.locator(`.visual[data-id="${id}"] .btn-vb`);
  check(await disabled.getAttribute("aria-disabled"), "true", "Destino actual deshabilitado");
  check(await disabled.getAttribute("aria-label"), "Texto alternativo", "Texto alternativo del botón");
  check(await disabled.getAttribute("title"), "Destino actual", "Tooltip del botón");
  check(await disabled.locator(".btn-content-disabled").innerText(), "<Deshabilitado>", "Estilo y texto literal en estado deshabilitado");
  if (process.env.BINAM_SAMPLE_A_ACTIONS_REPORT) {
    // Report/Layout de una copia del PBIX, convertido con el binario bajo prueba.
    const project = JSON.parse(fs.readFileSync(process.env.BINAM_SAMPLE_A_ACTIONS_REPORT, "utf8")).project;
    const ids = await p.evaluate((report) => {
      // Las acciones del lienzo se verifican sin consultas de datos.
      const api0 = window.api;
      window.api = (method, url, body) => url === "/api/query" ? Promise.resolve({ columns: [], rows: [] }) : api0(method, url, body);
      S.report = report;
      S.page = report.pages.findIndex((p) => p.name === "Dashboard");
      const button = page().visuals.find((v) => v.action?.type === "clear");
      const navigator = page().visuals.find((v) => v.type === "navigator");
      const slicer = page().visuals.find((v) => v.type === "slicer");
      slicer.selected = ["Selección de prueba"];
      renderAll();
      return { button: button.id, navigator: navigator.id, slicer: slicer.id };
    }, project.report);
    const button = p.locator(`.visual[data-id="${ids.button}"] .btn-vb`);
    check(await button.getAttribute("aria-disabled"), "false", "muestra A: botón Borrar importado y activo");
    await button.dispatchEvent("click", { ctrlKey: true });
    check(await p.evaluate((id) => visual(id).selected, ids.slicer), [], "muestra A: Ctrl+clic borra la segmentación");
    await p.locator(`.visual[data-id="${ids.navigator}"] .nav-b`, { hasText: "Home" }).dispatchEvent("click", { ctrlKey: true });
    check(await p.evaluate(() => page().name), "Home", "muestra A: navegador importado de Dashboard a Home");
  }
  check(errors, [], "sin errores de consola");
  console.log(`${pass} passed, 0 failed`);
} finally {
  await browser.close();
}
