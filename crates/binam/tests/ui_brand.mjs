// Comprueba los textos propios de Binam Data en la aplicación, incluidos los nombres accesibles.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";
const disclaimer = "Power BI es una marca de Microsoft; Binam Data no está afiliado.";
const temp = fs.mkdtempSync(path.join(os.tmpdir(), "binam-ui-brand-"));
const invalid = path.join(temp, "Modelo-inválido.pbix");
// Paquete OPC mínimo con Version y [Content_Types].xml válidos y un DataModel corrupto.
fs.writeFileSync(invalid, Buffer.from("UEsDBBQAAAAIAAAAIQDdx3KeBgAAAAQAAAAHAAAAVmVyc2lvbjPUM7IAAFBLAwQUAAAACAAAACEAfY/DOUoAAABNAAAAEwAAAFtDb250ZW50X1R5cGVzXS54bWyzCaksSC1WqMjNySu2VcooKSmw0tcvTs5IzU0s1ssvSM0DyqTlF+UmlgC5Ren6BYnJ2YnpqfpGBgZm+sn5eSWpeSW6JSAzlPTtAFBLAwQUAAAACAAAACEAgHqZ+wkAAAAHAAAACQAAAERhdGFNb2RlbMvMK0vMyUwBAFBLAQIUABQAAAAIAAAAIQDdx3KeBgAAAAQAAAAHAAAAAAAAAAAAAACAAQAAAABWZXJzaW9uUEsBAhQAFAAAAAgAAAAhAH2PwzlKAAAATQAAABMAAAAAAAAAAAAAAIABKwAAAFtDb250ZW50X1R5cGVzXS54bWxQSwECFAAUAAAACAAAACEAgHqZ+wkAAAAHAAAACQAAAAAAAAAAAAAAgAGmAAAARGF0YU1vZGVsUEsFBgAAAAADAAMArQAAANYAAAAAAA==", "base64"));

let browser, passed = 0;
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const tab = (name) => page.locator('#menutabs').getByRole('tab', { name, exact: true });
  const action = (name) => page.locator(`#ribbon [data-act="${name}"]`);
  const check = async (name, legal = false) => {
    const visible = await page.evaluate(() => {
      const attrs = [];
      for (const element of document.querySelectorAll("[aria-label], [title], [placeholder], input")) {
        if (!element.getClientRects().length || getComputedStyle(element).visibility !== "visible") continue;
        for (const key of ["aria-label", "title", "placeholder"]) {
          if (element.hasAttribute(key)) attrs.push(element.getAttribute(key));
        }
        if (element instanceof HTMLInputElement && element.type !== "password") attrs.push(element.value);
      }
      return [document.title, document.body.innerText, ...attrs].join("\n");
    });
    const text = visible.replace(/\s+/g, " ");
    assert.equal(text.split(disclaimer).length - 1, legal ? 1 : 0, name + ": aviso legal");
    // las paginas de marcas y de avisos de terceros son textos legales que atribuyen la marca
    if (!/#(trademarks|third_party)$/.test(name)) assert.doesNotMatch(legal ? text.replace(disclaimer, "") : text, /Power\s*BI/i, name);
    console.log("PASS " + name);
    passed++;
  };

  // Con las animaciones de Windows desactivadas la barra de carga también se mueve.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.route("**/startup.js", (route) => route.fulfill({ contentType: "text/javascript", body: "" }));
  await page.goto(url);
  const bar = await page.locator(".startup-progress").evaluate((el) => getComputedStyle(el, "::before").animationName);
  assert.equal(bar, "startup-progress");
  await page.unroute("**/startup.js");
  await page.emulateMedia({ reducedMotion: null });

  const index = await page.goto(url);
  assert.match(await index.text(), /<body[^>]*>\s*<div id="startup-splash" role="status">/);
  await page.locator("#menutabs .mt").first().waitFor();
  await page.locator("#startup-splash").waitFor({ state: "detached", timeout: 5000 });
  for (const name of await page.locator("#menutabs .mt").allInnerTexts()) {
    await tab(name).click();
    await check("Cinta: " + name);
  }

  await tab("Inicio").click();
  await action("getdata").click();
  const menu = page.locator('.mdl-menu[data-menu="getdata"]');
  await menu.waitFor();
  await check("Menú Obtener datos");
  await menu.getByText("Más…", { exact: true }).click();
  await page.locator(".gd-main").waitFor();
  await check("Diálogo Obtener datos");
  await page.reload();
  await page.locator('#menutabs .mt').first().waitFor();

  await page.locator('.tbi[data-act="options"]').click();
  const categories = page.locator(".op-c");
  await categories.first().waitFor();
  for (const category of await categories.all()) {
    await category.click();
    await check("Opciones: " + (await category.innerText()).trim());
  }
  await page.keyboard.press("Escape");

  await tab("Ayuda").click();
  await action("about").click();
  await page.getByRole("dialog", { name: "Acerca de Binam Data" }).waitFor();
  await check("Acerca de", true);
  await page.keyboard.press("Escape");

  await tab("Archivo").click();
  await action("saveas").click();
  await page.locator("#sa-pbix").waitFor();
  await check("Guardar como");
  await page.keyboard.press("Escape");
  await action("pbip").click();
  const picker = page.locator(".pq-dlg");
  await picker.locator("input").fill(invalid);
  await check("Abrir proyecto de informe");
  const response = page.waitForResponse((r) => r.url().endsWith("/api/import_pbip") && r.request().method() === "POST");
  await picker.locator("[data-ok]").click();
  const importResult = await response;
  assert.equal(importResult.status(), 422);
  const { error } = await importResult.json();
  assert.match(error, /No se puede leer el modelo de este \.pbix/);
  await page.locator("#toast.on.bad").waitFor();
  assert.equal(await page.locator("#toast").innerText(), error);
  await check("Error al abrir un .pbix inválido");

  for (const fragment of ["about", "license", "privacy", "privacy_es", "trademarks", "third_party"]) {
    await page.goto(new URL("/legal#" + fragment, url).href);
    await page.waitForFunction(() => {
      const copy = document.querySelector("#m pre, #m p")?.textContent;
      return copy && !copy.startsWith("Cargando");
    });
    assert.doesNotMatch(await page.locator("#m").innerText(), /No se pudo cargar/);
    if (fragment === "about") await page.getByText(disclaimer, { exact: true }).waitFor();
    await check("/legal#" + fragment, fragment === "about");
  }
  console.log(`${passed} passed, 0 failed`);
} finally {
  try {
    await browser?.close();
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}
