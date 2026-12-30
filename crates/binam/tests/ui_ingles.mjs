// Interfaz en inglés: diccionarios y recorridos por las superficies principales.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";
const web = new URL("../web/", import.meta.url);
const read = (f) => fs.readFileSync(new URL(f, web), "utf8");

let browser, passed = 0, failed = 0;
const check = (ok, name) => { ok ? passed++ : failed++; console.log(`${ok ? "PASS" : "FAIL"} ${name}`); };
const dict = {};
for (const f of fs.readdirSync(new URL("lang/", web))) new Function("I18N", read(`lang/${f}`))({ add: (e) => Object.assign(dict, e) });
const missing = [];
for (const f of fs.readdirSync(web).filter((x) => x.endsWith(".js") && x !== "i18n.js"))
  for (const m of read(f).matchAll(/(?<![\w.$])tr\(\s*("(?:[^"\\\n]|\\.)*")/g)) {
    const key = JSON.parse(m[1]);
    if (!dict[key]) missing.push(`${f}: ${key}`);
  }
check(!missing.length, `toda clave tiene traducción ${missing.join(" | ")}`);
// «publicaci?n»: un acento perdido al escribir el archivo deja una clave que nunca coincide.
const broken = Object.keys(dict).filter((k) => /\p{Ll}\?(?:\p{Ll}|,| \p{Ll})/u.test(k));
check(!broken.length, `ninguna clave tiene acentos rotos ${broken.join(" | ")}`);
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  await page.addInitScript(() => localStorage.setItem("binam.lang", "en"));
  await page.goto(url);
  await page.locator("#startup-splash").waitFor({ state: "detached" });
  assert.equal(await page.locator("html").getAttribute("lang"), "en");
  check((await page.locator("#btn-undo").getAttribute("aria-label")) === "Undo", "los botones fijos salen en inglés");
  check((await page.locator("#projname").getAttribute("placeholder")) === "Untitled report", "el nombre del informe sale en inglés");
  // Los nombres iniciales de página y consulta forman parte del informe guardado.
  // Español es el nombre del idioma en su propia lengua, para poder volver a elegirlo.
  const exceptions = new Set(["Página 1", "Consulta 1", "Español"]);
  const knownSpanish = new Set(Object.entries(dict).filter(([key, value]) => key !== value)
    .map(([key]) => key.replace(/\s+/g, " ").trim().toLowerCase()));
  const spanish = /[áéíóúñ¿¡]|\b(?:guardar|cerrar|aplicar|seleccionar|seleccione|buscar|inicio|archivo|nuevo|nueva|origen|orígenes|datos|consultas?|propiedades|configuración|formato|relaciones|medidas|columnas|filas|ningún|todavía|escriba)\b/i;
  async function scan(root, name) {
    const strings = await root.evaluate((el) => {
      const out = [];
      // Celdas, encabezados de datos y nombres de objetos proceden del modelo.
      const dataText = ".dv-scroll, .mc-r > span, .mc-n, .pq-grid, .pq-item .nm, .pq-step .nm";
      const visible = (node) => {
        // Los menús usan popovers y algunos paneles se contraen mediante CSS.
        if (!node.checkVisibility({ visibilityProperty: true })) return false;
        const rect = node.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      };
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n; (n = walker.nextNode());) {
        const parent = n.parentElement;
        if (!parent.closest("script,style,option," + dataText) && visible(parent)) out.push(n.nodeValue);
      }
      for (const node of el.querySelectorAll("[title],[aria-label],[placeholder],select")) {
        if (!visible(node) || node.closest(dataText)) continue;
        for (const attr of ["title", "aria-label", "placeholder"]) {
          if (attr === "title" && node.matches(".mc-r, .mc-h, .pq-item, .pq-step")) continue;
          if (node.hasAttribute(attr)) out.push(node.getAttribute(attr));
        }
        if (node.matches("select")) out.push(...Array.from(node.options, (option) => option.text));
      }
      return out.map((text) => text.replace(/\s+/g, " ").trim()).filter(Boolean);
    });
    const residue = [...new Set(strings.filter((str) => !exceptions.has(str) && (knownSpanish.has(str.toLowerCase()) || spanish.test(str))))];
    check(!residue.length, name + (residue.length ? " — " + residue.join(" | ") : ""));
  }
  const mainTabs = page.locator("#menutabs");
  for (const tab of await mainTabs.getByRole("tab").allTextContents()) {
    await mainTabs.getByRole("tab", { name: tab, exact: true }).click();
    await scan(page.locator("#ribbon"), "cinta " + tab);
  }
  await scan(mainTabs, "pestañas de la cinta");
  await mainTabs.getByRole("tab", { name: "Home", exact: true }).click();
  await page.locator('#ribbon [data-act="getdata"]').click();
  await scan(page.locator('[data-menu="getdata"]'), "menú Obtener datos");
  await page.locator('[data-menu="getdata"]').getByRole("menuitem", { name: "More…" }).click();
  const dialog = page.locator(".mdl-modal");
  await scan(dialog, "diálogo Obtener datos");
  await dialog.getByRole("button", { name: /Excel workbook/ }).click();
  await scan(dialog, "ficha de conexión a Excel");
  await dialog.locator(".md-x").click();
  await page.evaluate(() => ACT.options());
  await scan(dialog, "diálogo Opciones");
  await dialog.getByRole("button", { name: "Regional settings" }).click();
  await scan(dialog, "opciones regionales");
  await dialog.locator(".md-x").click();
  await page.evaluate(() => ACT.enter());
  await scan(dialog, "diálogo Crear tabla");
  await dialog.locator(".md-x").click();
  await scan(page.locator("#vizpane"), "galería de visuales");
  await page.locator('#vizpane .vt[aria-label="Format"]').click();
  await scan(page.locator("#vizpane"), "panel Formato");
  await page.locator("#vizpane [data-sec=page-canvas]").click();
  await scan(page.locator("#vizpane"), "configuración del lienzo");

  for (const [view, selector] of [["data", "#datapreview"], ["model", "#mdl-diagram"], ["tmdl", "#view-tmdl"], ["dax", "#view-dax"]]) {
    await page.locator('[data-view="' + view + '"]').click();
    await scan(page.locator(selector), "vista " + view);
    await scan(page.locator("#ribbon"), "cinta " + view);
  }
  const dax = 'EVALUATE ROW("Nombre", "Guardar")';
  await page.locator("#dax-editor").fill(dax);
  await page.locator("#dax-run").click();
  await page.locator(".dax-grid td").getByText("Guardar", { exact: true }).waitFor();
  const resultName = await page.locator(".dax-grid th[title]").textContent();
  check(await page.locator("#dax-editor").inputValue() === dax && ["Nombre", "[Nombre]"].includes(resultName),
  "la expresión DAX y los resultados conservan el texto original");
  await page.locator('[data-view="pq"]').click();
  await scan(page.locator("#pq-body"), "editor de Binam Queries");
  const pqTabs = page.locator("#pq-tabs");
  for (const tab of await pqTabs.getByRole("tab").allTextContents()) {
    await pqTabs.getByRole("tab", { name: tab, exact: true }).click();
    await scan(tab === "File" ? page.locator(".pq-file") : page.locator("#pq-rib"), "cinta de Binam Queries " + tab);
    if (tab === "File") await page.keyboard.press("Escape");
  }
  await scan(pqTabs, "pestañas de Binam Queries");
  await pqTabs.getByRole("tab", { name: "Home", exact: true }).click();
  await page.locator('#pq-rib [data-l="Nuevo origen"]').click();
  await page.locator(".pq-menu").getByRole("menuitem").filter({ hasText: /^More\.\.\.$/ }).click();
  await scan(page.locator(".pq-dlg"), "diálogo Nuevo origen de Binam Queries");
  await page.locator(".pq-dlg").getByRole("button", { name: "Cancel" }).click();
  await page.locator("#pq-close").click();
  check(/^Page \d+ of \d+$/.test(await page.locator("#st-left").innerText()), "barra de estado en la vista Informe");

  // Caza del 27-12: diálogos que seguían en español o fallaban solo en inglés.
  const csv = path.join(os.tmpdir(), "binam_ingles_" + process.pid + ".csv");
  fs.writeFileSync(csv, "id,city\n1,Lima\n2,Quito\n");
  await mainTabs.getByRole("tab", { name: "Home", exact: true }).click();
  await page.locator('#ribbon [data-act="getdata"]').click();
  await page.locator('[data-menu="getdata"]').getByRole("menuitem", { name: "Semantic models" }).click();
  check(/semantic models/i.test(await dialog.innerText()) && !/Choose a data source/.test(await dialog.innerText()), "«Semantic models» abre su ficha");
  await dialog.locator(".md-x").click();
  await page.evaluate(() => ACT.privacy());
  const legal = page.locator(".legal-dialog");
  await legal.getByText("No telemetry").waitFor();
  check(!/Política|Cerrar|\[(English|Español)\]/.test(await legal.innerText()), "la privacidad se muestra en inglés");
  await legal.getByRole("button", { name: "Close" }).click();
  await page.evaluate(() => programarActualizacion());
  await page.locator("#act-dialog").waitFor();
  await scan(page.locator("#act-dialog"), "programar actualización");
  await page.route("**/api/actualizar", (route) => route.fulfill({
    json: route.request().postDataJSON().accion === "ahora"
      ? { codigo: 0, mensaje: "Refresh completed" }
      : { autorizacion: { pausada: true }, tablas: [], fuentes: [
        { tipo: "archivo", valor: "D:/año & ventas.csv" },
        { tipo: "sql", valor: "tds://ventas" },
        { tipo: "web", valor: "https://example.invalid", credencial: true },
      ] },
  }));
  await page.locator("#act-ruta").fill("D:/año & ventas.binam");
  await page.locator("#act-ruta").blur();
  await page.locator("#act-pausar").waitFor();
  check(await page.locator("#act-pausar").innerText() === "Resume", "reanudar una actualización en inglés");
  const fuentes = await page.locator("#act-fuentes li").allTextContents();
  check(fuentes.length === 3 && fuentes[0].includes(" · Ready") && fuentes[1].includes("Ready (Windows sign-in)") && fuentes[2].includes("Ready (with saved password)"), "se traduce el estado de cada origen");
  await page.locator("#act-ahora").click();
  await page.locator("#act-msg").getByText("Refresh completed", { exact: false }).waitFor();
  check((await page.locator("#act-msg").innerText()).includes("Reopen the report to see the new data."), "se traduce el aviso de reapertura");
  await page.unroute("**/api/actualizar");
  await page.locator("#act-cerrar").click();
  await page.evaluate(() => ACT.getdata());
  await dialog.getByRole("button", { name: /Text(\/| or )CSV/ }).first().click();
  if (!(await page.locator("#gdf-path").count())) await dialog.getByRole("button", { name: /^(Connect|Next)$/ }).click();
  await page.locator("#gdf-path").fill(csv);
  await dialog.getByRole("button", { name: "Next" }).click();
  await dialog.locator("#gdf-ex").waitFor();
  await dialog.getByText("Lima").waitFor();
  await scan(dialog, "vista previa de CSV");
  await page.locator("#gdf-car").click();
  await scan(page.locator('[data-menu="load"]'), "menú Cargar");
  await page.keyboard.press("Escape");
  await dialog.locator("#gdf-ex").click();
  await page.locator("#gdx-grid").waitFor();
  await scan(dialog, "tabla mediante ejemplos");
  await dialog.locator(".md-x").click();
  const errorDax = await page.evaluate(async () => (await api("POST", "/api/dax", { query: 'EVALUATE ROW("X", [NoSuchMeasure])' }).catch((e) => ({ error: e.message }))).error);
  check(/\[NoSuchMeasure\] does not exist/.test(errorDax) && !/get_schema/.test(errorDax), "error de medida inexistente en inglés: " + errorDax);
  fs.rmSync(csv, { force: true });

  await page.evaluate(() => ACT.startscreen());
  await scan(page.locator("#startscreen"), "pantalla de Inicio");
  const es = await browser.newPage();
  await es.goto(url);
  check((await es.locator("#btn-undo").getAttribute("aria-label")) === "Deshacer", "sin elegir idioma, las pruebas siguen en español");
} finally {
  await browser?.close();
}
console.log(`ui_ingles : ${passed} pasados, ${failed} fallados`);
process.exit(failed ? 1 : 0);
